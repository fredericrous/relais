---
status: active
branch: prog/fleet-orchestrator/urban-hound-the-origin-read-wall-is-per-process-so-claim-and
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/urban-hound-the-origin-read-wall-is-per-process-so-claim-and
plan-id: p-01MB1XV2BB9W7Y756S80BJCQDG
---
# A pass's children skip the checkouts it could not read

## Review panel
📍 relais · 3 phases · 1 release · 2 merge candidates · 779 words · next: Phase 1. Panel: backend (sonnet-5-6).
**Verdicts:** 1 approve-with-changes; 3 carried; words 580 → 779 (×1.34).
👉 **Decide:** none: a programme ticket, landing on the map's approval.
**Changed by review:** `share_origins` in `drive_under`; shared-identity read guarded; a test that the children ran.

## Picture

```
drive pass            origin reads: h1 h2 h3 hang, 30 s wall
  | env: ORIGIN_TIMED_OUT, ORIGIN_NOT_READ
  +--> claim     h1..h3 not asked: fails the name at once
  +--> launch    h1..h3 not asked
  +--> capacity  h1..h3 not asked
```

The pass pays the wall once and names the unread checkouts to each child, which never asks them.

## Goal
The 30 s wall on `git remote get-url origin` reads is per process, so each
`claim` and `launch` child of a drive pass waits out its own 30 s on the same
hung checkouts. After this change the hung checkouts cost the pass one wall,
in the pass and its children together.

## Non-goals
- No shared file and no deadline passed down: a child gets the pass's result,
  not its clock.
- The detached `stranded` pass, event runs, cluster actors and ticket sessions
  keep their own wall.
- No change to the wall's value, the printed line or the fail-closed rule.

## Code review
- relais: backend, lang:rust, unix (tui left out: only one error line changes)

## Behaviour
- A pass that could not read a checkout's origin (timed out, or left unread by
  the wall) names it to each `claim`, `launch` and `capacity` child in
  `GREENLIFT_ORIGIN_TIMED_OUT` and `GREENLIFT_ORIGIN_NOT_READ` (path lists).
- Such a child never starts a checkout-name or shared-identity origin read
  there. Other git operations retain their existing behavior. A name that needs the origin reads
  fails closed at once with its own error, not the spent-wall one: `not read:
  the drive pass could not read this origin; to see why, run: git
  --git-dir=<path>/.git remote get-url origin` (path shell-quoted).
  Names found on disk resolve as before; an origin match fails while any
  checkout is unread, as it does in the pass.
- The child honours the variables only inside a pass (`GREENLIFT_DRIVE_PASS`),
  which session launches already strip. The pass sets or removes each variable
  on its own, so a stale value never reaches a child.
- A path holding the list separator is left out, so that child asks it again.
- A checkout that starts hanging after the pass read it still costs a child up
  to its own wall.

## Phases
- [x] Phase 1 — the gate takes inherited unread checkouts and `read_origins`
  stops at the first of them; shared-identity reads also reject inherited
  unread checkouts: `crates/greenlift-programme/src/programme/gitgate.rs`,
  `crates/greenlift-programme/src/programme/load/origins.rs`,
  `crates/greenlift-programme/src/programme/load.rs`
- [x] Phase 2 — the pass exports them and `claim`, `launch`, `capacity` take
  them: `crates/greenlift/src/cli/programme/drive.rs`,
  `crates/greenlift/src/cli/programme/drive/tick.rs`,
  `crates/greenlift/src/cli/programme/take.rs`,
  `crates/greenlift/src/cli/programme/launch.rs`,
  `crates/greenlift/src/cli/programme/capacity.rs`
- [x] Phase 3 — test, feature rule and release note:
  `crates/greenlift/tests/programme_drive.rs`,
  `features/work-programme-tickets.md`, `changes/origin-wall-reaches-children.md`

Phase 1 detail: `Gate::inherit_unread(OriginsUnread)` seeds the gate's read
state; `origin_read` answers `None` for a seeded checkout. `read_origins` sets
its first-failed index to the first seeded checkout before the parallel reads,
matched by canonical path (the gate's key, not `root.join`), so checkouts
after it are not started. `shared_repo_key_at` checks the canonical checkout
against inherited unread paths before spawning git and returns the inherited
read error instead of an absent identity; an external primary must remain
fail-closed. Add coverage through both claim and launch with an external
primary and an inherited-unread map checkout, asserting that no identity
origin read starts and neither command proceeds with an unknown identity.

Phase 2 detail: the `Greenlift` trait gets a `share_origins(&Gate)` default
no-op; `drive_under` (where the pass gate is made) calls it, and `SelfExec`,
no longer a unit struct, keeps in a `OnceLock` a `Gate` sharing that gate's
read state, read when each child command is built.

## Decision log
- 2026-12-29 — Extend the wall to the children by passing the unread
  checkouts, not a remaining-time deadline: a deadline of zero would also stop
  a child reading healthy checkouts the pass had read, so it could not resolve
  a name the pass resolved. decided-by: agent (ADR-0080).

- 2026-12-30 — The vendored decision pack was refreshed on this branch, as
  worktree start requires (`.adr/packs`, `HEADS.md`).
- 2026-12-30 — The identity guard refuses only checkouts the pass timed out
  on, not every inherited one (changes Behaviour and Phase 1): that read draws
  nothing from the shared wall, so refusing a healthy not-read map checkout
  failed claim and launch for nothing. Cost: a not-read checkout that does hang
  (a timeout the shared wall cut short) can cost a child its own git timeout.
- 2026-12-30 — No claim/launch test with an external primary: no test here runs
  one without Postgres, and both reach the one guarded function and propagate
  its error.
- 2026-12-30 — Held before the PR: relais run run-663cd3bbef83f-d249 ended
  `interrupted` (`mod_gone`) after its worker wrote the change.

## Handoff
2026-12-30, held. Pushed and reviewed; no PR. Left, in order:
1. `crates/greenlift-programme/src/programme/drive.rs`, `is_pass`: rename the
   parameter and closure `value` (names.reveal-intent).
2. `features/work-programme-tickets.md`: say the commands start no origin read
   there *to resolve a name*, and that the identity of a checkout only left
   unread is still read.
3. Those two change the tree, so they need a new implementation review and the
   three profiles.
4. Ticket Resolution with `status = "closed"` and a `gist:` line, the plan's
   `status: done`, PR, `merge-when-green`.

## Verification
- Phase 1: unit test, a gate seeded with a checkout under a symlinked root →
  an origin-only name errs naming the drive pass, and no origin read starts
  there.
- Phase 2: unit tests on the child command (one list empty → that variable
  removed; a separator path left out) and: variables set without
  `GREENLIFT_DRIVE_PASS` → the checkout is read.
- Phase 3: a real (not dry-run) `drive --all` over three hung checkouts, the
  claimed ticket's repo on disk and another name needing origins → `capacity`,
  `claim` and `launch` each ran (the fake launcher was called), and each hung
  checkout appears once in the fake git's log across pass and children. No
  time bound: the count is the check. Before the change the same test shows
  more than one entry.

Observed, 2026-12-30:
- Phase 1: `cargo test -p greenlift-programme origin` → 27 passed, the
  symlinked-root case among them; `shared_key` → 1 passed.
- Phase 2: `cargo test -p greenlift --bin greenlift -- child_is_told
  outside_a_pass pass_command` → 3 passed. These check what `unread_env` and
  `handed_down` return.
- Phase 3: `cargo test -p greenlift --test programme_drive origin` → 2 passed.
  With `share_origins` disabled the children test failed: 3 asks of a hung
  checkout instead of 1.
- Probe with plain directories instead of symlinks: each hung checkout was
  asked twice, both times by `programme drive` and never by a child. The second
  read is the drive's own list of repositories, outside the shared wall.
- Clippy on both crates, `-D warnings` → clean.

## Implementation review
approve-with-changes: round 1 and two Deltas; flag, out-parameter, tests, Windows case fixed; open items in Handoff.
backend, lang:rust: approve-with-changes, then Delta approve-with-changes; deliberate: no external-primary test, lists cloned, no Refusal enum.
unix: approve-with-changes, then Delta approve, later approve-with-changes on wording (Handoff 2).

## Full reviews (reference)

Round 1: backend, lang:rust, tui, unix all approve-with-changes (owner of the
share call, canonical paths, vacuous test, own error message, stale variables).
Round 2: unix approve; backend, lang:rust, tui approve-with-changes. Carried:
keep the seeded set apart from own timeouts (lang:rust); tui left-out wording;
for a not-read checkout the error names the first timed-out one (tui).
Codex: approve-with-changes; shared-identity reads guarded (applied); carried:
use a `held_on` cause in the fixture and attribute git calls per process.
Backend on the final body: approve-with-changes; carried: test the identity
guard through claim and launch in Phase 3, and keep a separate inherited set.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=fc3254012db4 -->
