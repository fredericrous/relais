+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A handoff takeover checks the holder is alive

## Question

Filed from the relais inbox (2026-11-24, session a8957506; greenbelay t02). Before it takes a handoff claim over, relais should check the holder's liveness (`greenbelay owner show --ticket … --json` state): a cleared holder is not the session that did the work.

## Look at

- relais claim takeover of a `handoff` claim.
- `greenbelay owner show --json`.

## Answer looks like

A takeover reads the holder's state and acts on a cleared or live holder as decided, with a test, and keeps today's rule without greenbelay.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f43-takeover-checks-liveness.md

gist: no change. Nothing has written a `handoff` claim since drive-only t14 (2026-12-04), so no takeover of a live handoff can happen and a liveness check has nothing to guard. The takeover arm is removed together with the kind.

**Evidence (2026-12-10):**

- Drive-only t14, "Remove what only single-ticket mode used" (merged 2026-12-04), removed every writer of the kind: `relais programme adopt`, `SharedState::reserve_handoff` and the plugin's adoption after `/clear`. `SlugLock::reserve_handoff` (`crates/relais/src/programme/claim/store.rs`) remains only as the test-fixture writer, and its doc comment says so.
- `relais programme launch` passes the driver's claim on through `hand_over` (`crates/relais/src/cli/programme/launch.rs`). It calls `claim_work`, which writes a `work` claim and never a `handoff`. The `Kind::Handoff` matches in `cli/programme.rs` only build display text (the `kind` view and the `release` message).
- `~/.local/state/relais/claims/log.jsonl` has its last `handoff` `create` on 2026-12-01 at 19:23 (blue-factory t41) and its last `takeover` 32 s later. Neither event appears after that.
- The only two `handoff` files on disk (follow-ups f05 and f06 of other repositories) were made 15 and 18 days ago. That is far past the 2 h hold (`HANDOFF_HOLD_SECS`). `held()` is false for both, so `claim_work` logs them `expire` and writes a fresh `create`, never a `takeover`.

**The concern behind the ticket** is that a cleared or dead holder is not the session that did the work. That now applies to `work` claims, and those claims already have a path. `relais programme watch --end-dead` frees a claim whose session is dead, and the driver relaunches the ticket only on a `freed` line. "One session-liveness probe for relais and greenbelay" (`f65-one-session-liveness-probe.md`) is the open ticket (due 2026-12-16) for the shared probe of relais and greenbelay. A greenbelay `owner show` read in the takeover arm would add a second, divergent liveness source to dead code.

**Follow-up (not filed here):** retire `claim::Kind::Handoff`, its readers, `SlugLock::reserve_handoff` and the hidden `next --claim` together. That removes this takeover arm. Until the driver files the relais inbox line of 2026-12-04 (session 28ab6c67), it is tracked as the Follow-ups line of drive-only t14's Resolution.
