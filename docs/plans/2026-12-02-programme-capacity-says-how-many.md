---
status: done
branch: prog/drive-only/t24-programme-capacity-command
repos: [relais]
adrs: [ADR-0092]
ticket: relais:drive-only/t24-programme-capacity-command
plan-id: p-01M8VJ5KF4DZF091X1S6W4BCWX
---
# Programme capacity says how many

## Review panel

👉 **Decide:** none — approve if claims plus the host's own slot read give the driver one `free` number with no constant 3.
📍 relais · 2 phases · next: Phase 1. Panel: architect, backend, lang:rust, po, tui, unix (sonnet); codex: not run (ticket agent).
**Changed by review:** a session's slots beyond its claims count; sizing and directory from the heavy path; a `fallback` key and a quiet `--json`.
**Verdicts:** round 2: 3 approve, 3 approve-with-changes; 7 carried; words 1422 → 1744 (×1.23); remove 0, merge 0. Ledger record failed (nested transcripts).
📄 Full reviews: [2026-12-02-programme-capacity-says-how-many.reviews.md](2026-12-02-programme-capacity-says-how-many.reviews.md)

## Picture

```
 claims/<key>/<slug>/*.toml            slot dir (greenharness-slots status)
  live work claims: t1 (S1), t2 (S2)    cap 3, holders [S1 test, X gate]
           |                                      |
           v                                      v
   held_by_driver = 2              held_by_others = X gate = 1 (S1's
   claims per session: S1 1, S2 1    one slot is within its one claim)
           \                                     /
            +---- free = max(0, 3 - 2 - 1) = 0 -+
 relais programme capacity --dir <map dir> --json
   {"free":0,"held_by_driver":2,"fallback":null,"pools":[{"kind":...}]}
 no host slots (off, or slot dir unusable): pools [], free = max(0, 1-2)
```

The driver's step 2 reads one number instead of adding a constant to a
second reading.

## Goal

A driver asks `relais programme capacity` how many ready tickets it may
start now and claims that many. The number is the host's own slot cap less
the programme's tickets in flight and the slots other sessions hold, so a
host whose cap is not 3 gets its own number and a ticket session that holds
no slot while it thinks still counts.

## Non-goals

- The cluster pool (t12: waits on agents-many-nodes and a pod launcher).
- Liveness of a claim's session: a dead session's claim counts until t20's
  `watch --end-dead` frees it or its 8 h hold lapses; t21 wires `watch`
  into the loop.
- t11's launch records: capacity reads claims, which exist on main today
  and which a running launch holds (see Decision log).
- Any edit to the skill beyond step 2's capacity sentence; the map's
  Handoff and other tickets.

## Code review

- relais: backend, lang:rust, unix, architect (tui left out: stdout is one number, stderr one line, no interactive surface)

## Behaviour

**`relais programme capacity [--dir <dir>] [--json]`**, read-only: it
claims, writes and fetches nothing (the slots crate may create its own
empty private slot directory, as `greengate slots` does). `--dir` is the
programme directory, `docs/programmes/<slug>`, as `frontier <dir>` takes
it; the default is the current directory. The programme is read as of the
last fetch, for its claim key only.

**Tickets in flight** (`held_by_driver`): the programme's live `work`
claims on its open tickets (as the map reads at the last fetch), whoever
holds them (a ticket session after the launcher's handover, or the driver
between its claim and the launch; one driver per programme, ADR-0092, so
all of them are this drive's). A claim file that does not parse and still
holds counts too, when its path (the ticket id in its file name) names an
open ticket. Handoff claims, and claims on a closed or unknown id (a
`close-t09` claim of a closing PR, a ticket closed since), do not count:
`frontier` and `claim` sweep those away.

**The laptop pool.** The sizing and the slot directory are the ones
relais's heavy path uses: `verify::host_plan(from_host(detect_cores()),
machine.toml host_slots)` (`GREENGATE_HOST_SLOTS`, `greengate.hostSlots`,
else half the physical cores), and machine.toml `shared_host_slots` (a
path, `"off"`, or unset for `greenharness_slots::dir()`); an absent or
invalid machine.toml reads as unset. They are read with
`status_in_on(dir, sizing, plan.machine)`, the read `greengate slots
--json` makes. Each holder record is matched to the claims by `session`:
a session of a counted claim adds only its slots beyond its claims,
`max(0, slots - claims)`; any other holder adds its slot; each `unknown`
slot (record unreadable) adds one. That sum is `held_by_others`, so one
ticket session's heavy command is not counted twice, and a driver holding
gate slots while a claimed ticket waits is not undercounted. `waiting` is
the queue length, reported, not subtracted. `free = max(0, cap -
held_by_driver - held_by_others)`. `source` is `greenharness-slots <dir>`.

**No slot manager.** When the sizing is off, `shared_host_slots` is
`"off"`, the platform has no flock, the directory is unusable (the heavy
path's `slot_dir_problem`, made public to the binary), or `status_in_on`
fails, the pool is absent: `pools` is `[]`, `fallback` names why, and
`free = max(0, 1 - held_by_driver)`, never a constant 3. stderr says
`relais: no host slots (<why>); cap 1: free = 1 - <n> in flight`, and
when the sizing is off adds `set GREENGATE_HOST_SLOTS=<n> to size the
host`.

**Output.** ASCII, no colour. Exit 0 whenever a number was produced; a
closed stdout is not an error (the programme commands' `print_stdout`).
stderr comes before stdout. Text: stderr `relais: laptop: cap 3, 1 in
flight, 1 held by others, 0 waiting: 1 free`, stdout `free` alone on one
line. `--json`: stdout one object, `{"free": n, "held_by_driver": n,
"fallback": null | "<why>", "pools": [{"kind": "laptop", "cap": n,
"held_by_driver": n, "held_by_others": n, "waiting": n, "free": n,
"source": "..."}]}`, every key always present, and stderr empty unless the
pool is absent or a machine.toml could not be read (it then reads as
unset). Exit 2 when `--dir` is not a programme directory, with the
loader's existing line (`<dir> is not a programme directory: expected
<repository>/docs/programmes/<slug>`); exit 1 when the claims cannot be
read, with the existing `relais: programme claims: <cause>` line.

**The skill**, step 2 only: "Capacity is 3 minus this driver's unfinished
ticket sessions, capped by the free slots in `greengate slots --json`"
becomes "Run `relais programme capacity --dir <dir> --json` and read
`free`: the host's slot cap less the programme's tickets in flight (its
live claims) and the slots other sessions hold; with no host slots it is 1
less the tickets in flight. `free` already counts the sessions step 0
adopted, since each holds its ticket's claim: subtract nothing more. Any
other exit than 0: report its stderr line and stop." The rest of step 2 is
unchanged; when t11 has merged first, the sentence replaces t11's version
of it ("launched or adopted at step 0") and keeps t11's other edits. The phrase
test in `install::` pins the new sentence and asserts "3 minus" is gone.

## Phases

- [x] Phase 1 — the pure judgement, the command, tests: `crates/relais/src/programme/capacity.rs`, `crates/relais/src/programme/mod.rs`, `crates/relais/src/verify/heavy.rs`, `crates/relais/src/cli/programme/capacity.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/tests/programme_capacity.rs`
- [x] Phase 2 — the skill's step 2, its phrase test, the Resolution, the release note: `claude-plugin/skills/programme/SKILL.md`, `crates/relais/src/install/mod.rs`, `docs/programmes/drive-only/t24-programme-capacity-command.md`, `changes/programme-capacity.md`

Both phases ship in one PR: Phase 1 alone changes no drive.

## Decision log

- 2026-12-02 — Tickets in flight are read from the programme's live `work`
  claims, not from t05's `launches/<id>.json`, because a result file names
  no programme or ticket, and t11's launch records are not on main. Every
  running launch holds its ticket's claim (the handover happens before
  `claude` starts), so the count equals t11's `running` plus `unrecorded`
  rows, plus a session that died with its claim held: one slot too few
  until `watch --end-dead` (t20, wired by t21) frees it or its 8 h hold
  lapses. A follow-up measures, over the first 5 drives, the `free` 0
  answers given while no ticket session was alive.
- 2026-12-02 — The driver's own claims count, unlike t11's `unrecorded`
  rows: a ticket the driver claimed and has not launched yet is about to
  take a slot. So no session id is needed, and there is no `--driver`.
- 2026-12-02 — The slots are read from the crate relais already links,
  through the heavy path's own resolution, not by running `greengate
  slots`: no process, no output parsing, and the directory relais's own
  heavy commands queue on. "greengate absent" is therefore "no slot
  manager".
- 2026-12-02 — The constant 3 goes, so a host with a cap of 4 starts 4:
  the 3 copied greengate's cap (t12), and on this 6-core host the cap is
  3, so nothing changes here. ADR-0092 (`work.programme-map`) still says
  "at most 3, within `greengate slots`"; its amendment, to "within the
  `free` of `relais programme capacity`", is the decisions repository's
  and is filed as a follow-up, not made here. A ceiling of 3 kept in the
  command (architect, round 1) was rejected: the ticket asks for no
  constant 3.
- 2026-12-02 — The fallback is 1, not 3: a host with no slot manager has
  no measure of its load (t12). A person who set `GREENGATE_HOST_SLOTS=0`
  drives one ticket at a time; the release note says so.
- 2026-12-02 — `status_in_on` try-locks `admission` without waiting; when
  it is busy it reads the records of every slot without probing, so a
  freed slot whose writer still lives can read as held. `held_by_others`
  is then an upper bound, the safe direction; no retry is added.
- 2026-12-02 — A claim of a session with an `ended/` tombstone still
  counts until the next locked write deletes it, as `frontier` sees it.
- 2026-12-02 — A weight-2 lease writes one identical holder record into
  two slots and `status` lists it once, so a weight-2 holder counts one
  slot; greengate's own `held` has the same view. Accepted, said in a
  code comment.

- 2026-12-02 — Implementation review: an invalid or unreadable
  machine.toml warns on stderr under `--json` too (it reads as the
  defaults, and a caller must not miss it), so `--json` stderr carries the
  fallback and that warning; tested. The runner and `relais doctor` keep
  their own slot resolution beside `verify::host_queue_for`; moving them
  onto it is a follow-up, `holds-until: 2027-01-31` (the inbox line names
  it). A tombstoned session's claim still counts (above), deliberate.
- 2026-12-02 — Review after the t20 rebase: an unresolvable config
  directory (no override, no HOME) now warns like an unreadable
  machine.toml; `HostQueue` says why it is off (`SizingOff`,
  `Unusable`) instead of the caller re-deriving it.

## Verification

- Phase 1, binary tests (each pins `GREENGATE_HOST_SLOTS`,
  `GREENHARNESS_SLOT_DIR` (a fresh 0700 directory) and `RELAIS_STATE_DIR`
  on the child, with the fixture of `programme_launch.rs`; a lease is
  taken by the test process with `Waiter::new_in_on(dir, Sizing::Fixed(3),
  1, holder)`, its `session` set, and kept alive until the child exits):
  - no holders, no claims, cap 3 → stdout `3`, pool `{cap 3, 0, 0, free
    3}`, `fallback` null → `no_holders_gives_the_whole_cap` → passes
  - cap 4, nothing held → `4` → `a_host_cap_other_than_3_gives_its_own_number` → passes
  - one lease by session X, no claims → free 2, `held_by_others` 1 →
    `a_holder_of_another_session_takes_a_slot` → passes
  - a claim of t2 by S and a lease by S → free 2, `held_by_driver` 1,
    `held_by_others` 0 → `a_holder_of_a_ticket_session_is_not_counted_twice` → passes; a second slot of S gives free 1
  - `GREENGATE_HOST_SLOTS=0` and one claim → `pools` `[]`, `fallback` set,
    free 0; no claim → 1; a slot directory that is a file → fallback too →
    `no_slot_manager_falls_back_to_one` → passes
  - a live claim on a closed ticket and one on an unknown id → free 3 →
    `a_claim_on_a_closed_or_unknown_id_is_not_counted` → passes
  - `--dir` not a programme directory → exit 2 with the loader's line; an
    unreadable claims directory → exit 1; `--json` stdout parses alone and
    stderr is empty → `errors_and_json_contract` → passes, a closed stdout exits 0 too; `shared_host_slots_is_honoured` (path, `"off"`, an invalid machine.toml warning) → passes
- Phase 1, unit tests of the pure judgement over a small input struct
  (cap, holder sessions, unknown, waiting): unknown slots, handoff claims
  ignored, unparsed claim counted, saturation at 0, a session holding 3
  slots with 2 claims at cap 3 → free 0 → 7 unit tests pass
- Phase 1, measured on this host with the worktree's built binary,
  `relais programme capacity --dir docs/programmes/drive-only --json`
  beside `greengate slots --json` and the drive-only claims: expected cap
  3, `held_by_driver` the live drive-only claims on open tickets, `free`
  by the rule from the same reading; wall time under 1 s, recorded →
  cap 3, `held_by_driver` 3 (t11, t20, t24, all the driver's session),
  `held_by_others` 0 (its 3 slots within its 3 claims), `free` 0, text
  and `--json` agreeing; wall time missed: 0.98 to 1.33 s at load 54 on
  the debug binary (`greengate slots --json` 0.06 s)
- Phase 2: `the_programme_skill_drives_an_approved_map_to_its_end` passes
  with the new phrase and without "3 minus" → passes


## Implementation review

- implementation-review (opus): round 1 approve-with-changes, 2 blocking fixed (flag argument → `NoSlots`; `value` → `answer`); Delta 1 blocking fixed (`n` → `slot_count`), Delta 2 approve; 95k+37k+25k tok, 64+48+28 s.
- backend (sonnet): approve-with-changes, then Delta lows; deliberate: an ended session's claim still counts until the sweep (Decision log); 55k+24k tok.
- lang:rust (sonnet): approve-with-changes, `NoSlots`, `PoolKind`, `to_string`, typed warning fixed; Delta approve; 34k+23k tok.
- architect (sonnet): approve-with-changes, Delta lows; deliberate: runner and doctor slot resolution moved later, `holds-until: 2027-01-31` and an inbox line; 47k+23k tok.
- unix (sonnet): round 1 approve; its machine.toml warning low fixed and tested; 38k tok.

- After the rebase onto t11 (#703, tree e38ad8f3c63d): implementation-review approve (85k tok, 76 s); backend, lang:rust, architect, unix approve-with-changes (49k, 41k, 40k, 44k tok). Deliberate: a broken machine.toml reads as greengate's defaults (the gates' own queue); the launch handover is a `work` claim (`launch.rs:293`), so no window; doc rewrap, a quiet `--json` fallback line, a missing-HOME warning, a root-only test skip, a release-binary timing: lows, left as they are.
- After the rebase onto t20 (#704, tree b98365783): implementation-review approve-with-changes (missing-HOME warning, blocking, fixed and tested; ticket `--json` sentence fixed), Delta approve (the ticket sentence fixed in 0bc68358f); backend, lang:rust, architect, unix approve-with-changes, `HostQueue` variants fixed, Delta approve. Deliberate: text-mode stderr line, root-only chmod case, JSON key set not pinned.

## Outcome

Shipped in one PR: `relais programme capacity` (laptop pool, fallback
of 1), the skill's step 2 reading it, the phrase test, the release
fragment. Observed on this host 2026-12-02, with the worktree's built
binary, the drive-only claims (three `work` claims by the driver's session):
`free` 0, cap 3, `held_by_driver` 3, `held_by_others` 0, text and `--json`
agreeing, 0.98 to 1.33 s wall under load 54 (`greengate slots --json`
0.06 s). Focused tests: `programme_capacity` 8 of 8, `programme::capacity`
unit tests and `the_programme_skill_drives_an_approved_map_to_its_end`,
all passing. Surprise: the host's three holders were all this drive's
session, so the cap was full with no other session at all.
Follow-ups in the inbox: the ADR-0092 amendment, and the stall measurement
(due 2026-12-16).

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=198c73e194fb -->
