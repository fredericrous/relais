---
status: active
branch: prog/fleet-orchestrator/t58-drive-launches-into-the-cluster
repos: [relais, homelab]
adrs: [ADR-0021, ADR-0024]
ticket: relais:fleet-orchestrator/t58-drive-launches-into-the-cluster
plan-id: p-01MAPK1WEHK88DWHHPT5JNT5D3
---
# The drive starts cluster actors

## Review panel

none — approve if an eligible ticket should take a cluster seat before a Mac place, and the drive should merge its PR.
📍 relais, homelab · 7 phases · 1 release · 1 step for you · next: Phase 1. Panel: architect, backend, rust, po, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26, as read today.
**Changed by review:** a second session never starts beside a live actor; seats are not over-committed; only the actor's own fork PR ships.
**Verdicts:** 6 approve-with-changes, backend approve on the final body; 9 carried into implementation; words 1301 → 1839 (×1.41, high findings and their tests); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-25-drive-starts-cluster-actors.reviews.md)

## Picture

```
 today                         after this plan
 -----                         ---------------
 ready ticket                  ready ticket --[eligible? seat free?]
      |                              |yes                  |no
      v                              v                     v
  [host cap] --> Mac session   cluster actor          [host cap] --> Mac
                                     |
                      +--------------+-----------------+
                      |              |                 |
                 never started   HELD fork-pr <PR>   DONE / HELD
                      |              |                 |
                      v              v                 v
              Mac, next pass   greengate ship       event run
                               merged: DONE <PR> --> fold
```

A ready ticket used to wait for one of the Mac's places; after this plan an
eligible one takes a cluster seat first, and its fork PR is merged by the drive.

## Goal

The tick starts a ready homelab ticket in a Substrate actor without anyone
launching it, ships the actor's pull request, and folds the ticket as it folds a
Mac session's. The Mac then keeps its places for the work only it can do. The
rule is t55's (accepted by the person on 2026-12-17); the seats are t56's.

## Non-goals

- A launcher for another repository (t59) or for GitHub (velvet-elder).
- relais runs inside an actor (t57), a second tick (lanky-bay's tickets).
- `relaunch` still starts on the Mac: a judged ticket is one that needed help.
- The actor gets no merge path and no token.

## Code review

- relais: backend, lang:rust, unix, tui
- homelab: none — one exit code in a tested launcher script

## Behaviour

1. **Settings.** `machine.toml` gains, per repository checkout name:

   ```toml
   [drive.cluster.homelab]
   launcher = "/abs/path/launch.sh"
   fork = "relais-actor-bot/homelab"
   resume = "tail -n 40 ~/.local/state/homelab-ticket-launch/{session}.log"
   ```

   `launcher` is absolute or the file is refused; `resume` is optional. With no
   entry, or no `[resources] cluster_seats`, nothing changes.
2. **`place = "mac"`** is a ticket key; any other value is a `check` problem.
3. **The place of one start**, in the walk's order (ADR-0021):
   - eligible: no `place = "mac"`, the map's repository has a launcher entry, and
     `repos` names no other repository (an actor works in one);
   - not eligible, or a cluster start of this ticket failed today (UTC): the Mac;
   - else a free seat: the cluster. The seats are `cluster.free` of
     `programme capacity`, less one per cluster start of the walk. `capacity` counts as
     `running` the larger of the listed actors and the live cluster launch records,
     since an actor is listed only minutes after its launch;
   - else the Mac, under the Mac's own rules. Seats that cannot be read are said once a
     drive: `cluster seats unread: <why>; eligible tickets go to the Mac`.

   A full Mac, a Mac shut by load and a spent worktree budget stop Mac starts
   only. The kill switch, a pause, a red main and a signal stop both.
4. **Asking for seats.** `kubectl-ate` is run at most once a drive, and only when
   an eligible ticket is ready: `programme capacity` gains `--no-cluster`, which
   the drive passes otherwise.
5. **The launch.** `relais programme launch … --cluster` runs the entry's launcher
   instead of `claude`, with its `resume`, over `RELAIS_LAUNCHER`, and records an actor
   with a new field `cluster: true`. The drive's Mac starts remove `RELAIS_LAUNCHER`.
   With no entry it exits 2, moves no claim and says
   `no [drive.cluster.<repo>] launcher in <machine.toml path>; add it, or launch without --cluster`.
   A printed retry repeats `--cluster`; with `--actor` it is refused. It takes no host
   place (ADR-0025 replaces the heads
   `programme.host-session-cap` and `programme.start-asks-the-host`: both then count the
   host's own sessions, and `cluster_seats` bounds the rest): the walk counts it neither in the Mac's room nor
   in the worktree budget.
6. **Counts.** The host session cap, `relais slots` and the worktree budget leave
   out sessions whose launch record says `cluster`; `actor` alone is also a local
   `RELAIS_LAUNCHER`. Records that cannot be read leave nothing out, with a warning.
7. **An actor that never started.** homelab's `launch.sh` exits 75 when its setup fails
   before the actor ran. An actor of this ticket that already exists and a refused
   claim stay exit 1: another session may hold the work, so the Mac must not start it.
   Only a `cluster` record reads 75 so. `launches` then says `ended` with
   `no actor started: <last stderr line>` and `"unstarted": true`. The next pass
   makes no event and no page: it keeps the claim until it starts the ticket on
   the Mac, and not in the cluster again that UTC day; the pass skips its release of
   that claim and puts the ticket in `ready` itself, as for a budget relaunch. A
   launcher that cannot be spawned counts the same, its claim released as today:
   `launch --cluster` exits 75 for that alone, and the walk goes on with the map's other
   starts. `events.json` keeps each ticket's failed UTC day. Either is said on stdout and in `pass.log`:
   `cluster start failed <id>: <reason> (log: <session>.err); Mac until tomorrow UTC`,
   and one `cluster_start_failed` line in `events.jsonl`.
8. **An actor's `HELD fork-pr …: <PR>`** is not a hold. The pass reads that pull
   request from the forge of the map's repository and ships it only when its head
   repository is the entry's `fork` and its head branch is `prog/<slug>/<ticket>`; the URL is the actor's text, so nothing else
   of it is trusted. It runs `greengate ship <n> --wait 0 --json` in the main
   checkout, at most one a pass, the one asked longest ago first:
   - 0: the ticket's event is `done` with `DONE <PR>`, whether or not the ticket
     now reads closed;
   - 10, 12, a missing PR, or another branch: a `held` event naming why;
   - anything else (pending, blocked, unread): asked again by the next pass, for
     2 h from the first ask, then a `held` event that says so.

   The report is read before the row makes its event, ticket open or not, and what was
   merged is remembered before the event is made, so a pass that dies in between folds
   it next time; the launch record stays until then. While it waits, the ticket starts
   nowhere, and the pass says `waiting <id>: <PR> (<why>), asked since <HH:MM> UTC`; a
   merge says `shipped <id> <PR>`.
9. **Said.** `launched <id> <session> … in the cluster`; a dry run says
   `would launch <id> (<tier>) in the cluster`; `launches` rows of an actor start
   their detail with `cluster actor`, and carry `"actor": true` in JSON. A held or
   ended actor's event says it ran in an actor, and that a ticket held for a tool
   the actor lacks gets `place = "mac"` in its ticket file, which it names. After a
   ship failure it gives the PR and `greengate ship <n>`.

## Phases

- [x] Phase 1 — settings, the ticket key, the rule and the counts, all pure or read-only:
  `crates/greenlift-policy/src/policy/machine.rs`,
  `crates/greenlift-policy/src/policy/mod.rs`,
  `crates/greenlift-programme/src/programme/place.rs`,
  `crates/greenlift-programme/src/programme.rs`,
  `crates/greenlift-programme/src/programme/parse.rs`,
  `crates/greenlift-programme/src/programme/model.rs`,
  `crates/greenlift-programme/src/programme/claim/store.rs`,
  `crates/greenlift-programme/src/programme/worktree_budget.rs`,
  `crates/relais/src/cli/programme/capacity.rs`,
  `crates/relais/src/cli/programme/host_place.rs`,
  `crates/relais/src/cli/slots/mod.rs`
- [x] Phase 2 — `launch --cluster`, the unstarted actor and the `launches` rows:
  `crates/relais/src/cli/mod.rs`,
  `crates/relais/src/cli/programme/launch.rs`,
  `crates/relais/src/cli/programme/launches.rs`,
  `crates/greenlift-programme/src/programme/launch/claude_code.rs`,
  `crates/greenlift-programme/src/programme/launch/record.rs`
- [x] Phase 3 — the walk picks the place, and falls back:
  `crates/relais/src/cli/programme/drive/queue.rs`,
  `crates/relais/src/cli/programme/drive/start.rs`,
  `crates/relais/src/cli/programme/drive/read.rs`,
  `crates/relais/src/cli/programme/drive/prepare.rs`,
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/greenlift-programme/src/programme/drive.rs`,
  `crates/greenlift-programme/src/programme/drive/store.rs`
- [x] Phase 4 — the fork PR is shipped and folded:
  `crates/relais/src/cli/programme/drive/ship.rs`,
  `crates/relais/src/cli/programme/drive/read.rs`,
  `crates/relais/src/cli/programme/drive/runs.rs`,
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/greenlift-programme/src/programme/drive.rs`,
  `crates/greenlift-programme/src/programme/drive/store.rs`,
  `crates/greenlift-programme/src/programme/drive/fork_pr.rs`,
  `crates/greenlift-programme/src/programme/stranded/forge.rs`,
  `crates/relais/tests/programme_drive.rs`
- [x] Phase 5 — homelab, its own PR, merged first:
  `scripts/substrate/ticket-launch/launch.sh`,
  `scripts/substrate/ticket-launch/test-launch.sh`
- [x] Phase 6 — the record and the docs:
  `.adr/records/0025-a-ready-ticket-takes-a-cluster-seat-first.md`,
  `.adr/records/HEADS.md`, `docs/cli.md`,
  `claude-plugin/skills/programme/SKILL.md`, `changes/drive-starts-cluster-actors.md`
- [ ] Phase 7 — live: a relais release with this change is installed, the settings
  are in place, and one tick pass starts a real homelab ticket in the cluster; the
  ticket's Resolution holds the pass line, the actor's session, its PR, the fold's
  commit, the `shipped` line, the `launches` row, and the Mac's load and session count
  before and during the run, with no `launch` or `ship` run by hand:
  `docs/programmes/fleet-orchestrator/t58-drive-launches-into-the-cluster.md`

### 🧑 Your steps

- `add [resources] cluster_seats and [drive.cluster.homelab] to ~/.config/relais/machine.toml` — because a guard keeps agents from writing that file, which holds the trust grants

## Verification

| check | expected | observed |
|---|---|---|
| test: the rule over every branch of t55 | the four answers | `programme/place.rs`: 3 tests pass |
| test: walk, Mac full or shut by load, one seat, two eligible tickets | one starts in the cluster, one waits with the Mac's reason | `a_full_or_load_shut_mac_still_starts_one_ticket_in_the_free_seat` passes |
| test: walk, seats full or unread | eligible tickets start on the Mac | `no_seat_or_unread_seats_send_eligible_tickets_to_the_mac` passes |
| test: no eligible ready ticket | capacity asked with `--no-cluster` | `the_seats_are_listed_only_for_an_eligible_ticket_and_once` passes |
| test: binary, a launcher that exits 75 | next pass: no event, the claim kept until the Mac launch, no cluster launch that day | `an_actor_that_never_started_keeps_its_claim_until_the_mac_starts_the_ticket` passes |
| test: binary, a fake launcher reporting `HELD fork-pr`, a fake `greengate` | one `done` run with `DONE <PR>`; nothing shipped again | `a_fork_pr_is_shipped_once_and_folded_as_done` passes |
| test: PR from another branch, or not a fork | not shipped, one `held` event | `a_pull_request_of_another_fork_or_branch_is_held_and_not_shipped` passes |
| test: ship pending, then past 2 h | no event, then one `held` event | `a_pending_ship_is_waited_on_for_two_hours_then_held` passes |
| test: a cluster claim; a local `RELAIS_LAUNCHER` claim | left out of the host count, `slots` and the worktree budget; still counted | the store, worktree budget and capacity tests and `once_leaves_out_a_session_launched_into_a_cluster_actor` pass |
| test: one Mac place, one seat, two eligible tickets | both start | `one_mac_place_and_one_seat_start_both_tickets` passes |
| test: one seat, a live cluster record, no actor listed | `cluster.free` is 0 | `a_live_cluster…` in `programme_capacity` passes |
| test: a launcher that cannot be spawned | the map's other tickets still start | `a_launcher_that_cannot_be_spawned_lets_the_maps_other_tickets_start` passes |
| test: `launch --cluster` with no entry; a relative `launcher`; `place = "x"` | exit 2 and the claim unmoved; file refused; `check` problem | tests in `programme_launch`, `machine.rs` and `parse.rs` pass; by hand, `place = "moon"` gives exit 2 and names "mac" |
| test: merged, ticket closed, `done` not yet written | the next pass writes one `done` event | `a_remembered_merge_is_folded_though_its_ticket_closed` passes |
| `test-launch.sh` in homelab | 75 when setup fails before the actor runs; 1 after, and for an existing actor or a refused claim; 2 and signals unchanged | PASS, homelab PR 2517, merged |
| pilot: built binary, scratch state, a stub launcher | `drive --dry-run` and a pass name the cluster | on a scratch map named homelab with the real `kubectl-ate` listing: 1 seat free, `would launch t1 (approved) in the cluster`, the `place = "mac"` ticket and the third on the Mac; the live pass is the tests' |
| the suites of the changed crates, on the tree rebased over t68's read deadline | green | clippy clean; 2996 of 2996 pass, `programme_drive` included |
| live (Phase 7) | the ticket's list | |

## Rollback

Remove `[drive.cluster.homelab]`: every start is on the Mac again. Do so when fewer
than 6 of the first 10 cluster starts end in a merged PR, or when a PR that is not the
ticket's own is merged. An older relais refuses a `machine.toml` holding the table, so remove it before a downgrade; it
drops the new memory in `events.json`, and a merged PR shipped twice exits 0.

## Decision log

- 2026-12-25: the claim of an unstarted actor is released and taken again in the
  same step, under the drive lock, rather than moved, because `claim` has no
  hand-over outside `launch`. decided-by: agent (ADR-0080)
- 2026-12-25: Phases 1 to 4 ran through relais (run-663749e73f0e0-9663 and
  run-6637832b07434-177bf). Both workers reached their one-hour wall, the first
  while queued for a host slot, and ended `cancelled` with their candidate kept.
  Each candidate was applied and finished by hand. The verify runs that followed
  (run-6637585c41b93-151d, run-663790c4377b6-6728) were cancelled: the first could
  not compile without a file the contract's scope had left out.
- 2026-12-25: `ship` exit 3 (no such pull request) is refused at once, as
  Behaviour 8 has it for a missing pull request.
- 2026-12-25: added in review: `fork` is required beside `launcher`; a hand
  `launch --cluster` asks for a free seat; a signal waits for a ship under way,
  which is announced first, because a merge cut half way has no known outcome.
- 2026-12-25: the settings test is Unix only: `/abs` is not an absolute path on
  Windows, where CI caught it; the launcher runs on Unix only.
- 2026-12-25: the pass checks the pull request's branch and fork, not only its
  number, because the report is written inside the actor and `ship` merges as the
  person. decided-by: agent (ADR-0080)
- 2026-12-25: an actor's PR is merged on green checks with no implementation review
  on record on the Mac, as t55's answer 3 has it (accepted by the person); ADR-0025
  states it as the exception to `programme.stranded-work`.

## Implementation review

- implementation-review: approve on the confirming Delta; ten findings fixed; `ship` exit 3 deliberate, see the Decision log (184k + 88k + 63k tokens, 131 + 60 + 54 s).
- backend: approve; a hand launch's unlocked seat count is deliberate, named with `holds-until` in the code (123k + 66k + 24k).
- lang:rust: approve; eight findings fixed (105k + 48k + 19k).
- unix: approve; a signal waits for a ship under way, deliberate and announced (103k + 57k + 31k).
- tui: approve; seven findings fixed (78k + 62k + 29k). The full stop a brief puts after a command is deliberate: a model reads it.
- After the rebase over t68: the five seats approve again, one comment moved (114k + 28k + 35k + 47k + 53k).

<!-- panel: repos=relais,homelab adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=0f5b71dd960f -->
