---
status: done
branch: prog/fleet-orchestrator/homey-quill-each-tick-claims-a-ticket-on-the-primary-before
repos: [relais]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/homey-quill-each-tick-claims-a-ticket-on-the-primary-before
plan-id: p-01MARQ9B5VQDDZJNE5WX1D961R
---
# Tick claims on the primary

## Review panel

none — approve if a ticket another node ran should wait for that node until its report is shared.
📍 relais · 5 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** an ended, unfolded session keeps its ticket from the peer; every release gives the shared lease back; the hand-over checks the row again.
**Verdicts:** backend approve on the final body, 3 approve-with-changes, codex rework fixed; 9 carried into implementation; words 1227 → 1570 (×1.28, blocking and high findings).
📄 Full reviews: [reviews](2026-12-26-tick-claims-on-the-primary.reviews.md)

## Picture

```
 Mac tick                  primary                homelab tick
 --------                  -------                ------------
 beat ------------------->  nodes  <------ beat (seats, repos)
 renew live sessions ---->  rows   <------ renew live sessions
 read nodes: a peer has
 a seat for this ticket?
 yes: leave it
 no: claim -------------->  lease  <------ claim, else skip
 launch: to the session ->  row    <------ launch: to the session
 no answer: start nothing     X      no answer: start nothing
```

The lease on the primary, not the claim file, decides which tick starts a
ticket, and the peer's beat decides which tick should ask first.

## Goal

Two ticks that share a primary start each ready ticket once. A node on
`shared_state = "local"` (every node today) behaves exactly as before.

## Non-goals

- Taking over a lapsed lease and fencing its session (jade-grouse).
- Sharing reports, holds, attempts and folds (steep-quail); one switch and
  ceiling (icy-deer); running the homelab tick (zigzag-horse).
- Switching any node to `external`. It waits on those tickets, tough-jar, and
  homelab an-t151. No `relais` verb writes `shared_state`.
- New `SharedState` methods: the deployed primary serves every call used here.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

"Shared" below means the shared state answers `Shared::Shared`. Under
`NodeDecides` no step runs and no output changes. New diagnostics go to stderr, so
`--format json` stays one document.

1. **One key.** A ticket's resource on the primary is keyed by
   `<owner>:<name>` of the map repository's `origin`, in lower case, whatever
   the URL's form, user, port or host (the homelab may reach one forge by another
   name). Claim files, launch records and drive directories keep today's
   path key, so nothing on disk moves. A repository whose `origin` does not parse
   is refused under `external`, naming its path and
   `next: git -C <path> remote set-url origin <url>`. `programme holders` names claim
   files by the shared key under `external`, so they still merge with the primary's rows.
2. **The beat.** Each map's pass first writes this node's beat; so do the walk and
   the finish, since a round over every map takes minutes and a beat is fresh
   for 180 s. It holds the cluster seats free (read once a drive, less the
   drive's own starts) and the repositories of `[drive.cluster]`. A Mac's beat holds 0
   and none: its seats are not offered to a peer. A stopped drive does not beat, and
   one under the disk floor beats 0, so no ticket is left to it.
3. **Unread primary.** The drive's calls run under a deadline (`node::within`). An
   error or a missed deadline of the beat or of a read makes the pass start, resume and
   fold nothing. The tick then also skips the watch's resume and the stranded pass. The
   tick says it once per outage, and appends `primary_unread` to `events.jsonl` (a marker
   file, as `load_shut` has) and `primary_read` when it answers again; a hand drive says it
   every time, with the error. The drive exits 3. Running sessions go on.
4. **Renewal.** For each launch of the map found running, the pass resumes the
   session's lease. A row nobody holds is claimed for it (a session older than the
   switch), and its record is written (this node, that session, `running`) so rule 5 covers it. A row another holder has is said, `lease lost <slug> <id>: held by <session>;
   two sessions may be on it`, with `next: greenlift programme holders`; nothing is killed yet
   (jade-grouse). A paused map renews nothing, which rule 5 makes harmless.
5. **What may start.** Of the ready tickets, the pass drops one whose row has a live
   hold, or names a session another node launched, held or not: that session's report
   is on that node alone until steep-quail shares it, so only that node starts the ticket again.
6. **Whose ticket.** Under a shared primary a tick starts on its own host's seats
   only (ADR-0122). macOS is the Mac host; any other is the cluster host.
   - The cluster host starts a ticket in the cluster or not at all, by t58's
     rule: eligible, no failed cluster start today, a free seat.
   - The Mac host starts on the Mac. It leaves a ticket to a peer when the peer's beat
     is at most 180 s old by the primary's clock, the ticket would be eligible
     there by the same rule (`place` is not `mac`, one repository, which the peer
     serves), no cluster start of it failed today, its row names no session of this
     node, and it is among the first `free` such tickets in the walk's order.

   A ticket rules 5 and 6 drop says why: `left <id> to <node>`, `<id> is on <node>`.
7. **Claim.** `programme claim` takes the lease, reads the row again under it, and
   gives it back when the row names a session another node launched (its own lease is no refusal). A refusal by the primary
   names the holder or node and does not offer `--steal`, which the primary ignores.
8. **Hand-over.** The primary never moves a live hold, so `programme launch`
   releases the driver's lease, claims for the session, checks the row again as rule 7 does (a
   peer may have run the ticket in between) and writes it: node, session, launched by tick or hand, `running`; attempts and failed day are kept. A
   peer that claims in between wins, and the launch is refused with nothing started.
9. **Release.** Every path that deletes a claim file (`programme release`, a failed launch, a
   pause, a signal) gives the shared lease back too. No lease crosses processes:
   renewal, hand-over and release build the token from the row, and only when its
   holder is that session. When the primary cannot take it, one warning says the hold ends by itself.
10. **Failed cluster start.** The day goes on the row, its session cleared, before the lease is
    released, both when the launcher cannot be spawned and when no actor started; a
    pass that finds it unwritten writes it. The cluster host then skips the ticket
    until the next UTC day, and the Mac takes it at once.
11. **Dry run.** It reads the primary and says rules 3, 5 and 6; it writes no beat,
    renewal, claim, row, marker or event.

## Phases

- [x] Phase 1 — the shared key: `crates/greenlift-programme/src/programme/claim/rules.rs`,
  `crates/greenlift-programme/src/programme/load.rs`,
  `crates/greenlift/src/shared_state/node.rs`,
  `crates/greenlift/src/cli/programme/claim_cli.rs`,
  `crates/greenlift/src/cli/programme/holders.rs`
- [x] Phase 2 — the tick's rules as a library, with the test the ticket names:
  `crates/greenlift/src/shared_state/tick.rs`,
  `crates/greenlift/src/shared_state/node.rs`,
  `crates/greenlift/tests/fleet_claim.rs`, `crates/greenlift/Cargo.toml` (the test
  builds `FakeState` through a dev-dependency on the crate's own `conformance`)
- [x] Phase 3 — claim, launch and release: `crates/greenlift/src/cli/programme/take.rs`,
  `crates/greenlift/src/cli/programme/launch.rs`,
  `crates/greenlift/src/cli/programme/relaunch.rs`,
  `crates/greenlift/src/cli/programme/launches/wait.rs`,
  `crates/greenlift/src/cli/programme/session.rs`
- [x] Phase 4 — the drive: `crates/greenlift/src/cli/programme/drive.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/tick.rs`,
  `crates/greenlift/src/cli/programme/drive/prepare.rs`,
  `crates/greenlift/src/cli/programme/drive/steps.rs`,
  `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/src/cli/programme/drive/queue.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`
- [x] Phase 5 — docs: `docs/shared-state.md`, `docs/cli.md`,
  `changes/tick-claims-on-the-primary.md`

## Verification

- Phase 1: two checkouts at two paths, one with an ssh and one with an https
  `origin`, claim one ticket on one `FakeState` → the second is held by the first → pass (`two_checkouts_of_one_repository_claim_one_ticket_under_one_key`)
- Phase 2: `cargo test -p greenlift --test fleet_claim` (the crate was `relais` when the
  ticket was written) → two ticks start each ready ticket once; the Mac leaves only
  rule 6's tickets; an unreachable tick starts nothing; a lost race in the
  hand-over starts one session → pass (`fleet_claim`)
- Phase 3: a peer claims, runs and releases inside the hand-over → nothing is spawned and the
  peer's row stands → pass (`a_peer_that_runs_inside_the_hand_over_leaves_nothing_spawned`, in `hold.rs`)
- Phase 3: a launch that cannot spawn, a `programme release`, and a pause after a claim, each
  on a `FakeState` → the row has no hold → pass (`hold.rs` tests)
- Phase 4: two real passes over one `FakeState` in the drive's own tests (the pass takes the
  state; the test's `Greenlift` runs the real claim, hand-over and release cores) → each ticket is
  launched once, also when its session ended unfolded between them → pass (`the_mac_leaves_a_ticket_to_a_fresh_peer_and_each_is_launched_once`, `a_session_that_ended_unfolded_is_not_started_by_the_peer`)
- Phase 4: a cluster start fails, then both ticks pass → the row carries the day, the cluster
  host skips the ticket, the Mac starts it once → pass (`a_failed_cluster_start_is_skipped_there_and_taken_by_the_mac_at_once`)
- Phase 4: one live session, one row nobody holds, one row another holds → renewed, claimed and written with its session,
  `lease lost`; the claimed session then ends and the peer's pass does not start it → pass (`running_sessions_are_renewed_and_a_lost_lease_is_said_once`, `a_session_that_ended_unfolded_is_not_started_by_the_peer`)
- Phase 4: a primary down, then one that never answers, two tick passes each → exit 3, nothing
  started, one line and one `primary_unread` → pass (`drive/fleet/tests.rs` outage tests)
- Phase 4: `programme drive --all --dry-run` of the built binary on this Mac (local
  state) against 0.125.0's → the same lines and exit status → run on one map (`drive fleet-orchestrator --dry-run`, each binary on an empty state dir): same exit status 0 and same lines bar the program name. `--all` was not compared: the two builds keep separate state since the rename, and the new one walked every worktree from cold.

## Rollback

Revert the pull request. No file format changes, and no node is on `external`.

## Decision log

- 2026-12-26 — the key drops the forge's host: two names for one forge would start a
  ticket twice, while two repositories sharing `<owner>:<name>`, a map and a
  ticket id only delay one start. decided-by: agent (ADR-0080)
- 2026-12-26 — a ticket another node's session worked is left to that node until jade-grouse
  and steep-quail share its end: a peer would start it again before its fold.
  decided-by: agent (ADR-0080)
- 2026-12-26 — the hand-over is release then claim, not a new call: a new
  `SharedState` method would need a rollout of the primary, and a lost race
  starts nothing. decided-by: agent (ADR-0080)
- 2026-12-26 — the host's kind is its operating system, not a setting: ADR-0122
  names exactly these two hosts. decided-by: agent (ADR-0080)

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=415749971b87 -->
