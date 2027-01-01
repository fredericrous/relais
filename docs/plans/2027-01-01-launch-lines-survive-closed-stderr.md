---
status: done
branch: prog/fleet-orchestrator/lush-monk-launch-lines-before-a-claim-release-survive-a-cl
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/lush-monk-launch-lines-before-a-claim-release-survive-a-cl
plan-id: p-01MB75DFC458PZ0VZY56ZYDDNW
---
# Claim-holding commands survive a closed stderr

## Review panel

📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit.
👉 **Decide:** none — approve if converting whole command files is wanted.
**Changed by review:** `launches.rs` `exit_status` added; `relaunch` and ended-session `wait` tests added.
**Verdicts:** round 2: 3 approve, 1 approve-with-changes; 2 carried; words 485 → 548 (×1.13).

## Picture

```
launch (driver holds the claim)      claim / release / wait
  repository wait, clone   repos.rs        claim_cli.rs, take.rs
  host place               host_place.rs   session.rs
  load gate                capacity.rs     launches/wait.rs
        |                                        |
        v                                        v
  eprintln!  -> stderr closed: panic 101, claim stays held   (before)
  ctx::say   -> line dropped, usual exit code and claim      (after)
```

The picture shows the files whose lines can run while a claim is held, and
what a closed stderr does to each, before and after.

## Goal

With stderr closed, `greenlift programme launch`, `relaunch`, `claim`,
`release` and `wait` exit with the code they give with stderr open, and leave
the claim in the same state.

## What the trace found

Reachable while a claim is held:

- `repos.rs`: the waiting, cloning and failed-record notes, through
  `hold_repositories` in `launch.rs`, under the driver's claim.
- `host_place.rs`: the busy, settings, headroom, record and slot lines, under
  the driver's claim (`take_host_place`).
- `capacity.rs`: `read_load_gate`, called by `host_place::ask`.
- `claim_cli.rs` and `take.rs`: notes before and after `claim` writes the
  claim (a panic after the write leaves it held by a caller told it failed).
- `session.rs`: `release`'s lines.
- `launches/wait.rs`: `wait`'s warnings before it releases a leftover claim,
  and the lines around that release.
- `launches.rs`: `exit_status`'s waiting and no-exit-status lines, which
  `wait` runs before it releases the claim.
- `relaunch.rs` and `resolve_ticket_id` in `programme.rs`: on the same paths.

Not reachable while a claim is held:

- `disk_floor.rs`: `floor_or_default` already drops the error; its other three
  lines are in `tick`, which a pass runs before it claims. The open ticket
  bright-fiord owns them.
- `greenlift wait run` (`cli/wait.rs`): holds no programme claim.
- `main`'s error line already uses `ctx::say`.

## Non-goals

- No line's text or order changes.
- The programme crate (bright-fiord) and the drive and tick path (shy-walrus).

## Code review

- relais: backend, lang:rust, unix (tui left out: no output change)

## Behaviour

With stderr open, output is unchanged. With it closed, only the stderr lines
are lost.

## Phases

- [x] Phase 1: in `crates/greenlift/src/cli/programme/`, replace every
  `eprintln!` of `repos.rs`, `host_place.rs`, `capacity.rs`, `claim_cli.rs`,
  `take.rs`, `session.rs`, `launches.rs`, `launches/wait.rs`, `relaunch.rs` with `ctx::say`,
  and put `#[deny(clippy::print_stderr)]` on each of those `mod` declarations
  (in `crates/greenlift/src/cli/programme.rs`; the one on `mod launches`
  covers `launches/wait.rs`) and on
  `resolve_ticket_id`, converting its line. Add closed-stderr tests in
  `crates/greenlift/tests/programme_launch.rs` and a `changes/` fragment.

## Decision log

- 2027-01-01: whole files are converted and denied, not only the reachable
  lines, so a later line on these paths cannot bring the panic back.

## Verification

- Tests with stderr a pipe whose reader is gone, each failing with 101 on the
  old sources: a detached launch whose host-place step warns (exit 0, the new
  session holds the ticket); `claim` (exit 0, claim held); `release` by the
  holder (exit 0, claim gone) and by another session (its open-stderr code,
  claim kept); `wait` that skips a bad launch record and releases a leftover
  claim (claim released, open-stderr code); `wait` on an ended session with no
  exit status but a report, so `exit_status` warns (claim released,
  open-stderr code).
- A closed-stderr `relaunch` that reaches one of its stderr lines (its
  open-stderr code and claim state).
- `cargo clippy -p greenlift --all-targets -- -D warnings` passes, and fails
  with an `eprintln!` put back into `repos.rs`.

## Outcome

Observed on 2027-01-01:

- `cargo test -p greenlift --test programme_launch closed`, old sources of
  `crates/greenlift/src` with the new tests: 7 new tests failed, each with
  `left: Some(101)`, 9 passed.
- Same command, new sources: 16 passed.
- `cargo clippy -p greenlift --all-targets -- -D warnings`: passed. With an
  `eprintln!` put into `repos.rs`: exit 101, `use of eprintln!` at
  `repos.rs:478`.
- relais run `run-663f614de3d6d-1fc7`: accepted, its verification ran the
  repository's `cargo test` gate.

## Implementation review

- implementation-review: approve-with-changes; results recorded, Phase 1 ticked, waivers name the limit (123k, 75 s).
- backend, lang:rust: approve-with-changes, waiver comments fixed; unix: approve (281k, 305 s).
- Delta: implementation-review, backend and lang:rust approve; after the ticket closure, approve again (145k, 105 s).

## Full reviews (reference)

- backend: round 1 approve-with-changes (3, applied; 65k, 138 s); round 2 approve-with-changes (2 low, carried into implementation: add `launches.rs`, `relaunch.rs`, `programme.rs` to the Picture; the `relaunch` test is the holder's own launch with a refused host place, failing with 101 before; 34k, 35 s).
- lang:rust: round 1 approve-with-changes (2, applied; 65k, 145 s); round 2 approve (23k, 24 s).
- tui: round 1 approve-with-changes (3, applied; 59k, 71 s); round 2 approve (18k, 15 s).
- unix: round 1 approve-with-changes (1, applied; 71k, 74 s); round 2 approve (17k, 22 s).
- codex: ⚠ exit 1, usage limit until 2027-01-06; no review written, not relaunched.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=0cf059206f63 -->
