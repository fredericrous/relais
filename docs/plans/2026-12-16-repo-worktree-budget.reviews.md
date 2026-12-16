# Full reviews: A repository's ticket worktrees stay under a disk budget

All seats ran on sonnet, and Codex ran on its default model at high effort.
Round 1 reviewed body ac8262396738 (1102 words), round 2 reviewed
bc67e89c3fa8, and the delta after Codex reviewed 772af548e28a (1669 words).

## Round 1

- **architect**, approve-with-changes (23k tokens, 25 s):
  - high: clamp versus ADR-0105;
  - medium: cold start;
  - medium: in-flight over-count;
  - medium: floor units;
  - low: which `tree_bytes`;
  - low: dependency list;
  - low: the "other" kind.

  All were accepted.
- **backend**, approve-with-changes (21k tokens, 27 s):
  - blocking: `adds=contract`;
  - high: the 45 GB test;
  - high: a footprint polluted by give-back;
  - medium: concurrent writers;
  - medium: files named;
  - low: digest.

  All were accepted.
- **rust**, approve-with-changes (18k tokens, 23 s):
  - high: cold start;
  - high: lock and race;
  - medium: symlinks and hardlinks;
  - medium: tests;
  - medium: "other";
  - low: over-count.

  All were accepted.
- **po**, rework (18k tokens, 23 s):
  - blocking: cold start;
  - high: pushed observed;
  - medium: 24 h boundary test;
  - medium: after release;
  - low: "other".

  All were accepted.
- **tui**, approve-with-changes (15k tokens, 15 s):
  - high: the budget line text;
  - medium: budget off;
  - medium: kept lines;
  - medium: event fields;
  - low: plain text.

  Low was rejected, because every line is plain already. The rest were
  accepted.
- **unix**, approve-with-changes (16k tokens, 20 s):
  - high: a footprint of 0;
  - medium: interrupt-safe removal;
  - medium: odd paths;
  - medium: dry run;
  - medium: streams and exit;
  - low: store lock.

  All were accepted.

## Round 2: carried into implementation

- **architect**, approve-with-changes:
  - clear the give-back marker when a worktree is reinstalled;
  - dedupe the session-end measure by launch id;
  - `pushed` is a lower bound on a stale ref.
- **rust**, approve-with-changes:
  - rename the dependency directories into the private git dir, not beside
    them;
  - the small size of a crashed session;
  - test the per-session dedupe.
- **tui**, approve-with-changes:
  - the budget line goes on stdout as a report line and in `pass.log`;
  - `held, unpushed` names the push command;
  - `would give back` carries its size.
- **po**, approve-with-changes:
  - the rollback trigger applies only with no session in flight;
  - the weekly check is named;
  - note the small early footprints.
- **backend**, approve-with-changes:
  - the Picture's stream and labels;
  - a test that `measure` skips a marked worktree;
  - the walk time in the pilot.
- **unix**, approve-with-changes:
  - the leftover rename must not fail the clean gate;
  - `check-ignore` allows removal on exit 0 only;
  - the walk time.

## Codex: approve-with-changes

- high: an event relaunch bypasses the clamp. This became a non-goal and a
  follow-up.
- high: a disk-blocked map publishes demand to capacity. Accepted:
  `--ready min(ready, allowed)`.
- medium: the standalone `reap` does not give back. Carried.

## Delta after Codex

- **architect**, approve-with-changes: when the budget is off, the full
  `ready` must be sent.
- **backend**, approve-with-changes: the post-launch demand write must be
  clamped too. Carried.
- **rust**, approve-with-changes: test `None` versus `Some(0)`.
- **po**, approve-with-changes.
- **tui**, approve-with-changes: keep `ready=` as the true count.
- **unix**, approve.
