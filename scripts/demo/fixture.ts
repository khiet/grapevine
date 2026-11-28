import type { Deploy, MergedPr, PullRequest, Snapshot } from "../../src/backend";

// Every PR here is fictional; the people, the bot and the repo owners are real
// GitHub accounts. The capture clock in demo.mjs is set just after the newest
// timestamp below.
const ME = "khiet";
const at = (time: string) => `2026-09-${time}+01:00`;

/** The Snapshot the demo popover renders. `avatars` maps each author and repo
 * owner login to an image URL. */
export function demoSnapshot(avatars: Record<string, string>): Snapshot {
  const pr = (
    repo: string,
    number: number,
    title: string,
    author: string,
    updated: string,
    extra: Partial<PullRequest> = {},
  ): PullRequest => ({
    number,
    title,
    url: `https://github.com/${repo}/pull/${number}`,
    repo,
    author,
    author_is_bot: false,
    avatar_url: avatars[author],
    owner_avatar_url: avatars[repo.split("/")[0]],
    created_at: at("20T09:00:00"),
    updated_at: at(updated),
    section: "participated",
    blocked_reasons: [],
    is_draft: false,
    review_requested: false,
    team_review_requested: false,
    awaiting_review: false,
    approved: false,
    merge_queue_position: null,
    merge_queue_eta: null,
    failing_checks: [],
    failing_checks_truncated: false,
    checks_running: false,
    auto_merge: false,
    threads_open: false,
    ready_to_merge: false,
    turn: null,
    turn_since: null,
    can_fix_conflict: false,
    fix_requested: false,
    agent_task: null,
    actions: [],
    acted: null,
    merge_method: "merge",
    base_branch: "main",
    head_oid: "abc123",
    unread_count: 0,
    bot_unread_count: 0,
    ...extra,
  });
  const merged = (
    repo: string,
    number: number,
    title: string,
    author: string,
    mergedAt: string,
    deploy: Deploy | null = null,
  ): MergedPr => ({
    number,
    title,
    url: `https://github.com/${repo}/pull/${number}`,
    repo,
    author,
    avatar_url: avatars[author],
    owner_avatar_url: avatars[repo.split("/")[0]],
    merged_at: at(mergedAt),
    deploy,
  });
  const run = (repo: string, id: number) =>
    `https://github.com/${repo}/actions/runs/${id}`;
  const since = (time: string) => Date.parse(at(time));
  const mine = { section: "mine" } as const;
  const all = { section: "all" } as const;
  return {
    has_synced: true,
    last_sync_at: Date.parse(at("30T15:41:00")),
    sync_error: null,
    syncing: false,
    snoozed: [],
    prs: [
      pr("teampave/checkout-api", 1284, "Retry failed webhook deliveries", "doutatsu", "30T15:31:00", { unread_count: 3, review_requested: true, turn: "yours", turn_since: since("30T12:31:00") }),
      pr("teampave/web-app", 2317, "Add saved payment methods to checkout", "maxliddiard", "30T14:58:00", { unread_count: 1, team_review_requested: true }),
      pr("teampave/web-app", 2320, "Upgrade to React 19 and drop legacy context", ME, "30T11:40:00", { ...mine, approved: true, merge_queue_position: 2, merge_queue_eta: Date.parse(at("30T16:03:00")), turn: "theirs" }),
      pr("fuseinsight/ingest", 415, "Parse chapter markers from ID3 tags", ME, "29T16:05:00", { ...mine, blocked_reasons: ["ci"], failing_checks: ["unit"], turn: "yours", turn_since: since("29T14:00:00") }),
      pr("teampave/checkout-api", 1295, "Cache exchange rates for an hour", ME, "30T13:40:00", { ...mine, approved: true, ready_to_merge: true, actions: ["merge"], merge_method: "rebase", turn: "yours", turn_since: since("30T13:40:00") }),
      pr("teampave/checkout-api", 1301, "Add a refunds endpoint", ME, "30T15:12:00", { ...mine, agent_task: "needs_you", turn: "yours", turn_since: since("30T15:12:00") }),
      pr("teampave/web-app", 2322, "Spike: dark mode for receipts", ME, "30T09:30:00", { ...mine, blocked_reasons: ["conflict"], can_fix_conflict: true, turn: "yours", turn_since: since("30T09:30:00") }),
      pr("teampave/web-app", 2315, "Lazy-load the order history table", "maxliddiard", "30T10:20:00", all),
      pr("teampave/checkout-api", 1270, "Bump stripe-node to 17.4", "dependabot", "29T08:00:00", { ...all, author_is_bot: true }),
      pr("fuseinsight/ingest", 409, "Move transcoding jobs to the shared queue", "maxliddiard", "27T13:15:00", all),
    ],
    merged: [
      merged("teampave/web-app", 2309, "Show delivery ETA on the order confirmation", ME, "30T15:36:00", { state: "deployed", completed_at: at("30T15:40:00"), url: run("teampave/web-app", 11873) }),
    ],
  };
}
