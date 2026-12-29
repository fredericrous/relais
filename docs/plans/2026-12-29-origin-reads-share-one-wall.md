---
status: done
branch: prog/fleet-orchestrator/fresh-apple-the-git-remote-get-url-reads-resolving-checkout
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/fresh-apple-the-git-remote-get-url-reads-resolving-checkout
plan-id: p-01MB0T4BK4SMAHAFG90N40SP48
---
# Origin reads share one wall

## Review panel

👉 **Decide:** none — approve if one 30 s wall per process is enough for healthy origin reads (decided-by: agent (ADR-0080)).
📍 relais · 1 phase · 963 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** single-flight per checkout; the unread list defined; the line split, quoted and printed on every path.
**Verdicts:** round 1 and 2: 4 approve-with-changes; codex approve-with-changes; 7 carried (5 panel, 2 codex); words 671 → 963 (×1.44, corrections of wrong statements).
📄 Full reviews: [reviews](2026-12-29-origin-reads-share-one-wall.reviews.md)

## Picture

```
 one command (a drive round, show, check, ...)
   Gate::for_open_files --> budgeted gates (round shares, passes)
        |                         |
        +----- share one ---------+
        v
   origin reads: answers by checkout, busy time, the 30 s wall
     checkout_named / ticket_closed / repos_of ... -> read_origins(root)
       h1: asked once -> hung -> timed out   (remembered: not asked again)
       a : asked once -> origin "x"          (remembered)
       h2: wall spent -> not started         (named)
   end of the round: one stderr line naming h1, h2
```

Every resolution in one command reads each checkout's origin once, and all those reads together stop at one 30 s wall.

## Goal

Every name that resolves by origin (`checkout_named`, `ticket_closed`,
`Programme::repos_of`, a pause's ticket, each `held_on` cause) runs
`git remote get-url origin` in every main checkout under the root again, each
read with its own 30 s wall and none on their sum. A few hung checkouts then cost
30 s per resolution, and a round makes many, so they eat each repository's
ordering share and each pass's wall. The reads get one wall in sum per command,
and past it the round names what it left unread on stderr.

## Non-goals

- `GIT_TIMEOUT`, the round's ordering wall, a pass's wall and the gate's permits
  are unchanged.
- The drive's line names at most 3 checkouts per group, then `and N more`; an empty group is left out; the command targets a timed-out checkout and quotes its path with `shell_quote`.
- A hung read still fails the resolution closed, as today (`read_origin` turns a
  read that ran into a wall into an error); only its cost changes.
- No new environment variable: the wall is fixed (decided-by: agent (ADR-0080)).
- The wall is per process: the `claim` and `launch` children of a drive each
  have their own, so a round with hung checkouts can cost 30 s × (1 + the
  children that resolve by origin).

## Behaviour

- The `Gate` gains the origin reads of the command, shared like its memo with
  every gate `budgeted` makes from it: each checkout's answer (an exit or a
  timeout), and the busy time of those reads (time during which at least one
  runs, counted under the git permit, not while waiting for one).
- Their wall in sum is 30 s, one read's own wall, so N hung checkouts cost what
  one did (decided-by: agent (ADR-0080)). A read gets the smaller of the gate's
  allowance and what is left of that wall. A timeout at a limit set by the origin
  wall is a remembered timeout and does not mark the gate cut; only a limit set
  by the gate's budget does (`gate.cut()`, `OutOfTime`).
- A checkout is asked once per command: a later resolution reads its answer from
  memory, so a hung checkout times out once, not per name. A resolution that
  finds a checkout's read in flight waits for its answer, holding no git permit,
  and does not spawn a second one. A spawn failure or a gate-budget cut is not
  remembered, since no answer came.
- Once the wall is spent, no further read starts: that checkout's read fails as
  `not read: the 30 s the origin reads of one command share were used up; <path> timed out; to see why (Ctrl-C if it hangs), run: git --git-dir=<quoted checkout>/.git remote get-url origin`, or, when nothing timed out,
  `not read: slow origin reads used up the 30 s they share in one command; to see why (Ctrl-C if it hangs), run: git --git-dir=<quoted checkout>/.git remote get-url origin`, which
  fails the resolution closed like a timeout does.
- The checkouts whose read timed out or was refused by the spent wall are kept
  (not those skipped because an earlier checkout had already failed the
  resolution, so the list may not hold every hung checkout), and the drive
  (one map or `--all`) prints once, on every return path (also when `targets` fails or the drive is interrupted) and before its stdout write, one line on stderr, exit code
  unchanged:

  The command is built with `shell_quote` and names a checkout that timed out, not one that never started.

  ```
  greenlift: origin reads stopped at their 30 s wall in sum; timed out: /r/h1; not read: /r/h2; others may be unread too, and renamed checkouts there are not matched. To see why (Ctrl-C if it hangs), run: git --git-dir=/r/h1/.git remote get-url origin
  ```

## Phases

- [x] Phase 1 — the shared origin reads in `crates/greenlift-programme/src/programme/gitgate.rs`, their use in `crates/greenlift-programme/src/programme/load/origins.rs`, a typed "wall spent" refusal carried out of `run_git_ended` in `crates/greenlift-programme/src/programme/load/git.rs`, unit tests in `crates/greenlift-programme/src/programme/load.rs`; the round's line in `crates/greenlift/src/cli/programme/drive/tick.rs`; an integration test in `crates/greenlift/tests/programme_drive.rs`; the fragment `changes/origin-reads-one-wall.md`.

## Verification

- Unit: checkouts whose `.git/config` is a FIFO (a real git that hangs), a gate
  of one permit and a 2 s wall, three resolutions by origin: all of them end
  within the wall plus slack (unbounded, they would take minutes), each hung
  checkout is spawned at most once, and the unread checkouts are named.
- Unit: a healthy checkout is asked once across two resolutions, and a hung one
  is spawned once across two concurrent resolutions.
- Unit: a gate-budget cut and a spawn failure are asked again by the next
  resolution; two `budgeted` gates of one gate share the answers. The unit tests
  set the 2 s wall through a `#[cfg(test)]` setter.
- Integration: a fake `git` on `PATH` that logs its calls (each hung checkout
  asked exactly once) and hangs `remote get-url` in three
  checkouts, two `held_on` causes in repositories known only by their origin, a
  `drive --dry-run` round (check that it starts no child that resolves by
  origin): it ends in under 55 s (two unbounded resolutions take at least 60 s),
  prints the one `origin reads stopped` line naming the three hung checkouts, and
  says it would launch the healthy ticket.
- `cargo test -p greenlift-programme --lib`, `cargo test -p greenlift --test programme_drive`, `cargo clippy --all-targets`; the push gates.

## Code review

- relais: backend, lang:rust, unix, tui

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=b690c2c0d062 -->

## Verification results

- Unit, FIFO-config checkouts, one permit, 2 s wall, three resolutions: bounded, each checkout asked at most once, the unread ones named. Passed.
- Unit: an unseen checkout once the wall is spent is not started and names the spent wall, through a budgeted gate; concurrent resolutions on two budgeted gates ask once; a spawn failure and a gate-budget cut are asked again. Passed.
- Integration `hung_checkouts_cost_one_origin_wall_in_a_round_and_are_named`: `drive --all --dry-run`, two causes by origin, three hung checkouts: 33 s, one line on stderr, none on stdout, exit 0, t3 would launch, each hung checkout asked once. Passed.
- On the final tree: `cargo test -p greenlift-programme --lib` (921 passed, with the tighter-limit, one-permit and cut-short tests), `cargo test -p greenlift --bin greenlift` (678 passed), `cargo test -p greenlift --test programme_drive` (96 passed), `cargo clippy --workspace --all-targets` clean.

## Implementation notes

- The integration test first showed Codex's finding 1 for real: a root spelled `/tmp` and `/private/tmp` missed the memory, and healthy checkouts were refused once the wall was spent. Checkouts are now keyed by canonical path.
- Carried: Codex finding 2 (unit tests of the busy-time accounting itself, with controlled instants) is not done; the accounting reuses the gate's `Busy`.
- Implementation review, round 1 (implementation-review, backend, lang:rust, unix, tui): all approve-with-changes. Fixed: a timeout the origin wall set is no gate cut (`Started::RanTighter`, a test with a 5 s gate budget and a 1 s origin wall); only an exit or a timeout is remembered; `OriginsUnread` is a struct; the wall constant is private; the FIFO tests are `cfg(unix)`; a hung checkout is asked once by two resolutions on one permit (the waiter holds no permit).
- The line departs from the Behaviour sketch, per the panel's round 2 and the code review: it adds `others may be unread too`; its command falls back to the first checkout not read when none timed out; the second group reads `not read` (never started, or started with under half the shared wall left, so a timeout there says little about the checkout); and it ends with the bare command, so a copy takes no `)`. The refused read says one of the two texts of the Behaviour section; control characters in a path are escaped, and a path holding one, or not UTF-8, gets no command.
- Implementation review delta: lang:rust and unix approve; implementation-review, backend and tui approve-with-changes with no blocker. Fixed after it: the refused read names the checkout that used up the wall and its command; a test of the under-half-wall rule; `canonical` is `cfg(unix)`.
- Not done (low): escaping control characters in the listed paths; a test that the line prints when `targets` fails (the `Drop` path); the `origin reads stopped` wording kept as reviewed.
