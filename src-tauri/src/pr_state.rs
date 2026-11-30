//! The one owner of what the popover shows: the Snapshot, the read
//! watermarks, the turn starts, the snoozes, the fix requests, the merged
//! list and the merge watermarks. Everything outside this module changes
//! them only through the transitions on
//! [`PrState`], which hold these invariants:
//!
//! - `snapshot.merged` mirrors the merged list. The one exception is the
//!   unconfigured Snapshot, which is empty so the popover shows setup rather
//!   than a Merged section, while the list itself is kept.
//! - Each `unread_count` and `bot_unread_count` agrees with the read
//!   watermarks.
//! - The tray count is the number of PRs in the Snapshot whose `turn` is
//!   yours and that are not snoozed. Unread never feeds it.
//! - `snapshot.snoozed` mirrors the snoozes, which hold entries only for PRs
//!   in the Snapshot.
//! - Each `turn_since` agrees with the turn starts, which hold an entry for
//!   exactly the PRs in the Snapshot whose turn is yours.
//! - Fix requests exist only for PRs in the Snapshot. As a sync leaves it,
//!   `fix_requested` is set on exactly those of them whose Copilot task, if
//!   any, has not changed since the request (see [`fix_requests::apply`]);
//!   a request recorded since sets it at once. Such a PR carries no
//!   `agent_task`, and its turn is not yours unless a review is asked of
//!   the viewer by name.
//! - A merge watermark moves forward only in the transition that folds in
//!   the merges read up to it, so a merge is never skipped without having
//!   been offered to the merged list.
//!
//! The keys of the fix requests being posted are the one piece kept outside
//! the transitions: they gate a write to GitHub and show nowhere.
//!
//! A transition never touches disk, the tray or the webview. It returns
//! [`Effects`], and the caller owes the outside world all of them, in the
//! order the transitions ran: effects delivered out of order would publish or
//! save an older state over a newer one.
//!
//! There is no I/O here. A sync reads GitHub in `sync`, starting the merged
//! catch-up from [`PrState::merge_watermarks`], and reports back through
//! [`PrState::sync_succeeded`]. Deploy polling reads
//! [`PrState::awaiting_deploy`] and reports back through
//! [`PrState::deploys_found`].

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
};

use serde::Serialize;

use crate::{
    fix_requests,
    github::{PrAction, PullRequest, Turn},
    merged, snooze, turns, unread,
};

/// Latest sync result. A failed sync leaves the previous snapshot's list in
/// place so the popover keeps showing the last known PRs instead of
/// blanking; only the error field changes.
///
/// Wire type: `src/backend/index.ts` holds the hand-written TypeScript copy.
/// Change both together.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Snapshot {
    pub prs: Vec<PullRequest>,
    /// Merged-but-not-dismissed PRs, rendered as the Merged section.
    pub merged: Vec<merged::MergedPr>,
    /// Keys of the snoozed PRs, sorted. Each names a PR in `prs`, which the
    /// popover folds away at the foot of its section.
    pub snoozed: Vec<String>,
    /// False until a sync has completed while configured; the UI uses this
    /// to tell "not set up yet" apart from "no open PRs".
    pub has_synced: bool,
    /// Epoch ms of the last successful sync. Survives failed syncs: it dates
    /// the list the popover is still showing.
    pub last_sync_at: Option<u64>,
    /// User-facing message of the most recent failure: a sync that failed,
    /// or one that went through without some watched repos. Cleared by a
    /// sync that read them all.
    pub sync_error: Option<String>,
    /// A sync is under way or has been asked for; see [`PrState::begin_sync`].
    /// The popover holds its Sync now button busy while this is set.
    pub syncing: bool,
}

/// What one sync read of the open PRs.
pub struct OpenPrs {
    /// The rows GitHub answered. None is from a repo in `failed_repos`.
    pub prs: Vec<PullRequest>,
    /// Watched repos GitHub would not serve this sync.
    pub failed_repos: Vec<String>,
}

/// A read in which every watched repo answered.
impl From<Vec<PullRequest>> for OpenPrs {
    fn from(prs: Vec<PullRequest>) -> Self {
        OpenPrs {
            prs,
            failed_repos: Vec::new(),
        }
    }
}

/// What the popover says of a sync that went through without `failed`.
fn partial_sync_error(failed: &[String]) -> Option<String> {
    match failed {
        [] => None,
        [repo] => Some(format!("Couldn't sync {repo}")),
        repos => Some(format!("Couldn't sync {} repos", repos.len())),
    }
}

/// What the caller must do after a transition. `snapshot` is always published
/// as `prs-updated`.
pub struct Effects {
    pub snapshot: Snapshot,
    /// Read watermarks to write to disk; `None` when there is nothing to write.
    pub save_read: Option<unread::ReadState>,
    /// Turn starts to write to disk; `None` when there is nothing to write.
    pub save_turns: Option<turns::TurnStarts>,
    /// Merged list to write to disk; `None` when there is nothing to write.
    pub save_merged: Option<merged::MergedState>,
    /// Merge watermarks to write to disk; `None` when there is nothing to
    /// write.
    pub save_merge_watermarks: Option<merged::Watermarks>,
    /// Snoozes to write to disk; `None` when there is nothing to write.
    pub save_snoozes: Option<snooze::Snoozes>,
    /// Fix requests to write to disk; `None` when there is nothing to write.
    pub save_fix_requests: Option<fix_requests::FixRequests>,
    /// The tray count to show; `None` leaves the tray as it is.
    pub tray_count: Option<u64>,
}

#[derive(Default)]
struct Inner {
    snapshot: Snapshot,
    /// This and the five fields below are authoritative in memory. The
    /// copies on disk exist so unread badges, waiting times, snoozes, fix
    /// requests, the Merged section and the place its catch-up resumes from
    /// survive restarts.
    read_state: unread::ReadState,
    /// `None` until turns have been tracked at all; see [`turns::apply`].
    turn_starts: Option<turns::TurnStarts>,
    merged: merged::MergedState,
    merge_watermarks: merged::Watermarks,
    snoozes: snooze::Snoozes,
    fix_requests: fix_requests::FixRequests,
    /// What GitHub's state made of each handed-over PR in the Snapshot.
    displaced_turns: fix_requests::DisplacedTurns,
    /// Keys whose fix request is on its way to GitHub, from
    /// [`PrState::begin_fix`] until it is recorded or abandoned.
    fixes_posting: HashSet<String>,
    /// What was done to each PR acted on since a sync last began, by key. A
    /// sync that lands while a key is here read its PR before the write, so
    /// what it says of that PR is out of date (see [`PrState::acted`]).
    acted: HashMap<String, PrAction>,
}

/// Leaves `pr` as a write of `action` leaves its row: saying what was done,
/// and offering nothing more until a sync reads the PR again.
fn mark_acted(pr: &mut PullRequest, action: PrAction) {
    pr.acted = Some(action);
    pr.actions.clear();
}

impl Inner {
    /// The effects of a transition that changed nothing.
    fn no_effects(&self) -> Effects {
        Effects {
            snapshot: self.snapshot.clone(),
            save_read: None,
            save_turns: None,
            save_merged: None,
            save_merge_watermarks: None,
            save_snoozes: None,
            save_fix_requests: None,
            tray_count: None,
        }
    }

    fn tray_count(&self) -> u64 {
        turns::yours_count(&self.snapshot.prs, &self.snoozes)
    }

    /// Restores the mirror invariant after the snoozes changed.
    fn mirror_snoozes(&mut self) {
        let mut keys: Vec<String> = self.snoozes.keys().cloned().collect();
        keys.sort();
        self.snapshot.snoozed = keys;
    }

    /// The effects of a transition that changed nothing but the snoozes.
    fn snooze_effects(&mut self, changed: bool) -> Effects {
        self.mirror_snoozes();
        Effects {
            snapshot: self.snapshot.clone(),
            save_read: None,
            save_turns: None,
            save_merged: None,
            save_merge_watermarks: None,
            save_snoozes: changed.then(|| self.snoozes.clone()),
            save_fix_requests: None,
            tray_count: changed.then(|| self.tray_count()),
        }
    }
}

/// One lock over every piece, so a transition is atomic: no command can
/// land between a sync computing unread counts and storing them.
#[derive(Default)]
pub struct PrState {
    inner: Mutex<Inner>,
}

impl PrState {
    /// Seeds the state loaded from disk at startup. The Snapshot gets the
    /// merged list too, so the Merged section is visible before the first
    /// sync completes.
    pub fn restore(
        &self,
        read_state: unread::ReadState,
        merged: merged::MergedState,
        turn_starts: Option<turns::TurnStarts>,
        snoozes: snooze::Snoozes,
        fix_requests: fix_requests::FixRequests,
        merge_watermarks: merged::Watermarks,
    ) {
        let mut inner = self.inner.lock().unwrap();
        inner.merge_watermarks = merge_watermarks;
        inner.snoozes = snoozes;
        inner.fix_requests = fix_requests;
        inner.snapshot.merged = merged.clone();
        inner.merged = merged;
        inner.read_state = read_state;
        inner.turn_starts = turn_starts;
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner.lock().unwrap().snapshot.clone()
    }

    /// Claims the PR filed under `key` for asking Copilot to fix its
    /// conflict. `Err` is the message the row shows: the PR has left the
    /// Snapshot, or a fix is being asked for or was asked for and is still
    /// live. This is what keeps one conflict to one comment, so the caller
    /// must post only on `Ok`, and then owes exactly one of
    /// [`PrState::fix_requested`] or [`PrState::abandon_fix`].
    pub fn begin_fix(&self, key: &str) -> Result<PullRequest, String> {
        let mut inner = self.inner.lock().unwrap();
        let Some(pr) = inner.snapshot.prs.iter().find(|pr| unread::key(pr) == key) else {
            return Err("That PR is no longer in the list.".into());
        };
        if pr.fix_requested {
            return Err("Copilot has already been asked to fix this.".into());
        }
        let pr = pr.clone();
        if !inner.fixes_posting.insert(key.to_string()) {
            return Err("Copilot is already being asked to fix this.".into());
        }
        Ok(pr)
    }

    /// The request claimed by [`PrState::begin_fix`] was not posted, so the
    /// fix can be asked for again.
    pub fn abandon_fix(&self, key: &str) {
        self.inner.lock().unwrap().fixes_posting.remove(key);
    }

    /// Claims the next sync. `None` means one is already under way or asked
    /// for, and the caller must not ask for another: this is what keeps a
    /// second press of Sync now from starting a second sync. On `Some` a sync
    /// must follow, since only its end ([`PrState::sync_succeeded`],
    /// [`PrState::sync_failed`] or [`PrState::unconfigured`]) releases the
    /// claim.
    pub fn begin_sync(&self) -> Option<Effects> {
        let mut inner = self.inner.lock().unwrap();
        if inner.snapshot.syncing {
            return None;
        }
        inner.snapshot.syncing = true;
        // The sync beginning now reads every PR after the writes so far.
        inner.acted.clear();
        Some(inner.no_effects())
    }

    /// A sync fetched `open` and read `catch_up` from GitHub's merged lists.
    /// The merges enter the merged list and the merge watermarks move past
    /// them together. Unread counts are computed against the read watermarks
    /// as they are now, not as they were when the fetch started.
    ///
    /// A repo the fetch failed on keeps the rows the Snapshot has for it, so
    /// their read watermarks, turn starts and snoozes survive, and the
    /// Snapshot names the failure in `sync_error`. A kept row is not proof
    /// its PR is open: it leaves when the catch-up reports the PR merged,
    /// and it never takes an entry out of the merged list.
    pub fn sync_succeeded(
        &self,
        open: impl Into<OpenPrs>,
        catch_up: merged::CatchUp,
        now_epoch_ms: u64,
    ) -> Effects {
        let OpenPrs {
            mut prs,
            failed_repos,
        } = open.into();
        let mut inner = self.inner.lock().unwrap();
        let inner = &mut *inner;
        let merged_now: HashSet<String> = catch_up.merged.iter().map(merged::key).collect();
        let mut kept: Vec<PullRequest> = std::mem::take(&mut inner.snapshot.prs)
            .into_iter()
            .filter(|pr| {
                failed_repos
                    .iter()
                    .any(|repo| repo.eq_ignore_ascii_case(&pr.repo))
            })
            .filter(|pr| !merged_now.contains(&unread::key(pr)))
            .collect();
        for pr in &mut kept {
            // Back to what GitHub's state made of it, as the passes below
            // expect of every row; a fix request still live hands it over
            // again.
            if let Some(displaced) = inner.displaced_turns.remove(&unread::key(pr)) {
                fix_requests::take_back(pr, displaced);
            }
        }
        // Before the kept rows join: only a row GitHub just answered shows
        // its PR open, and so reopened if the merged list has it.
        let merged_changed = merged::apply(&prs, catch_up.merged, &mut inner.merged);
        if !kept.is_empty() {
            prs.append(&mut kept);
            // Most recently updated first, as the fetch orders its own rows.
            prs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        }
        let watermarks_changed = inner.merge_watermarks != catch_up.watermarks;
        inner.merge_watermarks = catch_up.watermarks;
        let fixes_changed = fix_requests::apply(
            &mut prs,
            &mut inner.fix_requests,
            &mut inner.displaced_turns,
            now_epoch_ms,
        );
        // Before the unread pass: that pass baselines first-seen PRs into the
        // watermarks, and the turn pass tells first-seen by their absence.
        let turns_changed = turns::apply(
            &mut prs,
            &mut inner.turn_starts,
            &inner.read_state,
            now_epoch_ms,
        );
        let read_changed = unread::apply(&mut prs, &mut inner.read_state);
        let snoozes_changed = snooze::apply(&prs, &mut inner.snoozes, now_epoch_ms);
        for pr in &mut prs {
            if let Some(&action) = inner.acted.get(&unread::key(pr)) {
                mark_acted(pr, action);
            }
        }
        inner.snapshot = Snapshot {
            prs,
            merged: inner.merged.clone(),
            snoozed: Vec::new(),
            has_synced: true,
            last_sync_at: Some(now_epoch_ms),
            sync_error: partial_sync_error(&failed_repos),
            syncing: false,
        };
        inner.mirror_snoozes();
        Effects {
            snapshot: inner.snapshot.clone(),
            save_read: read_changed.then(|| inner.read_state.clone()),
            save_turns: turns_changed.then(|| inner.turn_starts.clone()).flatten(),
            save_merged: merged_changed.then(|| inner.merged.clone()),
            save_merge_watermarks: watermarks_changed.then(|| inner.merge_watermarks.clone()),
            save_snoozes: snoozes_changed.then(|| inner.snoozes.clone()),
            save_fix_requests: fixes_changed.then(|| inner.fix_requests.clone()),
            tray_count: Some(inner.tray_count()),
        }
    }

    /// A sync failed: keep the last known list and its sync time and surface
    /// only the error. The tray is left alone, since a stale count beats a
    /// vanishing one.
    pub fn sync_failed(&self, message: String) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        inner.snapshot.sync_error = Some(message);
        inner.snapshot.syncing = false;
        inner.no_effects()
    }

    /// No token or no repos: clear any list left over from previous settings,
    /// but keep the read watermarks and merged list for when a token comes
    /// back. The turn starts are forgotten: every PR has left the Snapshot,
    /// and nothing watches the turns until syncing resumes. The snoozes and
    /// the fix requests go with the PRs they were made for. The merge
    /// watermarks stay, so the merges made meanwhile are caught up once
    /// syncing resumes.
    pub fn unconfigured(&self) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        let inner = &mut *inner;
        inner.snapshot = Snapshot::default();
        let turns_changed = turns::forget_starts(&mut inner.turn_starts);
        let snoozes_changed = !inner.snoozes.is_empty();
        inner.snoozes.clear();
        let fixes_changed = !inner.fix_requests.is_empty();
        inner.fix_requests.clear();
        inner.displaced_turns.clear();
        Effects {
            snapshot: inner.snapshot.clone(),
            save_read: None,
            save_turns: turns_changed.then(|| inner.turn_starts.clone()).flatten(),
            save_merged: None,
            save_merge_watermarks: None,
            save_snoozes: snoozes_changed.then(|| inner.snoozes.clone()),
            save_fix_requests: fixes_changed.then(|| inner.fix_requests.clone()),
            tray_count: Some(inner.tray_count()),
        }
    }

    pub fn mark_read(&self, key: &str) -> Effects {
        self.mark(Some(key))
    }

    pub fn mark_all_read(&self) -> Effects {
        self.mark(None)
    }

    /// Moves the read watermark of the matching PR (or all PRs, for `None`)
    /// to its newest activity in the Snapshot. Anchoring to activity the app
    /// has actually seen means anything that lands on GitHub afterwards stays
    /// unread. Reading is not acting, so the turn starts and the tray count
    /// come out as they went in.
    fn mark(&self, only: Option<&str>) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        let inner = &mut *inner;
        for pr in &mut inner.snapshot.prs {
            let key = unread::key(pr);
            if only.is_none_or(|k| k == key) {
                pr.unread_count = 0;
                pr.bot_unread_count = 0;
                inner.read_state.insert(key, unread::read_watermark(pr));
            }
        }
        Effects {
            snapshot: inner.snapshot.clone(),
            save_read: Some(inner.read_state.clone()),
            save_turns: None,
            save_merged: None,
            save_merge_watermarks: None,
            save_snoozes: None,
            save_fix_requests: None,
            tray_count: Some(inner.tray_count()),
        }
    }

    /// Parks the matching PR until it has news or `expires_at` (epoch ms)
    /// passes; with `None`, until it has news. News is measured from the
    /// last successful sync, not from this
    /// call: that sync is the row the viewer saw. Nothing happens for a key that is not a Mine or Participated
    /// PR in the Snapshot. The read watermark stays where it is: snoozing is
    /// not reading.
    pub fn snooze(&self, key: &str, expires_at: Option<u64>) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        let inner = &mut *inner;
        // Every PR in the Snapshot came from a successful sync, so a missing
        // sync time means there is no PR to find either.
        let baseline_at = inner.snapshot.last_sync_at.unwrap_or_default();
        let parked = inner
            .snapshot
            .prs
            .iter()
            .find(|pr| unread::key(pr) == key && snooze::can_snooze(pr))
            .map(|pr| snooze::entry(pr, baseline_at, expires_at));
        let changed = parked.is_some();
        if let Some(entry) = parked {
            inner.snoozes.insert(key.to_string(), entry);
        }
        inner.snooze_effects(changed)
    }

    /// Wakes the matching PR by hand.
    pub fn wake(&self, key: &str) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        let changed = inner.snoozes.remove(key).is_some();
        inner.snooze_effects(changed)
    }

    /// The clock reached `now_epoch_ms`: wakes every PR whose snooze has run
    /// out, and gives back every PR whose fix request has outlived its hour
    /// with the conflict still there. Needs no sync, so a failing or
    /// rate-limited GitHub cannot keep a row parked or waiting on Copilot.
    pub fn expire(&self, now_epoch_ms: u64) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        let inner = &mut *inner;
        let snoozes_changed = snooze::wake_expired(&mut inner.snoozes, now_epoch_ms);
        let expired = fix_requests::expire(&mut inner.fix_requests, now_epoch_ms);
        let mut turns_changed = false;
        for key in &expired {
            let displaced = inner.displaced_turns.remove(key);
            let Some(pr) = inner
                .snapshot
                .prs
                .iter_mut()
                .find(|pr| unread::key(pr) == *key)
            else {
                continue;
            };
            let was_yours = pr.turn == Some(Turn::Yours);
            fix_requests::take_back(pr, displaced.unwrap_or(pr.turn));
            // The viewer's turn begins again here, not when the conflict
            // first showed up: the hour with Copilot was not their wait.
            if pr.turn == Some(Turn::Yours)
                && !was_yours
                && turns::begin(&mut inner.turn_starts, key, now_epoch_ms)
            {
                pr.turn_since = Some(now_epoch_ms);
                turns_changed = true;
            }
        }
        inner.mirror_snoozes();
        let changed = snoozes_changed || !expired.is_empty();
        Effects {
            snapshot: inner.snapshot.clone(),
            save_read: None,
            save_turns: turns_changed.then(|| inner.turn_starts.clone()).flatten(),
            save_merged: None,
            save_merge_watermarks: None,
            save_snoozes: snoozes_changed.then(|| inner.snoozes.clone()),
            save_fix_requests: (!expired.is_empty()).then(|| inner.fix_requests.clone()),
            tray_count: changed.then(|| inner.tray_count()),
        }
    }

    /// When the clock next has something for [`PrState::expire`] to do, in
    /// epoch ms.
    pub fn next_expiry(&self) -> Option<u64> {
        let inner = self.inner.lock().unwrap();
        snooze::next_expiry(&inner.snoozes)
            .into_iter()
            .chain(fix_requests::next_expiry(&inner.fix_requests))
            .min()
    }

    /// Copilot was asked, at `now_epoch_ms`, to fix the conflict on the
    /// matching PR, which waits on Copilot from here. Call it only after the
    /// request was posted. Nothing happens for a key that is not in the
    /// Snapshot, or that already has a live request: the hour is not
    /// restarted.
    pub fn fix_requested(&self, key: &str, now_epoch_ms: u64) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        let inner = &mut *inner;
        inner.fixes_posting.remove(key);
        let Some(pr) = inner
            .snapshot
            .prs
            .iter_mut()
            .find(|pr| unread::key(pr) == key && !pr.fix_requested)
        else {
            return inner.no_effects();
        };
        let displaced = fix_requests::hand_over(pr);
        inner.displaced_turns.insert(key.to_string(), displaced);
        inner
            .fix_requests
            .insert(key.to_string(), fix_requests::entry(now_epoch_ms));
        let mut turns_changed = false;
        if pr.turn != Some(Turn::Yours) {
            pr.turn_since = None;
            turns_changed = turns::end(&mut inner.turn_starts, key);
        }
        Effects {
            snapshot: inner.snapshot.clone(),
            save_read: None,
            save_turns: turns_changed.then(|| inner.turn_starts.clone()).flatten(),
            save_merged: None,
            save_merge_watermarks: None,
            save_snoozes: None,
            save_fix_requests: Some(inner.fix_requests.clone()),
            tray_count: Some(inner.tray_count()),
        }
    }

    /// The PR filed under `key` as the Snapshot has it, for a write to act
    /// on. `head` is the head commit of the row the user confirmed. `Err` is
    /// the message the row shows: the PR has left the Snapshot, it is
    /// snoozed, or a sync has moved it past `head` since that row was drawn,
    /// when the write would land on commits the user has not been shown.
    pub fn to_act_on(&self, key: &str, head: &str) -> Result<PullRequest, String> {
        let inner = self.inner.lock().unwrap();
        let Some(pr) = inner.snapshot.prs.iter().find(|pr| unread::key(pr) == key) else {
            return Err("That PR is no longer in the list.".into());
        };
        if inner.snoozes.contains_key(key) {
            return Err("That PR is snoozed. Wake it first.".into());
        }
        if pr.head_oid != head {
            return Err("That PR has new commits. Check it, then try again.".into());
        }
        Ok(pr.clone())
    }

    /// `action` was carried out on the matching PR on GitHub. The row says
    /// so and offers nothing from here until a sync that began after the
    /// write lands: what the PR offered was true of a PR that has just
    /// changed, and so is the answer of a sync already under way. Call it
    /// only after the write went through.
    pub fn acted(&self, key: &str, action: PrAction) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        inner.acted.insert(key.to_string(), action);
        if let Some(pr) = inner
            .snapshot
            .prs
            .iter_mut()
            .find(|pr| unread::key(pr) == key)
        {
            mark_acted(pr, action);
        }
        inner.no_effects()
    }

    pub fn dismiss_merged(&self, key: &str) -> Effects {
        self.edit_merged(|merged| merged.retain(|e| merged::key(e) != key))
    }

    pub fn dismiss_all_merged(&self) -> Effects {
        self.edit_merged(|merged| merged.clear())
    }

    /// The tray is left alone: a merged PR waits on nobody.
    fn edit_merged(&self, edit: impl FnOnce(&mut merged::MergedState)) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        edit(&mut inner.merged);
        inner.snapshot.merged = inner.merged.clone();
        Effects {
            snapshot: inner.snapshot.clone(),
            save_read: None,
            save_turns: None,
            save_merged: Some(inner.merged.clone()),
            save_merge_watermarks: None,
            save_snoozes: None,
            save_fix_requests: None,
            tray_count: None,
        }
    }

    /// Keys of the merged PRs to ask GitHub about; see
    /// [`merged::awaiting_deploy`].
    pub fn awaiting_deploy(&self, now_epoch_ms: u64) -> Vec<String> {
        merged::awaiting_deploy(&self.inner.lock().unwrap().merged, now_epoch_ms)
    }

    /// GitHub answered where the deploys of some merged PRs stand. The tray
    /// is left alone: a merged PR waits on nobody.
    pub fn deploys_found(&self, found: HashMap<String, merged::Deploy>) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        let changed = merged::apply_deploys(&found, &mut inner.merged);
        // The unconfigured Snapshot shows no Merged section.
        if inner.snapshot.has_synced {
            inner.snapshot.merged = inner.merged.clone();
        }
        Effects {
            save_merged: changed.then(|| inner.merged.clone()),
            ..inner.no_effects()
        }
    }

    /// `repo` left the watchlist, so its merge watermark goes: added back, it
    /// is seeded again and shows none of the merges made in between. Without
    /// this the watermark would last until the next successful sync, and a
    /// repo added back sooner would be caught up as if never removed.
    pub fn unwatch(&self, repo: &str) -> Effects {
        let mut inner = self.inner.lock().unwrap();
        let before = inner.merge_watermarks.len();
        inner
            .merge_watermarks
            .retain(|watched, _| !watched.eq_ignore_ascii_case(repo));
        let changed = inner.merge_watermarks.len() != before;
        Effects {
            save_merge_watermarks: changed.then(|| inner.merge_watermarks.clone()),
            ..inner.no_effects()
        }
    }

    /// Where the next sync's merged catch-up starts from; see
    /// [`merged::Watermarks`].
    pub fn merge_watermarks(&self) -> merged::Watermarks {
        self.inner.lock().unwrap().merge_watermarks.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_tasks;
    use crate::github::{AgentTask, BlockedReason, MergeMethod, PrAction, Section, Turn};
    use crate::merged::testing::watermarks;
    use serde_json::json;

    const T1: &str = "2026-07-02T00:00:00Z";
    const T2: &str = "2026-07-03T00:00:00Z";
    const NOW_MS: u64 = 1_784_205_296_000;

    /// A PR you take part in, so one that can carry unread activity.
    fn pr(repo: &str, number: u64, activity: &[&str]) -> PullRequest {
        PullRequest {
            number,
            title: "Fix the thing".into(),
            url: format!("https://github.com/{repo}/pull/{number}"),
            repo: repo.into(),
            author: "someone".into(),
            author_is_bot: false,
            avatar_url: "https://avatars.example/someone".into(),
            owner_avatar_url: "https://avatars.example/acme".into(),
            created_at: "2026-07-01T00:00:00Z".into(),
            updated_at: "2026-07-01T00:00:00Z".into(),
            section: Section::Participated,
            blocked_reasons: vec![],
            is_draft: false,
            review_requested: false,
            team_review_requested: false,
            awaiting_review: false,
            approved: false,
            merge_queue_position: None,
            merge_queue_eta: None,
            failing_checks: Vec::new(),
            failing_checks_truncated: false,
            checks_running: false,
            auto_merge: false,
            threads_open: false,
            ready_to_merge: false,
            turn: None,
            turn_since: None,
            can_fix_conflict: false,
            fix_requested: false,
            agent_task: None,
            agent_task_updated_at: None,
            actions: Vec::new(),
            acted: None,
            merge_method: MergeMethod::Merge,
            base_branch: String::new(),
            head_oid: String::new(),
            mergeability_unknown: false,
            node_id: String::new(),
            database_id: None,
            unread_count: 0,
            bot_unread_count: 0,
            activity: activity.iter().map(|t| t.to_string()).collect(),
            bot_activity: vec![],
        }
    }

    /// A catch-up that read `merged`.
    fn merging(merged: Vec<merged::MergedPr>) -> merged::CatchUp {
        merged::CatchUp {
            merged,
            watermarks: HashMap::new(),
        }
    }

    /// State after two syncs: #7 was first seen with one comment and has
    /// gained a second, so it carries one unread; #8 is quiet.
    fn state_with_one_unread() -> PrState {
        let state = PrState::default();
        state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[T1]), pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[T1, T2]), pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        state
    }

    /// The same PR, waiting on you.
    fn yours(pr: PullRequest) -> PullRequest {
        PullRequest {
            turn: Some(Turn::Yours),
            ..pr
        }
    }

    #[test]
    fn a_fix_can_be_asked_only_for_a_pr_in_the_snapshot() {
        let state = state_with_one_unread();
        assert_eq!(state.begin_fix("acme/widgets#8").map(|pr| pr.number), Ok(8));
        assert!(state.begin_fix("acme/widgets#9").is_err());
        state.unconfigured();
        assert!(state.begin_fix("acme/widgets#7").is_err());
    }

    fn unread_counts(snapshot: &Snapshot) -> Vec<u64> {
        snapshot.prs.iter().map(|pr| pr.unread_count).collect()
    }

    #[test]
    fn a_sync_asked_for_while_one_is_in_flight_is_refused() {
        let state = state_with_one_unread();

        let begun = state.begin_sync().expect("no sync is in flight yet");
        assert!(begun.snapshot.syncing);
        assert_eq!(begun.tray_count, None);

        assert!(state.begin_sync().is_none());
        assert!(state.snapshot().syncing);
    }

    #[test]
    fn a_sync_can_be_asked_for_again_once_the_last_one_has_ended() {
        let state = PrState::default();

        state.begin_sync();
        let succeeded = state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        assert!(!succeeded.snapshot.syncing);

        assert!(state.begin_sync().is_some());
        let failed = state.sync_failed("Could not reach GitHub.".into());
        assert!(!failed.snapshot.syncing);

        assert!(state.begin_sync().is_some());
        let unconfigured = state.unconfigured();
        assert!(!unconfigured.snapshot.syncing);
        assert!(state.begin_sync().is_some());
    }

    /// A command landing mid-sync republishes the Snapshot, and the button
    /// must stay busy through it.
    #[test]
    fn a_command_during_a_sync_leaves_it_in_flight() {
        let state = state_with_one_unread();
        state.begin_sync();
        assert!(state.mark_all_read().snapshot.syncing);
        assert!(state.begin_sync().is_none());
    }

    #[test]
    fn a_failed_sync_keeps_the_pr_list_and_sets_only_the_error() {
        let state = PrState::default();
        let before = state
            .sync_succeeded(
                vec![pr("acme/widgets", 7, &[T1])],
                merged::CatchUp::default(),
                NOW_MS,
            )
            .snapshot;

        let effects = state.sync_failed("Could not reach GitHub.".into());

        let after = effects.snapshot;
        assert_eq!(after.sync_error.as_deref(), Some("Could not reach GitHub."));
        assert_eq!(after.prs.len(), 1);
        assert_eq!(after.prs[0].number, 7);
        assert_eq!(after.merged, before.merged);
        assert_eq!(after.has_synced, before.has_synced);
        assert_eq!(after.last_sync_at, Some(NOW_MS));
        assert_eq!(effects.save_read, None);
        assert_eq!(effects.save_merged, None);
    }

    #[test]
    fn a_failed_sync_does_not_change_the_tray_count() {
        let state = state_with_one_unread();
        let effects = state.sync_failed("Could not reach GitHub.".into());
        assert_eq!(effects.tray_count, None);
        assert_eq!(unread_counts(&effects.snapshot), [1, 0]);
    }

    #[test]
    fn a_successful_sync_clears_the_error_and_keeps_unread_out_of_the_tray() {
        let state = state_with_one_unread();
        state.sync_failed("Could not reach GitHub.".into());

        let effects = state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[T1, T2]), pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            NOW_MS + 1,
        );

        assert_eq!(effects.snapshot.sync_error, None);
        assert_eq!(effects.snapshot.last_sync_at, Some(NOW_MS + 1));
        assert_eq!(unread_counts(&effects.snapshot), [1, 0]);
        assert_eq!(effects.tray_count, Some(0));
    }

    #[test]
    fn the_tray_counts_the_prs_waiting_on_you_not_the_unread() {
        let state = PrState::default();
        let prs = |quiet: &[&str], busy: &[&str]| {
            vec![
                yours(pr("acme/widgets", 1, &[])),
                yours(pr("acme/widgets", 2, &[])),
                pr("acme/widgets", 3, quiet),
                PullRequest {
                    turn: Some(Turn::Theirs),
                    ..pr("acme/widgets", 4, busy)
                },
            ]
        };
        state.sync_succeeded(prs(&[], &[]), merged::CatchUp::default(), NOW_MS);

        let effects = state.sync_succeeded(
            prs(&[T1, T2], &[T1, T2, "2026-07-04T00:00:00Z"]),
            merged::CatchUp::default(),
            NOW_MS,
        );

        assert_eq!(unread_counts(&effects.snapshot), [0, 0, 2, 3]);
        assert_eq!(effects.tray_count, Some(2));
    }

    /// Reading is not acting: the PR still waits on you until a sync says
    /// otherwise.
    #[test]
    fn marking_read_leaves_the_tray_count_unchanged() {
        let state = PrState::default();
        let prs = |activity: &[&str]| {
            vec![
                yours(pr("acme/widgets", 7, activity)),
                pr("acme/widgets", 8, activity),
            ]
        };
        state.sync_succeeded(prs(&[]), merged::CatchUp::default(), NOW_MS);
        let synced = state.sync_succeeded(prs(&[T1]), merged::CatchUp::default(), NOW_MS);
        assert_eq!(synced.tray_count, Some(1));

        assert_eq!(state.mark_read("acme/widgets#7").tray_count, Some(1));
        let all = state.mark_all_read();
        assert_eq!(unread_counts(&all.snapshot), [0, 0]);
        assert_eq!(all.tray_count, Some(1));
    }

    #[test]
    fn a_sync_reports_the_watermarks_for_saving_only_when_they_changed() {
        let state = PrState::default();
        let first = state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[T1])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        assert_eq!(
            first.save_read,
            Some(HashMap::from([(
                "acme/widgets#7".to_string(),
                T1.to_string()
            )]))
        );

        let second = state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[T1])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        assert_eq!(second.save_read, None);
        assert_eq!(second.save_merged, None);
    }

    #[test]
    fn an_unconfigured_sync_clears_the_pr_list_and_keeps_the_read_watermarks() {
        let state = state_with_one_unread();

        let effects = state.unconfigured();

        assert!(effects.snapshot.prs.is_empty());
        assert!(!effects.snapshot.has_synced);
        assert_eq!(effects.save_read, None);
        assert_eq!(effects.tray_count, Some(0));
        // Had the watermark been dropped, #7 would be baselined as read here.
        let back = state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[T1, T2])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        assert_eq!(unread_counts(&back.snapshot), [1]);
    }

    #[test]
    fn mark_read_moves_the_watermark_to_the_seen_activity_and_clears_that_pr() {
        let state = PrState::default();
        let both = || vec![pr("acme/widgets", 7, &[T1]), pr("acme/widgets", 8, &[T1])];
        state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[]), pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        state.sync_succeeded(both(), merged::CatchUp::default(), NOW_MS);

        let effects = state.mark_read("acme/widgets#7");

        assert_eq!(unread_counts(&effects.snapshot), [0, 1]);
        let saved = effects.save_read.expect("watermarks need saving");
        assert_eq!(saved["acme/widgets#7"], T1);
        // Activity that lands after the mark is unread again.
        let mut later = both();
        later[0].activity.push(T2.to_string());
        let next = state.sync_succeeded(later, merged::CatchUp::default(), NOW_MS);
        assert_eq!(unread_counts(&next.snapshot), [1, 1]);
    }

    #[test]
    fn mark_all_read_clears_every_unread_count() {
        let state = PrState::default();
        state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[]), pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        let unread = state.sync_succeeded(
            vec![
                pr("acme/widgets", 7, &[T1]),
                pr("acme/widgets", 8, &[T1, T2]),
            ],
            merged::CatchUp::default(),
            NOW_MS,
        );
        assert_eq!(unread_counts(&unread.snapshot), [1, 2]);

        let effects = state.mark_all_read();

        assert_eq!(unread_counts(&effects.snapshot), [0, 0]);
        assert_eq!(unread_counts(&state.snapshot()), [0, 0]);
    }

    /// Unread counts come from the watermarks at the moment the result is
    /// applied, so a fetch that started earlier cannot bring back a badge
    /// cleared meanwhile.
    #[test]
    fn a_mark_read_between_a_fetch_starting_and_its_result_arriving_survives() {
        let state = state_with_one_unread();
        // The fetch starts and returns what GitHub has now.
        let fetched = vec![pr("acme/widgets", 7, &[T1, T2]), pr("acme/widgets", 8, &[])];

        state.mark_read("acme/widgets#7");
        let effects = state.sync_succeeded(fetched, merged::CatchUp::default(), NOW_MS);

        assert_eq!(unread_counts(&effects.snapshot), [0, 0]);
    }

    const SYNC_1: u64 = NOW_MS;
    const SYNC_2: u64 = NOW_MS + 180_000;
    const SYNC_3: u64 = NOW_MS + 360_000;
    const SYNC_4: u64 = NOW_MS + 540_000;

    fn sync_one(state: &PrState, pr: PullRequest, at: u64) -> Effects {
        state.sync_succeeded(vec![pr], merged::CatchUp::default(), at)
    }

    fn turn_since(effects: &Effects) -> Option<u64> {
        effects.snapshot.prs[0].turn_since
    }

    #[test]
    fn a_turn_starts_at_the_sync_that_first_saw_it_as_yours_and_stays_there() {
        let state = PrState::default();
        sync_one(&state, pr("acme/widgets", 7, &[]), SYNC_1);

        let became = sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_2);
        assert_eq!(turn_since(&became), Some(SYNC_2));

        let still = sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_3);
        assert_eq!(turn_since(&still), Some(SYNC_2));
    }

    /// The start is not derived from `updated_at`, which any unrelated
    /// comment moves.
    #[test]
    fn a_comment_that_moves_updated_at_does_not_move_the_turn_start() {
        let state = PrState::default();
        sync_one(&state, pr("acme/widgets", 7, &[]), SYNC_1);
        sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_2);

        let commented = PullRequest {
            updated_at: T2.into(),
            ..yours(pr("acme/widgets", 7, &[T2]))
        };
        let effects = sync_one(&state, commented, SYNC_3);

        assert_eq!(effects.snapshot.prs[0].updated_at, T2);
        assert_eq!(turn_since(&effects), Some(SYNC_2));
    }

    #[test]
    fn a_turn_that_ends_and_comes_back_starts_at_the_later_sync() {
        let state = PrState::default();
        sync_one(&state, pr("acme/widgets", 7, &[]), SYNC_1);
        sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_2);

        let ended = sync_one(&state, pr("acme/widgets", 7, &[]), SYNC_3);
        assert_eq!(turn_since(&ended), None);
        assert_eq!(ended.save_turns, Some(HashMap::new()));

        let again = sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_4);
        assert_eq!(turn_since(&again), Some(SYNC_4));
    }

    /// How long it had been waiting before Grapevine saw it is unknowable, so
    /// no start is claimed, the same way a first-seen PR is baselined as
    /// read. It stays unknown for as long as that turn lasts.
    #[test]
    fn a_pr_first_seen_already_yours_has_no_turn_start() {
        let state = PrState::default();

        let first = sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_1);
        assert_eq!(turn_since(&first), None);
        assert_eq!(first.tray_count, Some(1));

        let second = sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_2);
        assert_eq!(turn_since(&second), None);
    }

    #[test]
    fn a_pr_that_leaves_the_snapshot_loses_its_turn_start() {
        let state = PrState::default();
        sync_one(&state, pr("acme/widgets", 7, &[]), SYNC_1);
        let waiting = sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_2);
        assert_eq!(
            waiting.save_turns,
            Some(HashMap::from([(
                "acme/widgets#7".to_string(),
                Some(SYNC_2)
            )]))
        );

        // It merged, or its repo left the watchlist.
        let gone = state.sync_succeeded(vec![], merged::CatchUp::default(), SYNC_3);

        assert_eq!(gone.save_turns, Some(HashMap::new()));
    }

    #[test]
    fn turn_starts_survive_a_restart() {
        let before = PrState::default();
        sync_one(&before, pr("acme/widgets", 7, &[]), SYNC_1);
        let saved_read = before.mark_all_read().save_read.unwrap();
        let saved_turns = sync_one(&before, yours(pr("acme/widgets", 7, &[])), SYNC_2)
            .save_turns
            .expect("turn starts need saving");

        let after = PrState::default();
        after.restore(
            saved_read,
            vec![],
            Some(saved_turns),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );
        let effects = sync_one(&after, yours(pr("acme/widgets", 7, &[])), SYNC_3);

        assert_eq!(turn_since(&effects), Some(SYNC_2));
    }

    /// A turn that began while the app was quit is first observed at the
    /// next sync, so that is its start.
    #[test]
    fn a_known_pr_that_became_yours_while_the_app_was_quit_starts_at_the_next_sync() {
        let state = PrState::default();
        state.restore(
            HashMap::from([("acme/widgets#7".to_string(), T1.to_string())]),
            vec![],
            Some(HashMap::new()),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );

        let effects = sync_one(&state, yours(pr("acme/widgets", 7, &[T1])), SYNC_1);

        assert_eq!(turn_since(&effects), Some(SYNC_1));
    }

    /// An install that has read watermarks but has never tracked turns (an
    /// upgrade, or a lost file) knows its PRs yet has never watched a turn
    /// begin. Claiming "now" would show every waiting row as just started.
    #[test]
    fn an_install_that_never_tracked_turns_claims_no_start_for_turns_under_way() {
        let state = PrState::default();
        state.restore(
            HashMap::from([("acme/widgets#7".to_string(), T1.to_string())]),
            vec![],
            None,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );

        let first = sync_one(&state, yours(pr("acme/widgets", 7, &[T1])), SYNC_1);
        assert_eq!(turn_since(&first), None);
        assert_eq!(
            first.save_turns,
            Some(HashMap::from([("acme/widgets#7".to_string(), None)]))
        );
    }

    #[test]
    fn a_sync_reports_the_turn_starts_for_saving_only_when_they_changed() {
        let state = PrState::default();
        sync_one(&state, pr("acme/widgets", 7, &[]), SYNC_1);
        sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_2);

        let quiet = sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_3);

        assert_eq!(quiet.save_turns, None);
    }

    /// Nothing watches the turns during a spell without a token or repos, so
    /// a turn found still yours afterwards may not be the one that was
    /// timed. It claims neither its old start nor the sync that came back.
    #[test]
    fn an_unconfigured_spell_forgets_when_the_turns_started() {
        let state = PrState::default();
        sync_one(&state, pr("acme/widgets", 7, &[]), SYNC_1);
        sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_2);

        let cleared = state.unconfigured();
        assert_eq!(
            cleared.save_turns,
            Some(HashMap::from([("acme/widgets#7".to_string(), None)]))
        );
        assert_eq!(cleared.tray_count, Some(0));

        let back = sync_one(&state, yours(pr("acme/widgets", 7, &[])), SYNC_3);
        assert_eq!(turn_since(&back), None);
        assert_eq!(back.tray_count, Some(1));
    }

    const LAST_SYNC: u64 = 1_784_205_296_000; // 2026-07-16T12:34:56Z
    const BEFORE_SYNC: &str = "2026-07-16T12:00:00Z";
    const AFTER_SYNC: &str = "2026-07-16T13:00:00Z";
    const EXPIRES_AT: u64 = LAST_SYNC + 20 * 3_600_000;
    const KEY: &str = "acme/widgets#7";

    fn requested(pr: PullRequest) -> PullRequest {
        PullRequest {
            review_requested: true,
            ..yours(pr)
        }
    }

    /// One PR synced at `LAST_SYNC`, then snoozed.
    fn snoozed_state(pr: PullRequest) -> PrState {
        let state = PrState::default();
        sync_one(&state, pr, LAST_SYNC);
        state.snooze(KEY, Some(EXPIRES_AT));
        state
    }

    fn is_snoozed(effects: &Effects) -> bool {
        effects.snapshot.snoozed == [KEY]
    }

    #[test]
    fn snoozing_a_your_turn_pr_lowers_the_tray_count_by_one() {
        let state = PrState::default();
        let synced = state.sync_succeeded(
            vec![
                yours(pr("acme/widgets", 7, &[])),
                yours(pr("acme/widgets", 8, &[])),
            ],
            merged::CatchUp::default(),
            LAST_SYNC,
        );
        assert_eq!(synced.tray_count, Some(2));

        let effects = state.snooze(KEY, Some(EXPIRES_AT));

        assert_eq!(effects.tray_count, Some(1));
        assert!(is_snoozed(&effects));
        // The row stays in the Snapshot: the popover folds it, not drops it.
        assert_eq!(effects.snapshot.prs.len(), 2);
        // A later sync with nothing new keeps it out of the count.
        let next = state.sync_succeeded(
            vec![
                yours(pr("acme/widgets", 7, &[])),
                yours(pr("acme/widgets", 8, &[])),
            ],
            merged::CatchUp::default(),
            LAST_SYNC + 1,
        );
        assert_eq!(next.tray_count, Some(1));
    }

    #[test]
    fn a_human_comment_after_the_baseline_wakes_the_row_at_the_next_sync() {
        let state = snoozed_state(yours(pr("acme/widgets", 7, &[])));

        let effects = sync_one(
            &state,
            yours(pr("acme/widgets", 7, &[AFTER_SYNC])),
            LAST_SYNC + 1,
        );

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.tray_count, Some(1));
        assert_eq!(effects.save_snoozes, Some(HashMap::new()));
    }

    #[test]
    fn a_bot_comment_after_the_baseline_does_not_wake_the_row() {
        let state = snoozed_state(yours(pr("acme/widgets", 7, &[])));

        let commented = PullRequest {
            bot_activity: vec![AFTER_SYNC.to_string()],
            ..yours(pr("acme/widgets", 7, &[]))
        };
        let effects = sync_one(&state, commented, LAST_SYNC + 1);

        assert!(is_snoozed(&effects));
        assert_eq!(effects.tray_count, Some(0));
        assert_eq!(effects.save_snoozes, None);
    }

    /// The comment landed before the snooze and is still unread: the row was
    /// parked with it in view, so it is not news.
    #[test]
    fn unread_activity_older_than_the_baseline_does_not_wake_the_row() {
        let state = PrState::default();
        sync_one(&state, pr("acme/widgets", 7, &[]), LAST_SYNC - 1);
        let unread = sync_one(&state, pr("acme/widgets", 7, &[BEFORE_SYNC]), LAST_SYNC);
        assert_eq!(unread_counts(&unread.snapshot), [1]);
        state.snooze(KEY, Some(EXPIRES_AT));

        let effects = sync_one(&state, pr("acme/widgets", 7, &[BEFORE_SYNC]), LAST_SYNC + 1);

        assert!(is_snoozed(&effects));
        assert_eq!(unread_counts(&effects.snapshot), [1]);
    }

    #[test]
    fn snoozing_does_not_mark_the_row_read() {
        let state = state_with_one_unread();

        let effects = state.snooze(KEY, Some(EXPIRES_AT));

        assert_eq!(unread_counts(&effects.snapshot), [1, 0]);
        assert_eq!(effects.save_read, None);
    }

    #[test]
    fn a_review_request_arriving_after_the_snooze_wakes_the_row() {
        let state = snoozed_state(pr("acme/widgets", 7, &[]));

        let effects = sync_one(&state, requested(pr("acme/widgets", 7, &[])), LAST_SYNC + 1);

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.tray_count, Some(1));
    }

    #[test]
    fn a_review_request_already_outstanding_at_the_snooze_does_not_wake_the_row() {
        let state = snoozed_state(requested(pr("acme/widgets", 7, &[])));

        let effects = sync_one(&state, requested(pr("acme/widgets", 7, &[])), LAST_SYNC + 1);

        assert!(is_snoozed(&effects));
        assert_eq!(effects.tray_count, Some(0));
    }

    #[test]
    fn a_re_request_after_reviewing_wakes_the_row() {
        let state = snoozed_state(requested(pr("acme/widgets", 7, &[])));
        // You reviewed: the request is gone, and that alone is not news.
        let reviewed = sync_one(&state, pr("acme/widgets", 7, &[]), LAST_SYNC + 1);
        assert!(is_snoozed(&reviewed));

        let effects = sync_one(&state, requested(pr("acme/widgets", 7, &[])), LAST_SYNC + 2);

        assert!(effects.snapshot.snoozed.is_empty());
    }

    /// The popover opening and the sync loop's wait both run this, so no
    /// sync has to succeed for morning to arrive.
    #[test]
    fn an_expiry_that_passes_with_no_sync_wakes_the_row() {
        let state = snoozed_state(yours(pr("acme/widgets", 7, &[])));
        state.sync_failed("GitHub rate limit reached.".into());
        assert_eq!(state.next_expiry(), Some(EXPIRES_AT));

        let early = state.expire(EXPIRES_AT - 1);
        assert!(is_snoozed(&early));
        assert_eq!(early.save_snoozes, None);
        assert_eq!(early.tray_count, None);

        let effects = state.expire(EXPIRES_AT);

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.tray_count, Some(1));
        assert_eq!(effects.save_snoozes, Some(HashMap::new()));
        assert_eq!(state.next_expiry(), None);
    }

    #[test]
    fn a_sync_after_the_expiry_wakes_the_row() {
        let state = snoozed_state(yours(pr("acme/widgets", 7, &[])));

        let effects = sync_one(&state, yours(pr("acme/widgets", 7, &[])), EXPIRES_AT);

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.tray_count, Some(1));
    }

    /// One PR synced at `LAST_SYNC`, then snoozed with no limit.
    fn snoozed_without_limit(pr: PullRequest) -> PrState {
        let state = PrState::default();
        sync_one(&state, pr, LAST_SYNC);
        state.snooze(KEY, None);
        state
    }

    const YEAR_MS: u64 = 365 * 24 * 3_600_000;

    #[test]
    fn a_snooze_with_no_limit_outlasts_any_wait_with_no_news() {
        let state = snoozed_without_limit(yours(pr("acme/widgets", 7, &[])));
        assert_eq!(state.next_expiry(), None);

        let by_clock = state.expire(LAST_SYNC + YEAR_MS);
        assert!(is_snoozed(&by_clock));
        assert_eq!(by_clock.save_snoozes, None);

        let quiet = yours(pr("acme/widgets", 7, &[BEFORE_SYNC]));
        let by_sync = sync_one(&state, quiet, LAST_SYNC + YEAR_MS);
        assert!(is_snoozed(&by_sync));
        assert_eq!(by_sync.tray_count, Some(0));
    }

    #[test]
    fn a_snooze_with_no_limit_wakes_on_news() {
        let state = snoozed_without_limit(yours(pr("acme/widgets", 7, &[])));
        let commented = yours(pr("acme/widgets", 7, &[AFTER_SYNC]));
        assert!(!is_snoozed(&sync_one(&state, commented, LAST_SYNC + 1)));

        let state = snoozed_without_limit(pr("acme/widgets", 7, &[]));
        let asked = requested(pr("acme/widgets", 7, &[]));
        assert!(!is_snoozed(&sync_one(&state, asked, LAST_SYNC + 1)));
    }

    /// A limited snooze beside it must still be timed.
    #[test]
    fn the_next_expiry_passes_over_a_snooze_with_no_limit() {
        let state = PrState::default();
        let prs = vec![pr("acme/widgets", 7, &[]), pr("acme/widgets", 8, &[])];
        state.sync_succeeded(prs, merged::CatchUp::default(), LAST_SYNC);
        state.snooze(KEY, None);
        state.snooze("acme/widgets#8", Some(EXPIRES_AT));

        assert_eq!(state.next_expiry(), Some(EXPIRES_AT));
        let effects = state.expire(EXPIRES_AT);
        assert_eq!(effects.snapshot.snoozed, [KEY]);
    }

    #[test]
    fn a_snooze_with_no_limit_survives_a_restart() {
        let before = PrState::default();
        sync_one(&before, yours(pr("acme/widgets", 7, &[])), LAST_SYNC);
        let saved = before
            .snooze(KEY, None)
            .save_snoozes
            .expect("snoozes need saving");

        let after = PrState::default();
        after.restore(
            HashMap::new(),
            vec![],
            None,
            saved,
            HashMap::new(),
            HashMap::new(),
        );
        let effects = sync_one(
            &after,
            yours(pr("acme/widgets", 7, &[])),
            LAST_SYNC + YEAR_MS,
        );

        assert!(is_snoozed(&effects));
    }

    #[test]
    fn the_snoozed_set_survives_a_restart() {
        let before = PrState::default();
        sync_one(&before, yours(pr("acme/widgets", 7, &[])), LAST_SYNC);
        let saved = before
            .snooze(KEY, Some(EXPIRES_AT))
            .save_snoozes
            .expect("snoozes need saving");

        let after = PrState::default();
        after.restore(
            HashMap::new(),
            vec![],
            None,
            saved,
            HashMap::new(),
            HashMap::new(),
        );
        let effects = sync_one(&after, yours(pr("acme/widgets", 7, &[])), LAST_SYNC + 1);

        assert!(is_snoozed(&effects));
        assert_eq!(effects.tray_count, Some(0));
    }

    #[test]
    fn a_snoozed_pr_that_merges_drops_its_entry_and_appears_in_merged() {
        let state = snoozed_state(yours(pr("acme/widgets", 7, &[])));

        let effects = state.sync_succeeded(
            vec![],
            merging(vec![merged::testing::entry("acme/widgets", 7, T2)]),
            LAST_SYNC + 1,
        );

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.save_snoozes, Some(HashMap::new()));
        assert_eq!(effects.snapshot.merged.len(), 1);
        assert_eq!(effects.snapshot.merged[0].number, 7);
    }

    #[test]
    fn waking_by_hand_removes_the_entry_and_restores_the_row_to_the_tray_count() {
        let state = snoozed_state(yours(pr("acme/widgets", 7, &[])));

        let effects = state.wake(KEY);

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.tray_count, Some(1));
        assert_eq!(effects.save_snoozes, Some(HashMap::new()));
    }

    #[test]
    fn a_row_in_all_cannot_be_snoozed() {
        let state = PrState::default();
        let browse_only = PullRequest {
            section: Section::All,
            ..pr("acme/widgets", 7, &[])
        };
        sync_one(&state, browse_only, LAST_SYNC);

        let effects = state.snooze(KEY, Some(EXPIRES_AT));

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.save_snoozes, None);
    }

    /// You left the conversation: the row is now browse-only, where nothing
    /// is snoozed, so it must not stay folded or keep an entry.
    #[test]
    fn a_snoozed_pr_that_moves_to_all_drops_its_entry() {
        let state = snoozed_state(pr("acme/widgets", 7, &[]));

        let browse_only = PullRequest {
            section: Section::All,
            ..pr("acme/widgets", 7, &[])
        };
        let effects = sync_one(&state, browse_only, LAST_SYNC + 1);

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.save_snoozes, Some(HashMap::new()));
    }

    #[test]
    fn an_unconfigured_sync_drops_the_snoozes_with_the_prs() {
        let state = snoozed_state(yours(pr("acme/widgets", 7, &[])));

        let effects = state.unconfigured();

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.save_snoozes, Some(HashMap::new()));
    }

    const HOUR_MS: u64 = 3_600_000;
    const ASKED_AT: u64 = LAST_SYNC + 5_000;

    /// One of the viewer's PRs with a merge conflict Copilot can be asked to
    /// resolve: the viewer's turn until the fix is requested.
    fn conflicted(number: u64) -> PullRequest {
        PullRequest {
            section: Section::Mine,
            blocked_reasons: vec![BlockedReason::Conflict],
            can_fix_conflict: true,
            ..yours(pr("acme/widgets", number, &[]))
        }
    }

    /// #7 synced at `LAST_SYNC`, conflicted, with the fix requested since.
    fn fix_requested_state() -> PrState {
        let state = PrState::default();
        sync_one(&state, conflicted(7), LAST_SYNC);
        state.fix_requested(KEY, ASKED_AT);
        state
    }

    #[test]
    fn requesting_a_fix_on_a_your_turn_pr_lowers_the_tray_count_by_one() {
        let state = PrState::default();
        let synced = state.sync_succeeded(
            vec![conflicted(7), conflicted(8)],
            merged::CatchUp::default(),
            LAST_SYNC,
        );
        assert_eq!(synced.tray_count, Some(2));

        let effects = state.fix_requested(KEY, ASKED_AT);

        assert_eq!(effects.tray_count, Some(1));
        let row = &effects.snapshot.prs[0];
        assert!(row.fix_requested);
        assert_eq!(row.turn, Some(Turn::Theirs));
        assert_eq!(row.turn_since, None);
        // Still conflicting: the pill stays on the row.
        assert_eq!(row.blocked_reasons, [BlockedReason::Conflict]);
        assert!(!effects.snapshot.prs[1].fix_requested);
        // A later sync with the conflict still there keeps it out of the count.
        let next = state.sync_succeeded(
            vec![conflicted(7), conflicted(8)],
            merged::CatchUp::default(),
            LAST_SYNC + 180_000,
        );
        assert_eq!(next.tray_count, Some(1));
        assert!(next.snapshot.prs[0].fix_requested);
        assert_eq!(next.snapshot.prs[0].turn, Some(Turn::Theirs));
    }

    fn is_fixing(effects: &Effects) -> bool {
        effects.snapshot.prs[0].fix_requested
    }

    #[test]
    fn a_requested_fix_survives_a_restart() {
        let before = PrState::default();
        sync_one(&before, conflicted(7), LAST_SYNC);
        let saved = before
            .fix_requested(KEY, ASKED_AT)
            .save_fix_requests
            .expect("fix requests need saving");

        let after = PrState::default();
        after.restore(
            HashMap::new(),
            vec![],
            None,
            HashMap::new(),
            saved,
            HashMap::new(),
        );
        let effects = sync_one(&after, conflicted(7), LAST_SYNC + 180_000);

        assert!(is_fixing(&effects));
        assert_eq!(effects.tray_count, Some(0));
        assert_eq!(effects.save_fix_requests, None);
    }

    #[test]
    fn a_sync_that_finds_the_conflict_gone_removes_the_request_and_the_mark() {
        let state = fix_requested_state();
        let resolved = PullRequest {
            blocked_reasons: vec![],
            can_fix_conflict: false,
            ready_to_merge: true,
            ..conflicted(7)
        };

        let effects = sync_one(&state, resolved, LAST_SYNC + 180_000);

        assert!(!is_fixing(&effects));
        assert_eq!(effects.save_fix_requests, Some(HashMap::new()));
        // The row takes the turn its new state earned: ready, so yours.
        assert_eq!(effects.snapshot.prs[0].turn, Some(Turn::Yours));
        assert_eq!(effects.tray_count, Some(1));
        // A conflict that comes back later is a new one, to be asked about
        // again.
        let again = sync_one(&state, conflicted(7), LAST_SYNC + 360_000);
        assert!(!is_fixing(&again));
        assert!(state.begin_fix(KEY).is_ok());
    }

    /// GitHub reports no blocked reasons while it works mergeability out,
    /// which must not read as the conflict clearing.
    #[test]
    fn a_sync_that_finds_mergeability_unknown_keeps_the_request() {
        let state = fix_requested_state();
        let unsettled = PullRequest {
            blocked_reasons: vec![],
            can_fix_conflict: false,
            mergeability_unknown: true,
            ..conflicted(7)
        };

        let effects = sync_one(&state, unsettled, LAST_SYNC + 180_000);

        assert!(is_fixing(&effects));
        assert_eq!(effects.snapshot.prs[0].turn, Some(Turn::Theirs));
        assert_eq!(effects.tray_count, Some(0));
        assert_eq!(effects.save_fix_requests, None);
    }

    /// The popover opening and the sync loop's wait both run this, so no
    /// sync has to succeed for the hour to be up.
    #[test]
    fn an_hour_passing_with_no_sync_makes_the_row_yours_again() {
        let state = fix_requested_state();
        state.sync_failed("GitHub rate limit reached.".into());
        assert_eq!(state.next_expiry(), Some(ASKED_AT + HOUR_MS));

        let early = state.expire(ASKED_AT + HOUR_MS - 1);
        assert!(is_fixing(&early));
        assert_eq!(early.save_fix_requests, None);
        assert_eq!(early.tray_count, None);

        let effects = state.expire(ASKED_AT + HOUR_MS);

        assert!(!is_fixing(&effects));
        assert_eq!(effects.snapshot.prs[0].turn, Some(Turn::Yours));
        assert_eq!(effects.tray_count, Some(1));
        assert_eq!(effects.save_fix_requests, Some(HashMap::new()));
        assert_eq!(state.next_expiry(), None);
        // The control is back: the fix can be asked for again.
        assert!(state.begin_fix(KEY).is_ok());
    }

    /// The row goes back to what GitHub's state made of it, which is not
    /// always the viewer's turn.
    #[test]
    fn an_hour_passing_gives_the_row_back_the_turn_the_last_sync_found() {
        let state = fix_requested_state();
        let unsettled = PullRequest {
            blocked_reasons: vec![],
            can_fix_conflict: false,
            mergeability_unknown: true,
            turn: Some(Turn::Theirs),
            ..conflicted(7)
        };
        sync_one(&state, unsettled, LAST_SYNC + 180_000);

        let effects = state.expire(ASKED_AT + HOUR_MS);

        assert!(!is_fixing(&effects));
        assert_eq!(effects.snapshot.prs[0].turn, Some(Turn::Theirs));
        assert_eq!(turn_since(&effects), None);
        assert_eq!(effects.save_turns, None);
        assert_eq!(effects.tray_count, Some(0));
    }

    #[test]
    fn a_sync_after_the_hour_makes_the_row_yours_again() {
        let state = fix_requested_state();

        let effects = sync_one(&state, conflicted(7), ASKED_AT + HOUR_MS);

        assert!(!is_fixing(&effects));
        assert_eq!(effects.snapshot.prs[0].turn, Some(Turn::Yours));
        assert_eq!(effects.tray_count, Some(1));
    }

    /// The hour with Copilot was not the viewer's wait.
    #[test]
    fn a_turn_that_is_yours_again_after_the_hour_starts_afresh() {
        let by_clock = PrState::default();
        sync_one(&by_clock, pr("acme/widgets", 7, &[]), LAST_SYNC - 180_000);
        let before = sync_one(&by_clock, conflicted(7), LAST_SYNC);
        assert_eq!(turn_since(&before), Some(LAST_SYNC));
        let asked = by_clock.fix_requested(KEY, ASKED_AT);
        assert_eq!(turn_since(&asked), None);
        assert_eq!(asked.save_turns, Some(HashMap::new()));

        let expired = by_clock.expire(ASKED_AT + HOUR_MS);

        assert_eq!(turn_since(&expired), Some(ASKED_AT + HOUR_MS));
        assert_eq!(
            expired.save_turns,
            Some(HashMap::from([(KEY.to_string(), Some(ASKED_AT + HOUR_MS))]))
        );
        // The next sync keeps that start instead of moving it again.
        let synced = sync_one(&by_clock, conflicted(7), ASKED_AT + HOUR_MS + 60_000);
        assert_eq!(turn_since(&synced), Some(ASKED_AT + HOUR_MS));

        let by_sync = PrState::default();
        sync_one(&by_sync, pr("acme/widgets", 7, &[]), LAST_SYNC - 180_000);
        sync_one(&by_sync, conflicted(7), LAST_SYNC);
        by_sync.fix_requested(KEY, ASKED_AT);
        let late = sync_one(&by_sync, conflicted(7), ASKED_AT + HOUR_MS + 5);
        assert_eq!(turn_since(&late), Some(ASKED_AT + HOUR_MS + 5));
    }

    #[test]
    fn a_pr_with_a_requested_fix_that_merges_or_closes_drops_its_request() {
        let merged = fix_requested_state();
        let gone = merged::testing::entry("acme/widgets", 7, "2026-07-16T13:00:00Z");
        let effects = merged.sync_succeeded(vec![], merging(vec![gone]), LAST_SYNC + 180_000);
        assert_eq!(effects.save_fix_requests, Some(HashMap::new()));
        assert_eq!(effects.snapshot.merged.len(), 1);
        assert_eq!(merged.next_expiry(), None);

        let closed = fix_requested_state();
        let effects =
            closed.sync_succeeded(vec![], merged::CatchUp::default(), LAST_SYNC + 180_000);
        assert_eq!(effects.save_fix_requests, Some(HashMap::new()));
        // Reopened within the hour, it is not still waiting on Copilot.
        let reopened = sync_one(&closed, conflicted(7), LAST_SYNC + 360_000);
        assert!(!is_fixing(&reopened));
    }

    /// The review-request rule outranks every other turn rule, this one
    /// included.
    #[test]
    fn a_requested_fix_beside_a_review_asked_of_you_by_name_is_your_turn() {
        let state = PrState::default();
        sync_one(&state, pr("acme/widgets", 7, &[]), LAST_SYNC - 180_000);
        let before = sync_one(&state, requested(conflicted(7)), LAST_SYNC);
        assert_eq!(turn_since(&before), Some(LAST_SYNC));

        let asked = state.fix_requested(KEY, ASKED_AT);

        assert!(is_fixing(&asked));
        assert_eq!(asked.snapshot.prs[0].turn, Some(Turn::Yours));
        assert_eq!(asked.tray_count, Some(1));
        assert_eq!(turn_since(&asked), Some(LAST_SYNC));
        let next = sync_one(&state, requested(conflicted(7)), LAST_SYNC + 180_000);
        assert!(is_fixing(&next));
        assert_eq!(next.snapshot.prs[0].turn, Some(Turn::Yours));
        assert_eq!(turn_since(&next), Some(LAST_SYNC));
        // The review done, the row waits on Copilot like any other.
        let reviewed = sync_one(&state, conflicted(7), LAST_SYNC + 360_000);
        assert_eq!(reviewed.snapshot.prs[0].turn, Some(Turn::Theirs));
        assert_eq!(reviewed.tray_count, Some(0));
    }

    /// One conflict gets one comment: the command asks here before it posts.
    #[test]
    fn a_second_fix_cannot_be_asked_for_while_the_first_is_live() {
        let state = fix_requested_state();
        assert!(state.begin_fix(KEY).is_err());
        // Nor after a sync that still shows the conflict.
        sync_one(&state, conflicted(7), LAST_SYNC + 180_000);
        assert!(state.begin_fix(KEY).is_err());
        // Recording it twice does not restart the hour.
        let repeated = state.fix_requested(KEY, ASKED_AT + 600_000);
        assert_eq!(repeated.save_fix_requests, None);
        assert_eq!(state.next_expiry(), Some(ASKED_AT + HOUR_MS));
    }

    /// Two clicks that overlap must not both reach GitHub: the first is still
    /// posting when the second asks.
    #[test]
    fn a_second_fix_cannot_be_asked_for_while_the_first_is_being_posted() {
        let state = PrState::default();
        sync_one(&state, conflicted(7), LAST_SYNC);

        assert!(state.begin_fix(KEY).is_ok());
        assert!(state.begin_fix(KEY).is_err());

        // A post that failed frees the PR for another try.
        state.abandon_fix(KEY);
        assert!(state.begin_fix(KEY).is_ok());
        // One that went out hands over to the live request.
        state.fix_requested(KEY, ASKED_AT);
        assert!(state.begin_fix(KEY).is_err());
        state.expire(ASKED_AT + HOUR_MS);
        assert!(state.begin_fix(KEY).is_ok());
    }

    /// A draft shows no blocked reasons, conflicting or not, so going draft
    /// must not read as the conflict clearing.
    #[test]
    fn a_pr_converted_to_draft_keeps_its_request() {
        let state = fix_requested_state();
        let draft = PullRequest {
            is_draft: true,
            blocked_reasons: vec![],
            can_fix_conflict: false,
            turn: None,
            ..conflicted(7)
        };

        let effects = sync_one(&state, draft, LAST_SYNC + 180_000);

        assert!(is_fixing(&effects));
        assert_eq!(effects.save_fix_requests, None);
        // A draft carries no turn, handed over or not.
        assert_eq!(effects.snapshot.prs[0].turn, None);
        assert_eq!(effects.tray_count, Some(0));
        // Ready again within the hour, it still waits on Copilot.
        let ready = sync_one(&state, conflicted(7), LAST_SYNC + 360_000);
        assert!(is_fixing(&ready));
        assert!(state.begin_fix(KEY).is_err());
    }

    /// The comment went out, and the PR merged before that could be recorded.
    #[test]
    fn recording_a_fix_for_a_pr_that_left_the_snapshot_does_nothing() {
        let state = PrState::default();
        sync_one(&state, conflicted(7), LAST_SYNC);
        state.sync_succeeded(vec![], merged::CatchUp::default(), LAST_SYNC + 180_000);

        let effects = state.fix_requested(KEY, ASKED_AT + 180_000);

        assert_eq!(effects.save_fix_requests, None);
        assert_eq!(effects.tray_count, None);
        assert_eq!(state.next_expiry(), None);
    }

    #[test]
    fn a_row_with_a_requested_fix_snoozes_and_wakes_as_usual() {
        let state = fix_requested_state();

        let snoozed = state.snooze(KEY, Some(EXPIRES_AT));
        assert!(is_snoozed(&snoozed));
        assert!(is_fixing(&snoozed));

        let woken = state.wake(KEY);
        assert!(woken.snapshot.snoozed.is_empty());
        assert!(is_fixing(&woken));
        assert_eq!(woken.tray_count, Some(0));
    }

    #[test]
    fn an_unconfigured_sync_drops_the_fix_requests_with_the_prs() {
        let state = fix_requested_state();

        let effects = state.unconfigured();

        assert_eq!(effects.save_fix_requests, Some(HashMap::new()));
        let back = sync_one(&state, conflicted(7), LAST_SYNC + 180_000);
        assert!(!is_fixing(&back));
    }

    #[test]
    fn a_merged_pr_leaves_the_open_list_enters_merged_and_is_dismissed() {
        let state = PrState::default();
        let open = state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[T1]), pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        assert_eq!(open.snapshot.prs.len(), 2);
        assert!(open.snapshot.merged.is_empty());

        // Next fetch: #7 is gone from the open list and in the merged one.
        let live = vec![pr("acme/widgets", 8, &[])];
        let synced = state.sync_succeeded(
            live.clone(),
            merging(vec![merged::testing::entry("acme/widgets", 7, T2)]),
            NOW_MS,
        );

        assert_eq!(synced.snapshot.prs.len(), 1);
        assert_eq!(synced.snapshot.merged.len(), 1);
        assert_eq!(synced.snapshot.merged[0].number, 7);
        assert_eq!(synced.save_merged, Some(synced.snapshot.merged.clone()));

        // A later sync with no new merge keeps the entry and saves nothing.
        let quiet = state.sync_succeeded(live.clone(), merged::CatchUp::default(), NOW_MS);
        assert_eq!(quiet.snapshot.merged.len(), 1);
        assert_eq!(quiet.save_merged, None);

        let dismissed = state.dismiss_merged("acme/widgets#7");
        assert!(dismissed.snapshot.merged.is_empty());
        assert_eq!(dismissed.save_merged, Some(vec![]));
        let after = state.sync_succeeded(live, merged::CatchUp::default(), NOW_MS);
        assert!(after.snapshot.merged.is_empty());
    }

    /// A catch-up that read no merge and left `watermarks` behind.
    fn read_up_to(watermarks: merged::Watermarks) -> merged::CatchUp {
        merged::CatchUp {
            merged: vec![],
            watermarks,
        }
    }

    #[test]
    fn a_sync_reports_the_merge_watermarks_for_saving_only_when_they_changed() {
        let state = PrState::default();
        let seeded = watermarks(&[("acme/widgets", Some(T1))]);

        let first = state.sync_succeeded(vec![], read_up_to(seeded.clone()), NOW_MS);
        assert_eq!(first.save_merge_watermarks, Some(seeded.clone()));
        assert_eq!(state.merge_watermarks(), seeded);

        let second = state.sync_succeeded(vec![], read_up_to(seeded), NOW_MS);
        assert_eq!(second.save_merge_watermarks, None);
    }

    #[test]
    fn a_failed_sync_leaves_the_merge_watermarks_where_they_were() {
        let state = PrState::default();
        let seeded = watermarks(&[("acme/widgets", Some(T1))]);
        state.sync_succeeded(vec![], read_up_to(seeded.clone()), NOW_MS);

        let failed = state.sync_failed("Could not reach GitHub.".into());

        assert_eq!(failed.save_merge_watermarks, None);
        assert_eq!(state.merge_watermarks(), seeded);
    }

    #[test]
    fn restored_merge_watermarks_are_where_the_first_sync_starts_from() {
        let state = PrState::default();
        let saved = watermarks(&[("acme/widgets", Some(T1)), ("acme/gadgets", None)]);
        state.restore(
            HashMap::new(),
            vec![],
            None,
            HashMap::new(),
            HashMap::new(),
            saved.clone(),
        );
        assert_eq!(state.merge_watermarks(), saved);
    }

    /// The merges made while the token was missing are caught up once it is
    /// back, so the place to resume from must survive.
    #[test]
    fn an_unconfigured_sync_keeps_the_merge_watermarks() {
        let state = PrState::default();
        let seeded = watermarks(&[("acme/widgets", Some(T1))]);
        state.sync_succeeded(vec![], read_up_to(seeded.clone()), NOW_MS);

        let effects = state.unconfigured();

        assert_eq!(effects.save_merge_watermarks, None);
        assert_eq!(state.merge_watermarks(), seeded);
    }

    /// The removal matches the repo whatever its casing, as the watchlist
    /// does.
    #[test]
    fn a_repo_leaving_the_watchlist_loses_its_merge_watermark_at_once() {
        let state = PrState::default();
        state.sync_succeeded(
            vec![],
            read_up_to(watermarks(&[
                ("acme/widgets", Some(T1)),
                ("acme/gadgets", Some(T2)),
            ])),
            NOW_MS,
        );

        let effects = state.unwatch("Acme/Gadgets");

        let left = watermarks(&[("acme/widgets", Some(T1))]);
        assert_eq!(effects.save_merge_watermarks, Some(left.clone()));
        assert_eq!(state.merge_watermarks(), left);
        assert_eq!(state.unwatch("acme/gadgets").save_merge_watermarks, None);
    }

    fn deploy(state: merged::DeployState, completed_at: Option<&str>) -> merged::Deploy {
        merged::Deploy {
            state,
            completed_at: completed_at.map(String::from),
            url: "https://github.com/acme/widgets/actions/runs/2".into(),
        }
    }

    /// T2 in epoch ms, plus an hour: inside the day a merge is polled for.
    const AN_HOUR_AFTER_T2_MS: u64 = 1_783_036_800_000 + 3_600_000;

    fn state_with_merged(number: u64) -> PrState {
        let state = PrState::default();
        state.restore(
            HashMap::new(),
            vec![merged::testing::entry("acme/widgets", number, T2)],
            None,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );
        state.sync_succeeded(vec![], merged::CatchUp::default(), NOW_MS);
        state
    }

    #[test]
    fn a_merged_pr_reports_deploying_then_deployed_and_is_then_left_alone() {
        let state = state_with_merged(7);
        let key = "acme/widgets#7".to_string();
        assert_eq!(state.awaiting_deploy(AN_HOUR_AFTER_T2_MS), [key.as_str()]);

        let deploying = deploy(merged::DeployState::Deploying, None);
        let effects = state.deploys_found(HashMap::from([(key.clone(), deploying.clone())]));
        assert_eq!(effects.snapshot.merged[0].deploy, Some(deploying));
        assert_eq!(effects.save_merged, Some(effects.snapshot.merged.clone()));
        assert_eq!(effects.tray_count, None);
        assert_eq!(state.awaiting_deploy(AN_HOUR_AFTER_T2_MS), [key.as_str()]);

        let deployed = deploy(merged::DeployState::Deployed, Some("2026-07-03T00:09:00Z"));
        let effects = state.deploys_found(HashMap::from([(key, deployed.clone())]));
        assert_eq!(effects.snapshot.merged[0].deploy, Some(deployed));
        assert!(state.awaiting_deploy(AN_HOUR_AFTER_T2_MS).is_empty());
    }

    #[test]
    fn a_deploy_answer_that_changes_nothing_saves_nothing() {
        let state = state_with_merged(7);
        let found = HashMap::from([(
            "acme/widgets#7".to_string(),
            deploy(merged::DeployState::Deploying, None),
        )]);
        state.deploys_found(found.clone());
        assert_eq!(state.deploys_found(found).save_merged, None);
    }

    #[test]
    fn a_dismissed_merged_pr_is_no_longer_asked_about() {
        let state = state_with_merged(7);
        state.dismiss_merged("acme/widgets#7");
        assert!(state.awaiting_deploy(AN_HOUR_AFTER_T2_MS).is_empty());
    }

    /// The deploy survives the syncs that follow: a sync rebuilds the
    /// Snapshot from the merged list.
    #[test]
    fn a_found_deploy_survives_the_next_sync() {
        let state = state_with_merged(7);
        let failed = deploy(merged::DeployState::Failed, Some("2026-07-03T00:09:00Z"));
        state.deploys_found(HashMap::from([(
            "acme/widgets#7".to_string(),
            failed.clone(),
        )]));
        let effects = state.sync_succeeded(vec![], merged::CatchUp::default(), NOW_MS + 1);
        assert_eq!(effects.snapshot.merged[0].deploy, Some(failed));
    }

    #[test]
    fn a_deploy_found_while_unconfigured_does_not_bring_the_merged_section_back() {
        let state = state_with_merged(7);
        state.unconfigured();
        let effects = state.deploys_found(HashMap::from([(
            "acme/widgets#7".to_string(),
            deploy(merged::DeployState::Deploying, None),
        )]));
        assert!(effects.snapshot.merged.is_empty());
        let back = state.sync_succeeded(vec![], merged::CatchUp::default(), NOW_MS + 1);
        assert!(back.snapshot.merged[0].deploy.is_some());
    }

    #[test]
    fn dismissing_a_merged_pr_leaves_the_tray_count_untouched() {
        let state = PrState::default();
        state.restore(
            HashMap::from([("acme/widgets#7".to_string(), T1.to_string())]),
            vec![
                merged::testing::entry("acme/widgets", 4, T2),
                merged::testing::entry("acme/widgets", 3, T1),
            ],
            None,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );
        state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[T1, T2]), pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            NOW_MS,
        );

        let effects = state.dismiss_merged("acme/widgets#3");

        assert_eq!(effects.tray_count, None);
        assert_eq!(effects.save_read, None);
        assert_eq!(effects.snapshot.merged.len(), 1);
        assert_eq!(effects.snapshot.merged[0].number, 4);
        assert_eq!(unread_counts(&effects.snapshot), [1, 0]);
    }

    #[test]
    fn dismissing_all_merged_empties_the_section_and_leaves_the_tray_count_untouched() {
        let state = PrState::default();
        state.restore(
            HashMap::new(),
            vec![merged::testing::entry("acme/widgets", 3, T1)],
            None,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );

        let effects = state.dismiss_all_merged();

        assert!(effects.snapshot.merged.is_empty());
        assert_eq!(effects.save_merged, Some(vec![]));
        assert_eq!(effects.tray_count, None);
    }

    #[test]
    fn restored_merged_prs_show_before_the_first_sync() {
        let state = PrState::default();
        state.restore(
            HashMap::new(),
            vec![merged::testing::entry("acme/widgets", 3, T1)],
            None,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );
        let snapshot = state.snapshot();
        assert_eq!(snapshot.merged.len(), 1);
        assert!(!snapshot.has_synced);
    }

    /// Unconfigured hides the Merged section so the popover shows setup, but
    /// the list comes back with the token.
    #[test]
    fn an_unconfigured_sync_hides_the_merged_list_without_losing_it() {
        let state = PrState::default();
        state.restore(
            HashMap::new(),
            vec![merged::testing::entry("acme/widgets", 3, T1)],
            None,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );

        let hidden = state.unconfigured();
        assert!(hidden.snapshot.merged.is_empty());
        assert_eq!(hidden.save_merged, None);

        let back = state.sync_succeeded(vec![], merged::CatchUp::default(), NOW_MS);
        assert_eq!(back.snapshot.merged.len(), 1);
    }

    /// Until the next sync says what the PR offers now, a row that was just
    /// acted on offers nothing, and says what was done to it: the same write
    /// must not be asked for twice.
    #[test]
    fn a_pr_that_was_acted_on_says_so_and_offers_nothing_until_the_next_sync() {
        let offering = |number| PullRequest {
            section: Section::Mine,
            actions: vec![PrAction::Merge, PrAction::EnableAutoMerge],
            ..pr("acme/widgets", number, &[])
        };
        let state = PrState::default();
        state.sync_succeeded(
            vec![offering(7), offering(8)],
            merged::CatchUp::default(),
            NOW_MS,
        );

        let effects = state.acted("acme/widgets#7", PrAction::EnableAutoMerge);

        assert_eq!(effects.snapshot.prs[0].actions, vec![]);
        assert_eq!(
            effects.snapshot.prs[0].acted,
            Some(PrAction::EnableAutoMerge)
        );
        assert_eq!(
            effects.snapshot.prs[1].actions,
            vec![PrAction::Merge, PrAction::EnableAutoMerge]
        );
        assert_eq!(effects.snapshot.prs[1].acted, None);

        state.begin_sync();
        let synced = state.sync_succeeded(
            vec![offering(7), offering(8)],
            merged::CatchUp::default(),
            NOW_MS,
        );
        assert_eq!(
            synced.snapshot.prs[0].actions,
            vec![PrAction::Merge, PrAction::EnableAutoMerge]
        );
        assert_eq!(synced.snapshot.prs[0].acted, None);
    }

    /// A sync already under way read the PR before the write, so it would
    /// put back the very action that was just carried out, and take away
    /// the word for it.
    #[test]
    fn a_sync_that_began_before_the_write_keeps_the_row_as_the_write_left_it() {
        let offering = || PullRequest {
            section: Section::Mine,
            actions: vec![PrAction::Merge],
            ..pr("acme/widgets", 7, &[])
        };
        let state = PrState::default();
        state.sync_succeeded(vec![offering()], merged::CatchUp::default(), NOW_MS);
        state.begin_sync();
        state.acted("acme/widgets#7", PrAction::Merge);

        let stale = state.sync_succeeded(vec![offering()], merged::CatchUp::default(), NOW_MS);
        assert_eq!(stale.snapshot.prs[0].actions, vec![]);
        assert_eq!(stale.snapshot.prs[0].acted, Some(PrAction::Merge));

        state.begin_sync();
        let fresh = state.sync_succeeded(vec![offering()], merged::CatchUp::default(), NOW_MS);
        assert_eq!(fresh.snapshot.prs[0].actions, vec![PrAction::Merge]);
        assert_eq!(fresh.snapshot.prs[0].acted, None);
    }

    /// The sync that would have said what the write did never landed, so
    /// the row has nothing newer to show than the write itself.
    #[test]
    fn a_failed_sync_leaves_the_row_as_the_write_left_it() {
        let offering = || PullRequest {
            section: Section::Mine,
            actions: vec![PrAction::Queue],
            ..pr("acme/widgets", 7, &[])
        };
        let state = PrState::default();
        state.sync_succeeded(vec![offering()], merged::CatchUp::default(), NOW_MS);
        state.acted("acme/widgets#7", PrAction::Queue);

        state.begin_sync();
        let failed = state.sync_failed("GitHub is unreachable.".into());
        assert_eq!(failed.snapshot.prs[0].actions, vec![]);
        assert_eq!(failed.snapshot.prs[0].acted, Some(PrAction::Queue));

        state.begin_sync();
        let landed = state.sync_succeeded(vec![offering()], merged::CatchUp::default(), NOW_MS);
        assert_eq!(landed.snapshot.prs[0].acted, None);
    }

    /// A row can outlive its PR by one click: the sync that drops the PR
    /// lands while the pointer is on its way to Confirm.
    #[test]
    fn a_pr_that_left_the_list_cannot_be_found_to_act_on() {
        let state = PrState::default();
        state.sync_succeeded(vec![at_head("abc123")], merged::CatchUp::default(), NOW_MS);
        assert_eq!(state.to_act_on(KEY, "abc123").unwrap().number, 7);

        state.sync_succeeded(vec![], merged::CatchUp::default(), NOW_MS);

        assert_eq!(
            state.to_act_on(KEY, "abc123").unwrap_err(),
            "That PR is no longer in the list."
        );
    }

    fn at_head(head: &str) -> PullRequest {
        PullRequest {
            head_oid: head.into(),
            ..pr("acme/widgets", 7, &[])
        }
    }

    /// The row was confirmed at one head and a sync has since replaced it:
    /// the write would land on commits the user was never shown.
    #[test]
    fn a_pr_that_moved_past_the_confirmed_row_cannot_be_acted_on() {
        let state = PrState::default();
        state.sync_succeeded(vec![at_head("abc123")], merged::CatchUp::default(), NOW_MS);
        state.sync_succeeded(vec![at_head("def456")], merged::CatchUp::default(), NOW_MS);

        assert_eq!(
            state.to_act_on(KEY, "abc123").unwrap_err(),
            "That PR has new commits. Check it, then try again."
        );
        assert!(state.to_act_on(KEY, "def456").is_ok());
    }

    #[test]
    fn a_snoozed_pr_cannot_be_acted_on() {
        let state = PrState::default();
        state.sync_succeeded(vec![at_head("abc123")], merged::CatchUp::default(), NOW_MS);
        state.snooze(KEY, Some(NOW_MS + 60_000));

        assert_eq!(
            state.to_act_on(KEY, "abc123").unwrap_err(),
            "That PR is snoozed. Wake it first."
        );
    }

    /// The `Snapshot` interface in `src/PrList.tsx` consumes this JSON
    /// verbatim: field names and section values are the wire contract, so a
    /// rename or a `rename_all` attribute here silently breaks the popover.
    #[test]
    fn snapshot_serializes_to_the_shape_the_frontend_expects() {
        let snapshot = Snapshot {
            prs: vec![PullRequest {
                number: 7,
                title: "Fix the thing".into(),
                url: "https://github.com/acme/widgets/pull/7".into(),
                repo: "acme/widgets".into(),
                author: "copilot".into(),
                author_is_bot: true,
                avatar_url: "https://avatars.example/copilot".into(),
                owner_avatar_url: "https://avatars.example/acme".into(),
                created_at: "2026-07-10T12:00:00Z".into(),
                updated_at: "2026-07-11T09:30:00Z".into(),
                section: Section::Mine,
                blocked_reasons: vec![BlockedReason::Ci],
                is_draft: true,
                review_requested: false,
                team_review_requested: false,
                awaiting_review: false,
                approved: true,
                merge_queue_position: Some(2),
                merge_queue_eta: Some(1_784_206_000_000),
                failing_checks: vec!["e2e-safari".into()],
                failing_checks_truncated: true,
                checks_running: true,
                auto_merge: true,
                threads_open: true,
                ready_to_merge: true,
                turn: Some(Turn::Yours),
                turn_since: Some(1_784_205_000_000),
                can_fix_conflict: true,
                fix_requested: true,
                agent_task: Some(AgentTask::NeedsYou),
                // Internal: it dates the turn, which goes out as turn_since.
                agent_task_updated_at: Some(1_784_205_000_000),
                actions: vec![
                    PrAction::Merge,
                    PrAction::Queue,
                    PrAction::UpdateBranch,
                    PrAction::EnableAutoMerge,
                    PrAction::DisableAutoMerge,
                ],
                acted: Some(PrAction::UpdateBranch),
                merge_method: MergeMethod::Rebase,
                base_branch: "main".into(),
                head_oid: "abc123".into(),
                // Internal: says how to read the reasons, not what to show.
                mergeability_unknown: true,
                // Internal: the frontend names a PR by key, never by node id.
                node_id: "PR_kwDOAAAAAA".into(),
                // Internal: only matches a task to its PR.
                database_id: Some(9001),
                unread_count: 3,
                bot_unread_count: 8,
                // Internal working data; must not leak into the payload.
                activity: vec!["2026-07-10T12:00:00Z".into()],
                bot_activity: vec!["2026-07-10T12:00:00Z".into()],
            }],
            merged: vec![merged::MergedPr {
                number: 3,
                title: "Ship the other thing".into(),
                url: "https://github.com/acme/widgets/pull/3".into(),
                repo: "acme/widgets".into(),
                author: "someone".into(),
                avatar_url: "https://avatars.example/someone".into(),
                owner_avatar_url: "https://avatars.example/acme".into(),
                merged_at: "2026-07-11T10:00:00Z".into(),
                deploy: Some(merged::Deploy {
                    state: merged::DeployState::Deployed,
                    completed_at: Some("2026-07-11T10:09:00Z".into()),
                    url: "https://github.com/acme/widgets/actions/runs/2".into(),
                }),
            }],
            snoozed: vec!["acme/widgets#7".into()],
            has_synced: true,
            last_sync_at: Some(1_784_205_296_000),
            sync_error: Some("Could not reach GitHub.".into()),
            syncing: true,
        };
        assert_eq!(
            serde_json::to_value(&snapshot).unwrap(),
            json!({
                "prs": [{
                    "number": 7,
                    "title": "Fix the thing",
                    "url": "https://github.com/acme/widgets/pull/7",
                    "repo": "acme/widgets",
                    "author": "copilot",
                    "author_is_bot": true,
                    "avatar_url": "https://avatars.example/copilot",
                    "owner_avatar_url": "https://avatars.example/acme",
                    "created_at": "2026-07-10T12:00:00Z",
                    "updated_at": "2026-07-11T09:30:00Z",
                    "section": "mine",
                    "blocked_reasons": ["ci"],
                    "is_draft": true,
                    "review_requested": false,
                    "team_review_requested": false,
                    "awaiting_review": false,
                    "approved": true,
                    "merge_queue_position": 2,
                    "merge_queue_eta": 1_784_206_000_000u64,
                    "failing_checks": ["e2e-safari"],
                    "failing_checks_truncated": true,
                    "checks_running": true,
                    "auto_merge": true,
                    "threads_open": true,
                    "ready_to_merge": true,
                    "turn": "yours",
                    "turn_since": 1_784_205_000_000u64,
                    "can_fix_conflict": true,
                    "fix_requested": true,
                    "agent_task": "needs_you",
                    "actions": [
                        "merge",
                        "queue",
                        "update_branch",
                        "enable_auto_merge",
                        "disable_auto_merge"
                    ],
                    "acted": "update_branch",
                    "merge_method": "rebase",
                    "base_branch": "main",
                    "head_oid": "abc123",
                    "unread_count": 3,
                    "bot_unread_count": 8
                }],
                "merged": [{
                    "number": 3,
                    "title": "Ship the other thing",
                    "url": "https://github.com/acme/widgets/pull/3",
                    "repo": "acme/widgets",
                    "author": "someone",
                    "avatar_url": "https://avatars.example/someone",
                    "owner_avatar_url": "https://avatars.example/acme",
                    "merged_at": "2026-07-11T10:00:00Z",
                    "deploy": {
                        "state": "deployed",
                        "completed_at": "2026-07-11T10:09:00Z",
                        "url": "https://github.com/acme/widgets/actions/runs/2"
                    }
                }],
                "snoozed": ["acme/widgets#7"],
                "has_synced": true,
                "last_sync_at": 1_784_205_296_000u64,
                "sync_error": "Could not reach GitHub.",
                "syncing": true
            })
        );
    }

    /// The row reads null as "start unknown" and keeps the updated time, so
    /// the field must serialize as null rather than being omitted.
    #[test]
    fn an_unknown_turn_start_serializes_as_null() {
        let value = serde_json::to_value(pr("acme/widgets", 7, &[])).unwrap();
        assert_eq!(value["turn_since"], json!(null));
    }

    /// The footer reads null as "never synced" / "no error", so the fields
    /// must serialize as null rather than being omitted.
    #[test]
    fn absent_sync_status_serializes_as_nulls() {
        let value = serde_json::to_value(Snapshot::default()).unwrap();
        assert_eq!(value["last_sync_at"], json!(null));
        assert_eq!(value["sync_error"], json!(null));
    }

    /// The same PR as a sync hands it over when the viewer's latest Copilot
    /// task on it is in `state`, last updated at `updated_at`.
    fn tasked(mut pr: PullRequest, state: AgentTask, updated_at: u64) -> PullRequest {
        agent_tasks::decide(&mut pr, state, Some(updated_at));
        pr
    }

    const TASK_AT: u64 = LAST_SYNC - 2 * HOUR_MS;

    #[test]
    fn a_task_waiting_for_the_viewer_is_counted_and_waits_from_its_last_update() {
        let state = PrState::default();
        // Seen before with no turn, so a turn found now would otherwise be
        // dated from this sync.
        sync_one(&state, pr("acme/widgets", 7, &[]), LAST_SYNC);

        let waiting = tasked(pr("acme/widgets", 7, &[]), AgentTask::NeedsYou, TASK_AT);
        let effects = sync_one(&state, waiting, LAST_SYNC + 180_000);

        assert_eq!(effects.tray_count, Some(1));
        assert_eq!(effects.snapshot.prs[0].turn, Some(Turn::Yours));
        assert_eq!(turn_since(&effects), Some(TASK_AT));
        assert_eq!(
            effects.save_turns,
            Some(HashMap::from([(KEY.to_string(), Some(TASK_AT))]))
        );
    }

    /// The wait is the task's, not that of whatever made the turn the
    /// viewer's before it.
    #[test]
    fn a_turn_already_the_viewers_waits_from_the_task_once_it_needs_them() {
        let state = PrState::default();
        sync_one(&state, pr("acme/widgets", 7, &[]), LAST_SYNC - 1);
        let began = sync_one(&state, yours(pr("acme/widgets", 7, &[])), LAST_SYNC);
        assert_eq!(turn_since(&began), Some(LAST_SYNC));

        let asked_at = LAST_SYNC + 60_000;
        let waiting = tasked(
            yours(pr("acme/widgets", 7, &[])),
            AgentTask::NeedsYou,
            asked_at,
        );
        let effects = sync_one(&state, waiting, LAST_SYNC + 180_000);

        assert_eq!(turn_since(&effects), Some(asked_at));
    }

    #[test]
    fn a_task_under_way_keeps_the_pr_out_of_the_tray_count() {
        let state = PrState::default();
        let working = tasked(conflicted(7), AgentTask::Working, TASK_AT);

        let effects = sync_one(&state, working, LAST_SYNC);

        assert_eq!(effects.tray_count, Some(0));
        assert_eq!(turn_since(&effects), None);
    }

    #[test]
    fn a_task_entering_waiting_for_the_viewer_wakes_a_snoozed_row() {
        let working = || tasked(conflicted(7), AgentTask::Working, TASK_AT);
        let state = snoozed_state(working());

        let still_working = sync_one(&state, working(), LAST_SYNC + 1);
        assert!(is_snoozed(&still_working));

        let waiting = tasked(conflicted(7), AgentTask::NeedsYou, LAST_SYNC + 2);
        let effects = sync_one(&state, waiting, LAST_SYNC + 3);

        assert!(effects.snapshot.snoozed.is_empty());
        assert_eq!(effects.tray_count, Some(1));
        assert_eq!(effects.save_snoozes, Some(HashMap::new()));
    }

    /// The viewer snoozed it knowing: only a task that stops for them again
    /// is news.
    #[test]
    fn a_row_snoozed_while_its_task_waits_for_the_viewer_stays_snoozed() {
        let waiting = || tasked(conflicted(7), AgentTask::NeedsYou, TASK_AT);
        let state = snoozed_state(waiting());

        let effects = sync_one(&state, waiting(), LAST_SYNC + 1);
        assert!(is_snoozed(&effects));
        assert_eq!(effects.tray_count, Some(0));

        // Answered, then stopped on a second question.
        let working = tasked(conflicted(7), AgentTask::Working, LAST_SYNC + 2);
        assert!(is_snoozed(&sync_one(&state, working, LAST_SYNC + 3)));
        let again = tasked(conflicted(7), AgentTask::NeedsYou, LAST_SYNC + 4);
        assert!(!is_snoozed(&sync_one(&state, again, LAST_SYNC + 5)));
    }

    #[test]
    fn a_task_on_the_pr_decides_in_place_of_a_requested_fix() {
        let state = fix_requested_state();

        let working = tasked(conflicted(7), AgentTask::Working, ASKED_AT + 1_000);
        let effects = sync_one(&state, working, LAST_SYNC + 180_000);
        let row = &effects.snapshot.prs[0];
        assert!(!row.fix_requested);
        assert_eq!(row.agent_task, Some(AgentTask::Working));
        assert_eq!(row.turn, Some(Turn::Theirs));

        // The request would keep the PR with Copilot for the rest of its
        // hour. The task says Copilot has stopped.
        let stopped = tasked(conflicted(7), AgentTask::Failed, ASKED_AT + 2_000);
        let effects = sync_one(&state, stopped, LAST_SYNC + 360_000);
        let row = &effects.snapshot.prs[0];
        assert!(!row.fix_requested);
        assert_eq!(row.turn, Some(Turn::Yours));
        assert_eq!(effects.tray_count, Some(1));
    }

    #[test]
    fn a_requested_fix_keeps_its_hour_through_a_task_and_applies_again_without_one() {
        let state = fix_requested_state();
        let working = tasked(conflicted(7), AgentTask::Working, ASKED_AT + 1_000);
        let during = sync_one(&state, working, LAST_SYNC + 180_000);
        assert_eq!(during.save_fix_requests, None);

        let no_task = sync_one(&state, conflicted(7), LAST_SYNC + 360_000);
        assert!(no_task.snapshot.prs[0].fix_requested);
        assert_eq!(no_task.snapshot.prs[0].turn, Some(Turn::Theirs));

        let after_the_hour = sync_one(&state, conflicted(7), ASKED_AT + HOUR_MS);
        assert!(!after_the_hour.snapshot.prs[0].fix_requested);
        assert_eq!(after_the_hour.snapshot.prs[0].turn, Some(Turn::Yours));
    }

    /// A sync whose tasks call failed or was held back shows no task at all.
    /// The wait it could not see is the one the viewer snoozed.
    #[test]
    fn a_sync_that_read_no_tasks_does_not_make_a_snoozed_wait_news_again() {
        let waiting = || tasked(conflicted(7), AgentTask::NeedsYou, TASK_AT);
        let state = snoozed_state(waiting());

        assert!(is_snoozed(&sync_one(&state, conflicted(7), LAST_SYNC + 1)));

        assert!(is_snoozed(&sync_one(&state, waiting(), LAST_SYNC + 2)));
    }

    /// Every PR Copilot has worked on has such a task. Left to decide, it
    /// would cancel the fix at the next sync and the row would offer it
    /// again.
    #[test]
    fn a_task_that_last_changed_before_the_fix_was_asked_for_yields_to_it() {
        for stale in [AgentTask::Settled, AgentTask::Failed] {
            let state = PrState::default();
            let before = tasked(conflicted(7), stale, ASKED_AT - 1);
            sync_one(&state, before.clone(), LAST_SYNC);

            let asked = state.fix_requested(KEY, ASKED_AT);
            assert!(asked.snapshot.prs[0].fix_requested);
            assert_eq!(asked.snapshot.prs[0].agent_task, None);

            let effects = sync_one(&state, before, LAST_SYNC + 180_000);
            let row = &effects.snapshot.prs[0];
            assert!(row.fix_requested, "{stale:?}");
            assert_eq!(row.agent_task, None, "{stale:?}");
            assert_eq!(row.turn, Some(Turn::Theirs), "{stale:?}");
            assert_eq!(effects.tray_count, Some(0), "{stale:?}");
        }
    }

    /// What a sync read when GitHub would not serve `failed`.
    fn without(prs: Vec<PullRequest>, failed: &[&str]) -> OpenPrs {
        OpenPrs {
            prs,
            failed_repos: failed.iter().map(|repo| repo.to_string()).collect(),
        }
    }

    fn numbers(snapshot: &Snapshot) -> Vec<(&str, u64)> {
        snapshot
            .prs
            .iter()
            .map(|pr| (pr.repo.as_str(), pr.number))
            .collect()
    }

    #[test]
    fn a_repo_that_failed_keeps_its_last_good_rows_and_their_unread_counts() {
        let state = state_with_one_unread();

        let effects = state.sync_succeeded(
            without(vec![pr("acme/gadgets", 1, &[])], &["acme/widgets"]),
            merged::CatchUp::default(),
            NOW_MS + 1,
        );

        let snapshot = &effects.snapshot;
        assert_eq!(
            numbers(snapshot),
            [
                ("acme/gadgets", 1),
                ("acme/widgets", 7),
                ("acme/widgets", 8)
            ]
        );
        assert_eq!(unread_counts(snapshot), [0, 1, 0]);
        assert_eq!(
            snapshot.sync_error.as_deref(),
            Some("Couldn't sync acme/widgets")
        );
        assert_eq!(snapshot.last_sync_at, Some(NOW_MS + 1));
        assert!(!snapshot.syncing);
    }

    #[test]
    fn several_repos_that_failed_are_counted_in_the_error() {
        let state = PrState::default();
        let effects = state.sync_succeeded(
            without(vec![], &["acme/widgets", "acme/gadgets"]),
            merged::CatchUp::default(),
            NOW_MS,
        );
        assert_eq!(
            effects.snapshot.sync_error.as_deref(),
            Some("Couldn't sync 2 repos")
        );
    }

    #[test]
    fn a_repo_that_failed_before_it_ever_synced_shows_no_rows() {
        let state = PrState::default();
        let effects = state.sync_succeeded(
            without(vec![pr("acme/gadgets", 1, &[])], &["acme/widgets"]),
            merged::CatchUp::default(),
            NOW_MS,
        );
        assert_eq!(numbers(&effects.snapshot), [("acme/gadgets", 1)]);
        assert!(effects.snapshot.has_synced);
    }

    #[test]
    fn a_sync_that_reads_every_repo_again_clears_the_error() {
        let state = state_with_one_unread();
        state.sync_succeeded(
            without(vec![], &["acme/widgets"]),
            merged::CatchUp::default(),
            NOW_MS + 1,
        );

        let effects = state.sync_succeeded(
            vec![pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            NOW_MS + 2,
        );

        assert_eq!(effects.snapshot.sync_error, None);
        assert_eq!(numbers(&effects.snapshot), [("acme/widgets", 8)]);
    }

    #[test]
    fn a_kept_row_keeps_its_turn_start_and_its_snooze_and_feeds_the_tray() {
        let state = PrState::default();
        let waiting = || {
            vec![
                yours(pr("acme/widgets", 7, &[])),
                yours(pr("acme/widgets", 8, &[])),
            ]
        };
        state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[]), pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            SYNC_1,
        );
        state.sync_succeeded(waiting(), merged::CatchUp::default(), SYNC_2);
        state.snooze("acme/widgets#8", None);

        let effects = state.sync_succeeded(
            without(vec![], &["acme/widgets"]),
            merged::CatchUp::default(),
            SYNC_3,
        );

        let since: Vec<Option<u64>> = effects
            .snapshot
            .prs
            .iter()
            .map(|pr| pr.turn_since)
            .collect();
        assert_eq!(since, [Some(SYNC_2), Some(SYNC_2)]);
        assert_eq!(effects.snapshot.snoozed, ["acme/widgets#8"]);
        assert_eq!(effects.tray_count, Some(1));
        assert_eq!(effects.save_turns, None);
        assert_eq!(effects.save_snoozes, None);
    }

    /// The catch-up is a separate read, so it can report the merge in a sync
    /// that could not read the repo's open PRs.
    #[test]
    fn a_kept_row_leaves_when_its_pr_merged_and_never_removes_the_merged_entry() {
        let state = PrState::default();
        state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[]), pr("acme/widgets", 8, &[])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        let merged_entry = merged::testing::entry("acme/widgets", 7, "2026-07-16T12:40:00Z");

        let merged_now = state.sync_succeeded(
            without(vec![], &["acme/widgets"]),
            merging(vec![merged_entry.clone()]),
            NOW_MS + 1,
        );
        assert_eq!(numbers(&merged_now.snapshot), [("acme/widgets", 8)]);
        assert_eq!(
            merged_now.snapshot.merged,
            std::slice::from_ref(&merged_entry)
        );

        let still_failing = state.sync_succeeded(
            without(vec![], &["acme/widgets"]),
            merged::CatchUp::default(),
            NOW_MS + 2,
        );
        assert_eq!(numbers(&still_failing.snapshot), [("acme/widgets", 8)]);
        assert_eq!(still_failing.snapshot.merged, [merged_entry]);
        assert_eq!(still_failing.save_merged, None);
    }

    /// The merged list can hold a PR whose row is still in the Snapshot: the
    /// app restarts onto a saved merged list while the repo keeps failing.
    #[test]
    fn a_kept_row_is_not_read_as_its_pr_having_reopened() {
        let state = PrState::default();
        state.sync_succeeded(
            vec![pr("acme/widgets", 7, &[])],
            merged::CatchUp::default(),
            NOW_MS,
        );
        let entry = merged::testing::entry("acme/widgets", 7, "2026-07-16T12:40:00Z");
        state.restore(
            HashMap::new(),
            vec![entry.clone()],
            None,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );

        let effects = state.sync_succeeded(
            without(vec![], &["acme/widgets"]),
            merged::CatchUp::default(),
            NOW_MS + 1,
        );

        assert_eq!(effects.snapshot.merged, [entry]);
        assert_eq!(effects.save_merged, None);
    }

    #[test]
    fn a_kept_row_handed_to_copilot_stays_handed_over_and_comes_back_as_it_was() {
        let state = fix_requested_state();

        let kept = state.sync_succeeded(
            without(vec![], &["acme/widgets"]),
            merged::CatchUp::default(),
            LAST_SYNC + 180_000,
        );
        assert!(is_fixing(&kept));
        assert_eq!(kept.snapshot.prs[0].turn, Some(Turn::Theirs));
        assert_eq!(kept.tray_count, Some(0));

        let expired = state.expire(ASKED_AT + HOUR_MS);
        assert!(!is_fixing(&expired));
        assert_eq!(expired.snapshot.prs[0].turn, Some(Turn::Yours));
        assert_eq!(expired.tray_count, Some(1));
    }
}
