---
status: done
branch: prog/fleet-orchestrator/t51-frontier-no-fetch-hangs-agents-many-nodes
repos: [relais]
ticket: relais:fleet-orchestrator/t51-frontier-no-fetch-hangs-agents-many-nodes
plan-id: p-01MA895YHF1CJ5DSDVRVDNZJ6T
---
# The tick bounds its read probes

## Review panel

👉 **Decide:** none — approve if a 300 s wall per tick probe is the right bound (decided-by: agent (ADR-0080)).
📍 relais · 1 PR · next: implement Steps 1 to 5. Panel: architect, backend, lang:rust, po, tui, unix (sonnet), codex.
**Changed by review:** `run_bounded` seam; `programme <what>:` prefix on a timeout; per-probe, not per-map, bound (codex).
**Verdicts:** architect approve, 5 approve-with-changes; codex rework (2 high applied, backend delta approve-with-changes); 16 carried; words 654 → 1022 (×1.56, mostly corrections); remove 0, merge 0.

## Picture

```
 today                              after this plan
 -----                              ---------------
 tick -> map A: frontier (75 min)   tick -> map A: frontier -300 s-> killed
           |  (waits, unbounded)               |  "drive failed: timed out"
           v                                   v
         map B ... reap                      map B -> ... -> reap
         (an hour late)                      (same round)
```

A tick's probe used to hold the round for as long as it ran; after this plan
it is killed at 300 s, its map fails for that round, and the next map runs.

## Goal

One map cannot stall a tick pass. On 2026-12-16 the launchd tick sat over
75 minutes in `relais programme frontier .../agents-many-nodes --json
--no-fetch`, so that round reached no reap and no launch (t44).

Why it took that long (measured 2026-12-20 on this Mac):

- The installed relais on 2026-12-16 was 0.112.0 (t47's hold, 14:50 that
  day). Its `branch_tips` judged every `prog/<slug>/` ref, local and
  `origin`'s, one after another: `rev-list --count`, then `merge-tree
  --write-tree` and `rev-parse`, or a first-parent `log`. homelab has 886
  such refs for agents-many-nodes (407 local, 479 remote), so about 2,600
  sequential git processes, each bounded only by its own 30 s.
- The same judgement over 60 of those refs takes 36 s now, at a load
  average of 840: about 9 minutes for all 886. Under 2026-12-16's load it ran
  past 75 minutes.
- v0.114.0 (`ref_heads`, `only`) judges only the refs of open tickets. The
  same frontier on 0.115.0 takes 18 s with 71 git processes (`GIT_TRACE`).

So the slow read is already fixed. What is left is that nothing bounds it:
the tick's `SelfExec::run` (`crates/relais/src/cli/programme/drive.rs`) calls
`Command::output()` with no wall, so any slow probe, for whatever reason,
holds the whole round.

## Steps

1. In `crates/relais/src/cli/programme/drive.rs`, a free function
   `run_bounded(command: Command, wall: Duration) -> io::Result<Ran>` wraps
   `greenlift_core::procs::run_with_timeout` (`crates/greenlift-core/src/procs.rs`,
   read only), which kills the child's process group at the wall and
   re-applies the null stdin and own group `pass_command` already sets
   (idempotent); `PASS_ENV` survives. `Exited(c)` is code `c`, `Signalled` is
   -1 as `run` does today, `Cancelled` and `RunError` are `io::Error::other`,
   and `TimedOut` is an `io::ErrorKind::TimedOut` error `timed out after <n>
   s`, followed by the last 3 lines of stderr captured before the kill.
   `Relais` gains `fn probe(&self, args: &[String], wall: Duration) ->
   io::Result<Ran>`, defaulting to `run` so the test fakes stay as they are;
   `SelfExec::probe` is `run_bounded(pass_command(..), wall)`.
2. `PROBE_WALL = 300 s`, next to reap's `LAUNCHES_WALL` (120 s, one probe of
   a reap over many maps) with a comment on why they differ: 16 times today's
   18 s frontier at load 840, and a stuck map costs a round minutes, not an
   hour. A compile-time constant.
3. `Pass::ask` (launches, frontier, capacity) and `record_demand`'s
   `capacity --ready` use `probe` with `PROBE_WALL`. Each is a read, except
   `--ready`, whose want record is written to a temporary file and renamed, so
   a kill leaves no half record. Claim, release and launch keep `run`: they
   write, and killing one halfway leaves a claim or a session half made.
4. `Pass::ask` maps a `TimedOut` probe error to `programme <what>: timed out
   after 300 s; time it by hand: relais programme <what> <args>`, the same
   prefix its exit-code errors carry (`Pass::run` alone would drop it). The
   map's pass then fails as any probe error does today: the tick prints
   `<map>: drive failed: …` and `next: relais programme drive <slug>` on
   stderr (launchd.err), writes the failure to pass.log, counts the map as
   failed, exits non-zero at the end as today, writes nothing more to stdout,
   and goes on to the next map; the round's reap still runs. The bound is per
   probe: an `ask` timeout ends the map's pass, and `record_demand` only warns.
   It is not a bound on a whole map: up to five probes run in a pass
   (launches, frontier, two capacity reads, demand), each may run just under
   the wall, and claims, launches and the pass's own reads stay outside it.
5. Tests: `run_bounded` on `sleep 600` with a 1 s wall (asserts only the
   error kind and message, no elapsed time, so it holds at load), on `sh -c`
   that run through `pass_command` prints `$RELAIS_DRIVE_PASS` and exits 3 (a `Ran` with code 3 and
   that stdout); a pass whose fake times out the frontier probe returns an
   error naming `programme frontier` and `timed out`, and launch is never
   called; and a tick over two maps whose first map's frontier times out: the
   second map is driven, the reap step runs, the first map counts as failed,
   and stderr and pass.log hold the lines of step 4.
6. The ticket's Resolution (`docs/programmes/fleet-orchestrator/t51-…md`),
   `status = "closed"`, with a `gist:` line: the cause above, the bound, and
   the lines a stuck probe now leaves.

## Non-goals

A faster frontier (0.114.0 did it); a wall on claim, release or launch; a
configurable wall; a round-level budget or a backoff for a map that times
out every round (it pays the wall each round; `relais programme drive
<slug>` by hand has no wall); a probe orphaned when the tick itself is
signalled (so today); killing a probe's git grandchildren: each runs in its
own process group and its 30 s bound was enforced by the killed probe, so
the one in flight runs on unsupervised until it ends or writes to its closed
pipe (no fetch, so nothing waits on the network); and a deadline over the
pass's own in-process reads (`claim_target_read`, `read_parked`), whose git
calls are bounded one by one but not in sum. The 2026-12-16 stall was in
the frontier subprocess. The last two are follow-ups.

## Verification

- `cargo test -p relais` for the step 5 tests, then the repository's gates
  (`amont run` as AGENTS.md lists).
- `relais programme frontier docs/programmes/agents-many-nodes --json
  --no-fetch` from homelab: expected well under 300 s (18 s measured);
  record the time in the Resolution.
- After release: count `timed out after 300 s` in launchd.err and pass.log
  weekly; a map that times out on most rounds but finishes by hand means the
  wall is wrong, filed as a follow-up.

## Code review

- relais: backend, lang:rust, unix, architect (tui left out: no new output format)

## Implementation review

- implementation-review: approve on the final tree; fixed: a real `Pass` in the frontier, demand and two-map tests.
- backend, lang:rust: approve; fixed: `RunError` as Display, the stderr tail keeps its end, a cut pipe is named, a `holds-until:` on the cancel flag.
- unix: approve; its Ctrl-C finding was deliberate: `pass_command` already ran probes in their own group, unchanged.
- architect: approve; deliberate: the shared module for `run_bounded` waits for relais-modularise t36 (Resolution follow-up).
- Verification: 50 drive tests pass, clippy clean; frontier from homelab 18 s (under 300 s), recorded in the Resolution.

## Full reviews (reference)

Round 1 (sonnet, about 15–30 k tokens and 15–25 s each): all six
approve-with-changes. Accepted: files named per step (backend 1); per-probe
bound and per-map worst case stated (backend 2, architect 1, unix 1, tui 3);
weekly timeout count (backend 3, po 1–2); `--ready` checked to write by temp
file and rename (backend 4); input/expected checks (backend 5); no timing
assertion (backend 6, rust 3); `run_bounded` free function (rust 1); tick
test over two maps (rust 2, po 3–4, tui 4); `Ended` mapping, `PASS_ENV`
(rust 4–5, architect 4, unix 4); backoff and round budget as non-goals
(architect 2, tui 3); constants side by side (architect 3); the `programme
<what>:` prefix built in `ask` (tui 1); the command to time by hand (tui 2);
exit code and clean stdout (unix 2); stderr tail (unix 3); orphan on tick
signal (unix 5). Rejected: `po` as a code-review profile (backend 7, not a
profile); rust 6 (the wording held).

Round 2, carried into implementation:
- architect (approve): check `record_demand` runs once per pass, after the
  `ask` probes; grep counts on the `timed out after` prefix only.
- lang:rust: `ask` keeps the stderr tail after its own message, tests assert
  the fixed prefix only; the `sh -c` test is `pass_command("/bin/sh", ["-c",
  …])`; a `record_demand` timeout test (warns, no error) or drop the claim.
- po: rollback threshold, more than 1 in 20 rounds timing out on a map that
  finishes by hand; `--ready` atomicity cited (wants.rs, temp + rename).
- backend: Step 5 wording; `run_with_timeout` also kills the group after a
  normal exit, harmless since no probe backgrounds a child.
- tui: the stderr tail joined on one line (` | `, about 200 characters) so
  `drive failed:` stays one line; the hand-timing command printed with its
  real argv.
- unix: state the `record_demand` order; `Signalled` stays -1, unchanged.
- codex (gpt, high effort): rework. Applied: the bound is per probe, not
  per map (five probes can each run near the wall); the grandchildren
  non-goal corrected (their 30 s bound lived in the killed probe); a deadline
  over the in-process reads and descendant cleanup named as follow-ups.
- backend delta (approve-with-changes), carried: the Goal's first line reads
  wider than the per-probe bound; the Resolution lists the two follow-ups.

<!-- panel: repos=relais reviewers=architect,backend,lang:rust,po,tui,unix,codex body-sha=6bd26bfb0919 -->
