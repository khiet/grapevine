use std::{collections::HashMap, sync::Mutex, time::Duration};

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

use crate::{
    agent_tasks, github,
    github::{GithubError, PullRequest, RateLimit},
    keychain, merged,
    pr_state::{Effects, OpenPrs, PrState, Snapshot},
    settings,
    store::{self, Store},
};

/// Remaining GraphQL budget under which the loop stops syncing until the
/// window resets. A sync that reads every PR's detail costs about 7 points
/// per watched repo out of 5000/hour, so this leaves a little to whatever
/// else shares the token.
const RATE_LIMIT_RESERVE: u64 = 100;
/// First retry delay after a failed sync; doubles per consecutive failure.
const BACKOFF_BASE: Duration = Duration::from_secs(15);
/// Ceiling for error backoff, so an extended outage still gets retried
/// every few minutes rather than ever more rarely.
const BACKOFF_CAP: Duration = Duration::from_secs(900);
/// Floor for every rate-limited retry: GitHub asks for at least a minute of
/// quiet after a secondary rate limit.
const RATE_LIMIT_MIN_WAIT: Duration = Duration::from_secs(60);
/// Margin past the documented reset moment, absorbing clock skew.
const RESET_BUFFER: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct SyncState {
    pr_state: PrState,
    /// Held from a transition until its effects are delivered; see
    /// [`transition`].
    delivery: Mutex<()>,
    /// Wakes the poll loop early, e.g. right after settings change.
    pub wake: Notify,
    /// Tells the poll loop's wait that the snoozes or the fix requests
    /// changed, so the expiry it is timing may no longer be the earliest.
    expiries_changed: Notify,
    /// Whether a sync may ask GitHub for Copilot tasks. Only the sync loop
    /// touches it, one sync at a time.
    agent_tasks_gate: Mutex<agent_tasks::Gate>,
    /// How many open PRs each watched repo had at the last sync, for the
    /// repos that sync read. It sizes the next sync's requests. Only the
    /// sync loop touches it, one sync at a time.
    open_pr_counts: Mutex<HashMap<String, usize>>,
    /// The PR detail the last syncs read, so the next asks only for what
    /// changed. Only the sync loop touches it, one sync at a time.
    detail_cache: Mutex<github::DetailCache>,
}

impl SyncState {
    pub fn snapshot(&self) -> Snapshot {
        self.pr_state.snapshot()
    }

    /// See [`PrState::begin_fix`].
    pub fn begin_fix(&self, key: &str) -> Result<PullRequest, String> {
        self.pr_state.begin_fix(key)
    }

    /// See [`PrState::to_act_on`].
    pub fn to_act_on(&self, key: &str, head: &str) -> Result<PullRequest, String> {
        self.pr_state.to_act_on(key, head)
    }

    /// See [`PrState::abandon_fix`].
    pub fn abandon_fix(&self, key: &str) {
        self.pr_state.abandon_fix(key)
    }
}

/// Spawns the background loop: sync now, then again after a delay picked from
/// the outcome, or whenever [`SyncState::wake`] is notified, whichever comes
/// first.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    {
        // No document here fails on a corrupt file, so the defaults only
        // guard against that policy changing.
        let store = app.state::<Store>();
        app.state::<SyncState>().pr_state.restore(
            store.load(&store::READ_STATE).unwrap_or_default(),
            store.load(&store::MERGED).unwrap_or_default(),
            store.load(&store::TURN_STARTS).unwrap_or_default(),
            store.load(&store::SNOOZES).unwrap_or_default(),
            store.load(&store::FIX_REQUESTS).unwrap_or_default(),
            store.load(&store::MERGE_WATERMARKS).unwrap_or_default(),
        );
    }
    tauri::async_runtime::spawn(async move {
        let mut consecutive_failures: u32 = 0;
        loop {
            match try_transition(&app, PrState::begin_sync) {
                Ok(true) => {}
                // Sync now has claimed this sync and sent its wake. If the
                // wait ended for another reason that wake is still stored,
                // and would start a second sync for the one press.
                Ok(false) => drop_stored_wake(&app).await,
                Err(e) => eprintln!("cannot deliver the sync start: {e}"),
            }
            let outcome = sync_once(&app).await;
            let now = github::now_epoch_secs();
            let delay = match outcome {
                Outcome::Synced { rate_limit } => {
                    consecutive_failures = 0;
                    delay_after_success(poll_interval(&app), rate_limit.as_ref(), now)
                }
                Outcome::Unconfigured => {
                    consecutive_failures = 0;
                    poll_interval(&app)
                }
                Outcome::Failed {
                    rate_limited,
                    reset_epoch_secs,
                } => {
                    consecutive_failures += 1;
                    delay_after_failure(consecutive_failures, rate_limited, reset_epoch_secs, now)
                }
            };
            wait_for_next_sync(&app, delay).await;
        }
    });
}

/// Longest the wait goes without re-reading the wall clock. The timer under
/// `tokio::time::sleep` stops while the machine sleeps, so a single sleep
/// until 08:00 would fire hours late after a night with the lid closed.
const EXPIRY_RECHECK: Duration = Duration::from_secs(60);

/// Sleeps until the next sync is due or [`SyncState::wake`] asks for one.
/// Snoozes and fix requests that run out in the meantime are expired on time:
/// the wait can be a long rate-limit backoff, and that must not hold a row
/// past its expiry.
async fn wait_for_next_sync(app: &AppHandle, delay: Duration) {
    let state = app.state::<SyncState>();
    let due = tokio::time::sleep(delay);
    tokio::pin!(due);
    loop {
        // Read afresh each round: a snooze or a fix request made during the
        // wait has to be timed too, and `expiries_changed` ends the round
        // when one is.
        let expiry = async {
            match state.pr_state.next_expiry() {
                Some(at) => {
                    let wait = Duration::from_millis(at.saturating_sub(now_epoch_ms()));
                    tokio::time::sleep(wait.min(EXPIRY_RECHECK)).await
                }
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = &mut due => return,
            _ = state.wake.notified() => return,
            _ = state.expiries_changed.notified() => {}
            _ = expiry => {
                let now = now_epoch_ms();
                if state.pr_state.next_expiry().is_some_and(|at| at <= now) {
                    expire_by_clock(app);
                }
            }
        }
    }
}

/// Wakes the rows whose snooze has run out, and gives back the PRs whose fix
/// request has, by the local clock, with no sync involved.
pub fn expire_by_clock(app: &AppHandle) {
    if let Err(e) = transition(app, |state| state.expire(now_epoch_ms())) {
        eprintln!("cannot deliver expiries: {e}");
    }
}

/// Starts a sync straight away, on top of the schedule: the sync loop's wait
/// is cut short, a failure backoff included, and the poll interval is left
/// alone. Does nothing while a sync is under way or already asked for.
pub fn sync_now(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<SyncState>();
    try_transition(app, |prs| {
        let claimed = prs.begin_sync()?;
        // Sent inside the transition, so the loop, on finding its own claim
        // refused, knows this wake is already out. Sent whether or not the
        // claim gets delivered, since only a sync releases it.
        state.wake.notify_one();
        Some(claimed)
    })
    .map(|_| ())
}

/// Takes back a wake nobody is waiting on. Only for the moment a sync is
/// about to start anyway: that sync answers whatever the wake was for.
async fn drop_stored_wake(app: &AppHandle) {
    let state = app.state::<SyncState>();
    tokio::select! {
        biased;
        _ = state.wake.notified() => {}
        _ = std::future::ready(()) => {}
    }
}

/// Reads the poll interval fresh each round, so a settings change takes
/// effect from the next scheduling decision without a restart.
fn poll_interval(app: &AppHandle) -> Duration {
    let secs = settings::load(&app.state::<Store>())
        .map(|s| s.poll_interval_secs)
        .unwrap_or(settings::DEFAULT_POLL_SECS);
    Duration::from_secs(secs)
}

/// How long past the documented reset moment to stay quiet; zero when the
/// reset is unknown or already behind us.
fn until_reset(reset_epoch_secs: Option<u64>, now_epoch_secs: u64) -> Duration {
    match reset_epoch_secs {
        Some(reset) if reset > now_epoch_secs => {
            Duration::from_secs(reset - now_epoch_secs) + RESET_BUFFER
        }
        _ => Duration::ZERO,
    }
}

/// After a successful sync: the poll interval, unless the reported budget is
/// nearly spent — then wait out the current rate-limit window instead.
fn delay_after_success(
    poll: Duration,
    rate_limit: Option<&RateLimit>,
    now_epoch_secs: u64,
) -> Duration {
    let Some(limit) = rate_limit else { return poll };
    if limit.remaining >= RATE_LIMIT_RESERVE {
        return poll;
    }
    match limit.reset_epoch_secs {
        // An exhausted budget with no usable reset time: back off hard
        // rather than keep spending the last few points.
        None => poll.max(BACKOFF_CAP),
        _ => poll.max(until_reset(limit.reset_epoch_secs, now_epoch_secs)),
    }
}

/// After a failed sync: exponential backoff on consecutive failures, raised
/// to GitHub's documented reset (or a one-minute floor) when the failure was
/// rate limiting.
fn delay_after_failure(
    consecutive_failures: u32,
    rate_limited: bool,
    reset_epoch_secs: Option<u64>,
    now_epoch_secs: u64,
) -> Duration {
    // Exponent capped so the shift cannot overflow; the cap dominates anyway.
    let exponent = consecutive_failures.saturating_sub(1).min(6);
    let mut delay = BACKOFF_CAP.min(BACKOFF_BASE * 2u32.pow(exponent));
    if rate_limited {
        delay = delay
            .max(RATE_LIMIT_MIN_WAIT)
            .max(until_reset(reset_epoch_secs, now_epoch_secs));
    }
    delay
}

/// The tray title for `total`, the number of PRs waiting on the viewer. Zero
/// yields an empty string rather than `None`:
/// tray-icon's macOS `set_title` skips the button entirely on `None`, stranding
/// the last count on the icon so a cleared badge never disappears. On Linux
/// the title is the label next to the icon, and an empty one removes it.
fn tray_title(total: u64) -> String {
    if total > 0 {
        total.to_string()
    } else {
        String::new()
    }
}

/// Runs one [`PrState`] transition and pays what it owes the outside world:
/// changed state goes to disk, the tray shows the new count, and the popover
/// gets the Snapshot. This is the only way to run a transition, and it
/// delivers the effects before the next transition may start, so a sync and a
/// command can never publish or save out of order.
///
/// A failed save does not hold back the tray or the popover, which must keep
/// agreeing with the state in memory; the first failure is returned once
/// everything has been attempted.
pub fn transition(app: &AppHandle, apply: impl FnOnce(&PrState) -> Effects) -> Result<(), String> {
    try_transition(app, |state| Some(apply(state))).map(|_| ())
}

/// [`transition`] for one the state may refuse: `None` from `apply` delivers
/// nothing and yields `Ok(false)`. An `Err` means the transition ran and its
/// effects were not all delivered.
fn try_transition(
    app: &AppHandle,
    apply: impl FnOnce(&PrState) -> Option<Effects>,
) -> Result<bool, String> {
    let state = app.state::<SyncState>();
    let _delivering = state.delivery.lock().unwrap();
    let Some(effects) = apply(&state.pr_state) else {
        return Ok(false);
    };
    let store = app.state::<Store>();
    let saved_read = effects.save_read.map_or(Ok(()), |read_state| {
        store.save(&store::READ_STATE, &read_state)
    });
    let saved_turns = effects.save_turns.map_or(Ok(()), |turn_starts| {
        store.save(&store::TURN_STARTS, &Some(turn_starts))
    });
    let saved_merged = effects
        .save_merged
        .map_or(Ok(()), |merged| store.save(&store::MERGED, &merged));
    // Not saved over a merged list that failed to save: after a restart the
    // watermarks would sit past merges the list on disk never got. Left
    // behind, they have the next launch read those merges again.
    let saved_watermarks = match (&saved_merged, effects.save_merge_watermarks) {
        (Ok(()), Some(watermarks)) => store.save(&store::MERGE_WATERMARKS, &watermarks),
        _ => Ok(()),
    };
    if effects.save_snoozes.is_some() || effects.save_fix_requests.is_some() {
        state.expiries_changed.notify_one();
    }
    let saved_snoozes = effects
        .save_snoozes
        .map_or(Ok(()), |snoozes| store.save(&store::SNOOZES, &snoozes));
    let saved_fix_requests = effects.save_fix_requests.map_or(Ok(()), |requests| {
        store.save(&store::FIX_REQUESTS, &requests)
    });
    if let Some(total) = effects.tray_count {
        if let Some(tray) = app.tray_by_id("main") {
            let _ = tray.set_title(Some(tray_title(total)));
        }
    }
    let emitted = app
        .emit("prs-updated", effects.snapshot)
        .map_err(|e| e.to_string());
    saved_read
        .and(saved_turns)
        .and(saved_merged)
        .and(saved_watermarks)
        .and(saved_snoozes)
        .and(saved_fix_requests)
        .and(emitted)
        .map(|()| true)
}

/// What one sync attempt means for scheduling the next one.
enum Outcome {
    Synced {
        rate_limit: Option<RateLimit>,
    },
    Unconfigured,
    Failed {
        rate_limited: bool,
        reset_epoch_secs: Option<u64>,
    },
}

pub fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn sync_once(app: &AppHandle) -> Outcome {
    let result = fetch(app).await;
    let (delivered, outcome) = match result {
        Ok(Some(FetchResult {
            open,
            catch_up,
            rate_limit,
        })) => (
            transition(app, |state| {
                state.sync_succeeded(open, catch_up, now_epoch_ms())
            }),
            Outcome::Synced { rate_limit },
        ),
        Ok(None) => (
            transition(app, PrState::unconfigured),
            Outcome::Unconfigured,
        ),
        Err(e) => {
            eprintln!("sync failed: {e}");
            let delivered = transition(app, |state| state.sync_failed(e.to_string()));
            let (rate_limited, reset_epoch_secs) = match e {
                GithubError::RateLimited { reset_epoch_secs } => (true, reset_epoch_secs),
                GithubError::Other(_) => (false, None),
            };
            (
                delivered,
                Outcome::Failed {
                    rate_limited,
                    reset_epoch_secs,
                },
            )
        }
    };
    if let Err(e) = delivered {
        eprintln!("cannot deliver sync effects: {e}");
    }
    if matches!(outcome, Outcome::Synced { .. }) {
        if let Err(e) = poll_deploys(app).await {
            eprintln!("deploy poll failed: {e}");
            // The sync itself stands; only the schedule heeds the refusal.
            if let GithubError::RateLimited { reset_epoch_secs } = e {
                return Outcome::Failed {
                    rate_limited: true,
                    reset_epoch_secs,
                };
            }
        }
    }
    outcome
}

/// Asks GitHub where the deploys of the merged PRs stand, after a sync that
/// worked. A merge is snapshotted once, usually while its deploy is still
/// running, so this is what moves an entry on from there. An `Err` loses
/// nothing: the entries are asked about again next sync, and the sync itself
/// has already been delivered.
async fn poll_deploys(app: &AppHandle) -> Result<(), GithubError> {
    let state = app.state::<SyncState>();
    let keys = state.pr_state.awaiting_deploy(now_epoch_ms());
    if keys.is_empty() {
        return Ok(());
    }
    let Some(token) = keychain::load().map_err(GithubError::Other)? else {
        return Ok(());
    };
    let found = github::fetch_deploy_status(&token, &keys).await?;
    // Nothing found changes nothing, so there is nothing to deliver.
    if !found.is_empty() {
        if let Err(e) = transition(app, |state| state.deploys_found(found)) {
            eprintln!("cannot deliver deploy statuses: {e}");
        }
    }
    Ok(())
}

/// One sync's fetch: the open PRs, what the watched repos merged since the
/// previous sync, and the budget GitHub reported last.
struct FetchResult {
    open: OpenPrs,
    catch_up: merged::CatchUp,
    rate_limit: Option<RateLimit>,
}

/// `Ok(None)` means the app is not configured (no token or no repos).
async fn fetch(app: &AppHandle) -> Result<Option<FetchResult>, GithubError> {
    let Some(token) = keychain::load().map_err(GithubError::Other)? else {
        return Ok(None);
    };
    let repos = settings::load(&app.state::<Store>())
        .map_err(GithubError::Other)?
        .repos;
    if repos.is_empty() {
        return Ok(None);
    }
    // Read before the open PRs: a PR merging between the two reads is then
    // missing from both until the next sync, where the other order would
    // show it open and merged at once. A failure here fails the whole sync,
    // so the watermarks stay and the next sync reads the same merges again.
    let watermarks = app.state::<SyncState>().pr_state.merge_watermarks();
    let caught_up = github::fetch_merged_since(&token, &repos, &watermarks).await?;
    // Taken out for the fetch and put back after: the lock cannot be held
    // across the await.
    let state = app.state::<SyncState>();
    let mut gate = state.agent_tasks_gate.lock().unwrap().clone();
    let expected = state.open_pr_counts.lock().unwrap().clone();
    let mut cache = std::mem::take(&mut *state.detail_cache.lock().unwrap());
    let fetched = github::fetch_open_prs(&token, &repos, &expected, &mut cache, &mut gate).await;
    *state.agent_tasks_gate.lock().unwrap() = gate;
    *state.detail_cache.lock().unwrap() = cache;
    let fetched = fetched?;
    // A repo that failed has no count, so the next sync expects a full page
    // of it and gives it a request with no other open PRs expected in it.
    *state.open_pr_counts.lock().unwrap() = fetched.open_counts;
    Ok(Some(FetchResult {
        open: OpenPrs {
            prs: fetched.prs,
            failed_repos: fetched.failed_repos,
        },
        catch_up: caught_up.catch_up,
        rate_limit: fetched.rate_limit.or(caught_up.rate_limit),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::Section;
    use serde_json::json;

    #[test]
    fn a_healthy_sync_schedules_the_plain_poll_interval() {
        let poll = Duration::from_secs(180);
        assert_eq!(delay_after_success(poll, None, 1_000), poll);
        let limit = RateLimit {
            remaining: 4_900,
            reset_epoch_secs: Some(2_000),
        };
        assert_eq!(delay_after_success(poll, Some(&limit), 1_000), poll);
    }

    #[test]
    fn a_depleted_budget_waits_for_the_reset() {
        let poll = Duration::from_secs(180);
        let limit = RateLimit {
            remaining: RATE_LIMIT_RESERVE - 1,
            reset_epoch_secs: Some(2_000),
        };
        // 1000 seconds until reset, plus the buffer.
        assert_eq!(
            delay_after_success(poll, Some(&limit), 1_000),
            Duration::from_secs(1_000) + RESET_BUFFER
        );
    }

    #[test]
    fn a_depleted_budget_with_an_imminent_reset_still_waits_the_poll_interval() {
        let poll = Duration::from_secs(180);
        let limit = RateLimit {
            remaining: 0,
            reset_epoch_secs: Some(1_010),
        };
        assert_eq!(delay_after_success(poll, Some(&limit), 1_000), poll);
    }

    #[test]
    fn a_depleted_budget_without_a_reset_time_backs_off_hard() {
        let poll = Duration::from_secs(180);
        let limit = RateLimit {
            remaining: 0,
            reset_epoch_secs: None,
        };
        assert_eq!(delay_after_success(poll, Some(&limit), 1_000), BACKOFF_CAP);
    }

    #[test]
    fn failures_back_off_exponentially_up_to_the_cap() {
        let delay = |failures| delay_after_failure(failures, false, None, 1_000);
        assert_eq!(delay(1), Duration::from_secs(15));
        assert_eq!(delay(2), Duration::from_secs(30));
        assert_eq!(delay(3), Duration::from_secs(60));
        assert_eq!(delay(6), Duration::from_secs(480));
        assert_eq!(delay(7), BACKOFF_CAP);
        assert_eq!(delay(100), BACKOFF_CAP);
    }

    /// The first-failure backoff alone would retry after 15s.
    #[test]
    fn a_rate_limited_failure_waits_at_least_a_minute() {
        assert_eq!(
            delay_after_failure(1, true, None, 1_000),
            RATE_LIMIT_MIN_WAIT
        );
    }

    #[test]
    fn a_rate_limited_failure_waits_for_a_documented_reset() {
        assert_eq!(
            delay_after_failure(1, true, Some(1_500), 1_000),
            Duration::from_secs(500) + RESET_BUFFER
        );
        // A reset already behind us falls back to the minimum wait.
        assert_eq!(
            delay_after_failure(1, true, Some(900), 1_000),
            RATE_LIMIT_MIN_WAIT
        );
    }

    #[test]
    fn a_zero_total_clears_the_tray_title_instead_of_leaving_it() {
        assert_eq!(tray_title(0), "");
        assert_eq!(tray_title(1), "1");
        assert_eq!(tray_title(42), "42");
    }

    /// `PrList.tsx` filters rows with `pr.section === key`; a mismatched
    /// value drops PRs from the popover without any error.
    #[test]
    fn every_section_variant_serializes_to_its_frontend_key() {
        for (section, expected) in [
            (Section::Mine, "mine"),
            (Section::Participated, "participated"),
            (Section::All, "all"),
        ] {
            assert_eq!(serde_json::to_value(section).unwrap(), json!(expected));
        }
    }
}
