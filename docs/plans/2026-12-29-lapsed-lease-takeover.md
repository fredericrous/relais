---
status: done
branch: prog/fleet-orchestrator/jade-grouse-a-lapsed-lease-is-taken-over-and-the-old-session
repos: [relais]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/jade-grouse-a-lapsed-lease-is-taken-over-and-the-old-session
plan-id: p-01MB13AF4KAB8ZQM0D5YC4FEEE
---
# Lapsed lease takeover

## Review panel

📍 relais · 5 phases · next: Phase 1: the takeover rule and fleet_takeover. Panel: backend, lang:rust, lang:typescript, tui, unix.
none — approve if a peer redoing a lapsed ticket's unpushed work beats waiting for a closed laptop.
**Changed by review:** openness is judged before the claim; the taker clears the old session; exits 26, 27 and 28.
**Verdicts:** 4 approve-with-changes, 1 approve; rust rework in r1 fixed; 11 carried; words ×1.43, past ×1.25 for high findings, kept (decided-by: agent).
📄 Full reviews: [reviews](2026-12-29-lapsed-lease-takeover.reviews.md)

## Picture

```
 Mac (lid closed)          primary              homelab tick
 ----------------          -------              ------------
 S1 holds lease        ->  row: mac, S1,
 (epoch 4), no renewal     expires at T
                           ... T passes ...
                                                reads row: tick launch,
                                                lapsed -> not barred
                           epoch 5, S2      <-  claim, hand over, S2
 lid opens:                                     from origin/prog/...
 pass: renew S1 ------------> lease_lost
       SIGTERM S1 (no tty), mark it fenced
 S1's next tool call: hook -> resume -> lease_lost -> deny
 S1 ends: its report refused, its branch not pushed
 no taker: resume answers, S1 goes on
```

The lease's expiry by the primary's clock, not the record's node, decides whether
a peer may start a ticket another node launched.

## Goal

A tick-launched lease that lapses is taken over by a peer that can run the ticket,
once, and the old session is fenced four ways. A hand claim keeps its ticket for
8 hours after its last renewal. Under `shared_state = "local"` nothing changes.

## Non-goals

- Sharing reports and folds across nodes (steep-quail): a refused report is dropped
  on the old node, and the taker's session does the work again.
- A push or merge already running when the lid closed (lanky-bay point 3, not covered).
- Running the homelab tick, or switching any node to `external`.
- New `SharedState` methods: `resume`, `claim_ticket` and `write_fleet_row` cover it.

## Code review

- relais: backend, lang:rust, lang:typescript, unix (tui left out: two stderr lines, no screen)

## Behaviour

"Shared" means the shared state answers `Shared::Shared`; under `NodeDecides` no
step below runs.

1. **Lapsed.** A row is open to takeover when its record names a session another node
   launched, its state is `Running`, its hold is not released, and, by the primary's
   clock, the hold expired (`launched = Tick`), or 8 hours passed since its last
   renewal (`launched = Hand`: expiry minus the 30-minute TTL, a production
   `LEASE_TTL_SECS` in `tick.rs`, plus 8 hours). A released hold (the session ended,
   its report on that node) is never open.
2. **Takeover.** Openness is judged only on a row read before the claim, with the
   primary's `now` (`read_row_at` returns it): after the claim the hold is the
   claimant's own. `start_bar` does not bar an open row. `node::claim_ticket` reads the
   row first and refuses, without claiming, a row another node launched that is not
   open, so no give-back releases a lapsed hold it did not take. On a granted claim of
   an open row it writes the record at once with no session, keeping node, attempts and
   failed day, so `ran_elsewhere` and `check_and_write` stay as they are and a launch
   that then fails leaves the ticket startable. It says `greenlift: <slug> <id> taken
   over from <node> (<session>): its lease lapsed`. The launch already starts from
   `origin/prog/<slug>/<id>` when it exists, else from the base.
3. **Pass fence.** The pass renews this node's running sessions as its first step, before
   drift, releases and the stranded reads. A session answered `Lost` whose launch record
   names a live local process (pid and start time match, `procs::same_process`) first
   gets `fenced-<session>` written in the drive directory and is then sent SIGTERM
   (`procs::terminate`), once: no signal when the marker exists or cannot be written.
   It says `lease lost <slug> <id>: stopped <session> (pid <pid>); <node> holds the
   ticket`, then `next: on <node>, greenlift programme drive <slug>`. A process with a
   terminal, or whose terminal cannot be read (`session_state::has_tty`), is only
   warned: `lease lost <slug> <id>: <session> has or may have a terminal; it was not
   stopped`, then `next: end that session; <node> holds the ticket`. With no node known
   the lines say `another holder` and `next: greenlift programme holders`. The pass also
   gives back the hold of an ended session that lapsed with nobody taking it: resumed,
   then released, so finished work is not taken over.
4. **Hook fence.** A new `greenlift native lease-fence --session <id> --cwd <dir>`
   answers for one session. Exit 0 when the state is local, the session has no launch
   record, its launch record says a hand launch (a new defaulted `by_tick` field, read
   before the primary is asked), or `tick::renew` answers renewed or claimed. Exit 26
   on `Lost`; exit 27 when the primary errs or the whole renewal does not answer within
   5 s; exit 28 (a warning) on `Lost` when the session's process has, or may have, a
   terminal. 26, 27 and 28 are new `CliOutcome` variants, each printing one stderr line
   and nothing on stdout, so no other error reads as a denial. The lines: on 26 `lease
   lost: <id> is held by <holder>; stop working on it (greenlift programme holders)`;
   on 27 `lease unconfirmed: the shared state did not answer; retry when this node
   reaches it (greenlift programme holders)`. The plugin's `tool.call` hook, for every
   tool, runs it when the session's last confirmed renewal is 30 minutes old by the
   wall clock (a loaded module has confirmed nothing, so its first call runs it). It
   denies the call on 26 and 27 with that line; on 28 it toasts the line, lets the call
   run, and does not check again for 30 minutes. Exit 0 moves the confirmed time to now;
   any other exit, a spawn failure or a run past 10 s lets the call run (the command
   bounds the primary itself). The hook is registered before every other `tool.call`
   hook and never throws: a throwing hook lets the call reach the tool.
5. **Report refused.** A launch that is over and whose session is marked fenced, or
   whose row (read this pass) names another node's session, makes no event and its
   branch is not pushed: `report of <session> refused: <id> is on <node>; its commits
   stay unpushed on local branch prog/<slug>/<id>` (`another holder` when no node is
   known). Its claim file is released as before. The stranded pass, which is detached and
   would push a gone session's branch, holds a branch whose launch session is marked
   fenced or, under a shared primary, whose row names another node's session; a test runs
   the pass after the release and reads origin's head.
6. **No force-push.** Under a shared primary the stranded pass no longer rebases a
   `prog/` branch: it holds it as `NeedsSession` ("a prog/ branch is never force-pushed;
   its next session merges the base into it"), so the drive judges it as it judges a
   conflicting rebase. Under `local`, and for any other branch, it rebases as today. No
   other drive step pushes with a force flag.
7. **Dry run.** It reads and says rules 1 and 5 (`would take over <slug> <id> from
   <node>`, `would refuse report of <session>`); it sends no signal and writes no marker.

## Phases

- [x] Phase 1 — the rule: `crates/greenlift/src/shared_state/tick.rs`,
  `crates/greenlift/src/shared_state/node.rs`, `crates/greenlift/tests/fleet_takeover.rs`
- [x] Phase 2 — the pass: `crates/greenlift/src/cli/programme/drive/steps.rs`,
  `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet.rs` (and its tests)
- [x] Phase 3 — the hook: `crates/greenlift/src/cli/native.rs`, `crates/greenlift/src/cli/mod.rs`,
  `crates/greenlift/src/cli/outcome.rs`, `README.md` (the exit table),
  `crates/greenlift-programme/src/programme/launch/record.rs`,
  `crates/greenlift/src/cli/programme/launch.rs`,
  `claude-plugin/hooks/lease-fence.ts`, `claude-plugin/hooks/register.ts`, its test
- [x] Phase 4 — no force: `crates/greenlift-programme/src/programme/stranded/act.rs`,
  `crates/greenlift-programme/src/programme/stranded/pass.rs` (an `Options` field for a
  shared primary; `greenlift-programme` cannot ask `SharedState`),
  `crates/greenlift/src/cli/programme/stranded/repository.rs` (sets it, and holds the
  fenced or taken branches of rule 5)
- [x] Phase 5 — docs: `docs/shared-state.md`, `docs/cli.md`, `changes/lapsed-lease-takeover.md`

## Verification

- Phase 1: `cargo test -p greenlift --test fleet_takeover` with the `FakeState` clock
  moved by hand, through `claim_ticket` and `hand_over` → a lapsed tick lease is taken
  over once and the row names the peer's session (a second peer is refused); the old
  holder's renewal answers `Lost` and its write under the old epoch `LeaseLost`; a hand
  lease is not taken at 31 min and is at 8 h, and a refused peer leaves its hold as it
  was; with no taker the old holder's renewal answers `Renewed` and its write goes
  through; a takeover whose launch is abandoned leaves the ticket startable; an ended
  session whose hold lapsed is released and not taken → 6 passed
- Phase 2: drive tests on one `FakeState` → a `Lost` running session with a live
  process is signalled once, said, and its report refused; one with a terminal is
  warned only; a fenced ticket's branch is not pushed; an unwritable marker sends no
  signal → `drive::fleet` tests pass (stopped once with SIGTERM, terminal warned, report refused, no signal without a marker, dry run names the takeover)
- Phase 3: `lease-fence` against a `FakeState` (lost → 26, down → 27, slower than 5 s →
  27, lost with a terminal → 28; renewed, claimed, local, no launch record, hand launch
  → 0; an environment error → none of 26-28); the plugin test → the first call runs the
  check; a call 31 min after the last confirmation is denied on 26 and 27, let through
  on 0, 28, a spawn failure and a timeout; no process runs within the 30 minutes → the fence's unit tests pass (lost, terminal, unknown process, hand launch, down, slow); the plugin suite passes, including a denial 31 min after a confirmation and one check shared by parallel calls; a missing launch record reads as no lease and an unreadable one as an error (unit test of `launch_record`). Not verified: the command end to end under a shared primary (this Mac runs local state, so the pilot returns before any record is read)
- Phase 4: the stranded test of a behind `prog/` branch under a shared primary →
  `NeedsSession`, no land with `--force`; the same branch under `local`, and a
  non-`prog/` branch, → rebased and landed as today → stranded pass tests pass (42), plus FleetHold tests
- Piloted: `greenlift native lease-fence --session x --cwd .` on this Mac (local state) → exit 0, no output → exit 0, no output (the local-state path only)

## Rollback

Revert the pull request. The launch record gains a defaulted field an older greenlift
ignores; the markers are new files in the drive directory that it ignores too.

## Decision log

- 2026-12-29 — the stranded pass stops rebasing `prog/` branches rather than
  force-pushing with a lease: a peer's session may be pushing that branch, and the
  stranded pass sees only this node's sessions. decided-by: agent (ADR-0080)
- 2026-12-29 — the hook check is a process run from the plugin once per 30 minutes of
  wall clock, not a Rust hook on every tool: greenlift's command hook is installed only
  on the Agent tool, and the plugin sees every call. decided-by: agent (ADR-0080)

## Outcome

Implemented as planned. Carried changes: a lapsed tick lease another node's
ended session left is now open to a peer, so the old drive test that expected
the peer to leave it was updated; the plugin's two unmatched `tool.call` hooks
were merged into one (the engine refuses two), the fence taking the session's
directory from `session.start`. The stranded `held:` wording for a taken-over
branch was not added: such a branch reads as claimed. A hand launch is asked
too (rule 4 says it exits 0): the panel's delta finding carried into
implementation, so that a hand session without a terminal, taken over after
8 hours, is denied; one whose process is gone or unknown is only warned, and an
unread primary lets it go on. decided-by: agent (ADR-0080). After the
implementation review: an ended session's lapsed hold is given back even with
no claim file; a fence marker holds the stranded branch only while its session
is the ticket's latest launch here; the marker is written whole and dropped
when the signal fails, unless the process had already ended (that branch has no
drive test); the plugin's check runs once per session at a time.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,lang:typescript,tui,unix body-sha=ab91a9fa96a7 -->
