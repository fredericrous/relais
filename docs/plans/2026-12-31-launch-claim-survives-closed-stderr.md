---
status: done
branch: prog/fleet-orchestrator/cosmic-parlor-a-closed-stderr-cannot-panic-the-launch-s-claim
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/cosmic-parlor-a-closed-stderr-cannot-panic-the-launch-s-claim
plan-id: p-01MB60DZEPEWAYS3M44AY06V1A
---
# A launch's claim survives a closed stderr

## Review panel

📍 relais · 1 phase · 1 release · 623 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
👉 **Decide:** none — approve if a write that drops the error is enough on the hand-over and release paths.
**Changed by review:** bounced-ticket path added; detach test writes under the claim; `append_trip` left alone.
**Verdicts:** 2 approve, 2 approve-with-changes; 1 carried; words 510 → 623 (×1.22).

## Picture

```
greenlift programme launch 2>&1 | head      (the reader goes away)

  bounced ticket / paused map / unmet waits_on / no shared state
      stderr line --> eprintln!  : panic 101, claim stays held   (before)
      stderr line --> writeln!   : error dropped, claim released,
                                   the outcome's own exit code   (after)
```

The picture shows a reader that closes early: today the write panics before the release, after the change the line is lost and the claim is still given back.

## Goal

`greenlift programme launch` with a closed stderr never panics on a line it
writes while handing the ticket's claim over or releasing it: the claim is
released where it would be with stderr open, and the exit code is the same.

## What the trace found

Yes, it is reachable.

- `rearm::refuse_bounced` (`cli/programme/rearm.rs`) prints before `launch`
  releases the driver's claim on a bounced ticket.
- `refuse_paused` and `Waiting::refuse` (`cli/programme/launch.rs`) print
  before they release the driver's claim; `release_state`
  (`cli/programme/hold.rs`) prints its no-shared-state warning before the
  release. A closed stderr panics there and the claim stays held.
- `shared_state/switch.rs`: the three mirror warnings are reached through
  `stopped_refusal`, the second call of which runs under the driver's
  confirmed claim. `append_trip` is not on the launch path.
- `shared_state/node.rs`: its one `eprintln!` (`heal`) is only reached by a
  registry pointer promote or roll back. A launch never calls it. No change.
- Other lines under or after the claim: the rest of `launch.rs`,
  `launch/transcript.rs` (the end report after the leftover release),
  `refuse_tick_driven` and `held_in_store` (`cli/programme/claim_cli.rs`),
  and `Footprints::read` (programme crate, between the confirmed claim and
  the hand-over).

## Non-goals

- Lines a launch writes while its claim is only the driver's and no release
  follows (repository waits and clones, host place, load gate, disk floor):
  a panic there changes the exit code, not who holds the ticket.
- The `claim`, `release` and `wait` commands' own lines.
- No line's text changes, and `node.rs` is unchanged.

## Code review

- relais: backend, lang:rust, unix

## Behaviour

With stderr open, every line is unchanged. With it closed, the
hand-over and release paths lose only their stderr lines: stdout, exit code
and claim state are the same. The lines named in Non-goals are not covered.

## Phases

- [x] Phase 1: failing tests in `crates/greenlift/tests/programme_launch.rs`,
  then route the writes: `ctx::say` in the CLI files (`crates/greenlift/src/cli/programme/`:
  `launch.rs`, `launch/transcript.rs`, `hold.rs` `release_state`, `claim_cli.rs`
  `refuse_tick_driven` and `held_in_store`, `rearm.rs` `refuse_bounced`), `let _ = writeln!(std::io::stderr(), …)`
  in the library (`crates/greenlift/src/shared_state/switch.rs`, the three mirror warnings) and the programme
  crate (`crates/greenlift-programme/src/programme/worktree_budget.rs` `Footprints::read`). Add
  `#[deny(clippy::print_stderr)]` on `mod launch;`, `release_state`,
  `refuse_tick_driven`, `held_in_store`, `refuse_bounced`, `Footprints::read`, and on the
  functions of `switch.rs` that hold those three calls. Add a `changes/`
  fragment.

## Decision log

- 2026-12-31: the deny on `mod launch;` converts every line of `launch.rs`,
  the Non-goals ones included; those get no test.
- 2026-12-31: `programme_argument` in `rearm.rs` prints under the claim too, so
  it is converted and denied.
- 2026-12-31: two size waivers, both until 2027-03-01: `launch.rs` is over the
  200-line 30-day growth limit, and `release_command` in `rearm.rs` over the
  100-line function limit. `greengate-size` refused the commit without them;
  splitting either is outside this ticket.

## Verification

- Phase 1, closed stderr (read end dropped before the spawn), each exiting
  101 with the claim still held before the change: a paused map with the
  driver's claim, and a ticket with an unmet `waits_on`, exit with the code
  they give with stderr open and leave the ticket unclaimed.
- Phase 1, closed stderr, a successful `--detach` launch of a ticket with
  `repos:` and a corrupt worktree-budget store (so a warning is written under
  the confirmed claim): exit 101 before the change; after it, exit 0 and the
  claim held by the new session.
- Phase 1, closed stderr, an automatic launch of a bounced ticket: exit 8,
  the JSON line on stdout, ticket unclaimed (before: 101, claim held).
- Phase 1, closed stderr, a paused map with no usable shared state (so
  `release_state` warns): same exit code as with stderr open, ticket
  unclaimed (before: 101, claim held).
- Phase 1: `cargo clippy` passes with the denies and fails when an
  `eprintln!` is put back into `release_state`.

## Outcome

Observed on 2026-12-31:

- Sources of the plan commit with the new tests, `cargo test -p greenlift
  --test programme_launch closed`: the six new tests failed, each with
  `left: Some(101)` against 8, 8, 8, 8 (paused, wait, bounced, no shared
  state), 0 (detached) and 4 (no report).
- New sources, same command: passed. They assert the claim state: the driver's
  claim released, and the new session holding the ticket after `--detach`.
- `cargo clippy -p greenlift -p greenlift-programme --all-targets -- -D
  warnings`: exit 0. With `eprintln!` put back into `release_state`: exit 101,
  `use of eprintln!`.
- The whole `cargo test` gate passed in relais run `run-663ee28382d9e-71cd`.
  An earlier run failed on `ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused`,
  which this diff does not touch.

## Implementation review

- implementation-review: approve-with-changes, four passes; reasons on the dropped writes added, no-shared-state test proves its warning, plan closed here (283k, 270 s).
- backend: approve-with-changes, then approve twice; unix: approve, then approve (210k, 160 s).
- lang:rust: approve-with-changes, then approve; deliberate: the two size waivers stay, recorded in the Decision log (137k, 145 s).

## Full reviews (reference)

- backend: round 1 approve-with-changes (4 findings, applied; 73k, 135 s); round 2 approve-with-changes (1 low, carried: the deny on `mod launch;` also converts the Non-goal lines in `launch.rs`, with no test; 33k, 37 s).
- lang:rust: round 1 approve-with-changes (3, applied; 58k, 90 s); round 2 approve (31k, 35 s).
- tui: round 1 approve-with-changes (2, applied; 39k, 46 s); round 2 approve (23k, 24 s).
- unix: round 1 approve-with-changes (1, applied; 60k, 66 s); round 2 approve-with-changes (1 medium, carried: `programme_argument` in `rearm.rs` also prints under the claim, convert and deny it; 47k, 33 s).
- codex: approve-with-changes (1 medium, carried: test a non-detached launch with no report and closed stderr, exit 4, no claim left).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=a5db600c2c6c -->
