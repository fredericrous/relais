---
status: done
branch: prog/fleet-orchestrator/t30-launch-reads-the-pause
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t30-launch-reads-the-pause
plan-id: p-01M9C0KHMZHAHSC8Q7BBSCFTCA
---
# A paused programme starts no session

## Review panel
👉 **Decide:** none — approve if releasing the driver's own claim and exiting 8 on a paused map is the bet.
📍 relais · 1 phase · next: Phase 1, launch reads the pause. Panel: backend, rust, tui, unix (sonnet); Codex (gpt-6-astra).
**Changed by review:** paused line printed before the release; skill edit moved to the tick-era Drive section; SPEC kill-switch precedence stated.
**Verdicts:** round 1 four approve-with-changes; round 2 two approve, two approve-with-changes; Codex approve-with-changes; 7 carried; words 919 → 1188 (×1.29); merge 1.
📄 Full reviews: [2026-12-09-launch-reads-the-pause.reviews.md](2026-12-09-launch-reads-the-pause.reviews.md)

## Picture
```
relais programme launch <slug> <id> on a paused map
  driver holds the work claim    -> release it, start nothing, exit 8
  another session holds it       -> leave it, start nothing, exit 8
  no claim                       -> start nothing, exit 8
unpaused map                     -> unchanged
```
The picture shows the one rule this plan adds: `launch` reads the pause before
it moves a claim, and only the driver's own claim is released.

## Goal
`relais programme launch` does not read the map's `pause` key, so a driver
that claimed a ticket before the pause can still start its session. After
this change, `launch` on a paused map starts nothing, prints the same
`<slug> is paused: <reason> (until <until>)` line as `claim`, and exits 8 as
`claim` does. The driver's own `work` claim on the ticket is released, so no
claim is left held for a session that never started. A session already
running on the ticket keeps its claim: a pause stops new work only.

## Non-goals
- `claim`, `watch`, `frontier`, `next` and the pause resolver
  (`programme/pause.rs`): unchanged.
- A map whose status refuses (proposed, abandoned, invalid): `launch` does
  not read the status here; `claim` already refuses those.
- The tick's drive pass (`cli/programme/drive.rs`): it already skips a
  paused map before any claim, and releases the claim of any launch that
  does not exit 0; no edit. That release finds the claim already gone and
  exits 0, so the double release is harmless.
- The kill switch (t23): without a held pause, its exit 3 and kept claim
  stay as they are. When both hold, the pause takes precedence, and the SPEC
  kill-switch paragraph says so.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour
- Every paused case: exit 8, stdout empty, stderr's first line the
  `p is paused: …` line (printed before `release_claim` runs, so a release
  warning never displaces it; the drive pass reports only the first line), then
  `relais: <repo> <slug> <id>: nothing started`, then
  `; released the claim of <full driver id>` only when `release_claim`
  returned `true`, then `; do not retry until the pause lifts`. A release failure's warning sits between the two lines. No launch record is written and the
  launcher is not run.
- The driver holds the ticket's `work` claim: it is released (the appended
  clause shows).
- Another session holds the ticket (a running ticket session): its claim is
  unchanged; no `released` clause.
- No claim: no `released` clause.
- A paused map, a ticket that is not open: the existing usage error (exit 2)
  comes first, as for an unpaused map.
- A paused map with the orchestrator stopped: the pause comes first (exit 8,
  claim released). The pause is the map's own state and is read already; a
  released claim is the cleaner end state on a map that will not run.
- An unpaused map, or a pause that lifted (`until` in the past): unchanged.
- SIGINT or SIGTERM before the release: no launch record exists yet (the pause check runs before it is written); the claim ends at its 8 h hold or at the drive pass's `programme release`.
- A release that fails (lock busy, I/O): a `relais: warning: could not
  release the claim …` line (the existing `release_claim` behaviour), still
  exit 8; the claim then ends at its 8 h hold.

## Phases
- [x] Phase 1 — `launch_command` destructures `Loaded.paused` and, after the open-ticket
  check and before the kill switch (and before `state`/`store` move into `Target`), calls a helper that releases the driver's own claim through
  `release_claim`, prints `paused_line`, returns `CliOutcome::NeedsDecision`;
  tests in `crates/relais/tests/programme_launch.rs`; the SPEC pause sentence
  and the kill-switch paragraph, and the skill's "Drive a programme"
  section name exit 8:
  `crates/relais/src/cli/programme/launch.rs`,
  `crates/relais/tests/programme_launch.rs`, `docs/SPEC.md`,
  `claude-plugin/skills/programme/SKILL.md`, a `changes/` fragment, and the ticket's Resolution in
  `docs/programmes/fleet-orchestrator/t30-launch-reads-the-pause.md`; one commit

## Decision log
- 2026-12-09 — release the driver's claim rather than keep it (unlike the
  kill switch's exit 3): the ticket asks that no claim be left held by a
  session that never started, and on a paused map the claim can only be
  refreshed, never used, so keeping it only counts against capacity until
  `watch` or its 8 h hold frees it. `release_claim` releases only a claim
  the driver's session id holds (any kind: it matches on session id alone, store.rs:815), so a running session's claim is never touched.
- 2026-12-09 — exit 8 (`NeedsDecision`), the code `claim` uses for a held
  pause, so a caller reads both commands the same way; `launch` used 0 to 4
  until now, and 8 is free there.

## Verification
- Phase 1: `cargo test -p relais --test programme_launch`:
  - the fixture map gets an approved front matter block (`status =
    "approved"`, `approved = "2026-12-03"`) before the claim, so the claim
    exits 0; then the working-tree `map.md` gets the same block plus `pause =
    { reason = "laptop saturated", until = "2999-01-01" }` (the
    `PAUSED_UNTIL_2999` block of `programme_claims.rs`; with no origin the
    claim and launch read the working tree, as those tests do);
  - the driver claims t2, the map is paused, `launch` exits 8, stdout empty,
    stderr starts `p is paused: laptop saturated (until 2999-01-01)` and holds
    `nothing started; released the claim of sess-driver; do not retry`; the fake launcher did
    not run (it writes a marker file; the lifted-pause case asserts the marker exists); stderr holds no ANSI escape; `programme session` for the driver names no ticket; no file
    under the launches directory;
  - another session holds t2 on the paused map: exit 8, `nothing started`,
    no `released`, its claim still names t2, the fake did not run;
  - no claim on the paused map: exit 8, `nothing started`, no `released`;
  - on every paused case stdout is empty and stderr's first line equals the line `claim` prints on the same map, byte for byte (the drive pass reads only the first stderr line);
  - a lifted pause (`until = "2000-01-01"`): the launch runs as before (exit
    0, the fake ran);
  - paused map, ticket not open: exit 2 (usage error), no `is paused` line;
  - paused map with the kill switch set: exit 8 (not 3), `released the claim of` shows, the fake did not run.
  - (added at the implementation review) the programme lock held: three
    stderr lines, the pause line first, `relais: warning: could not release
    the claim of sess-driver` second, no `released` on the third, the driver
    still holds t2.
  → observed: `cargo test -p relais --test programme_launch` 17 passed, 0
  failed on `a74cf3be0`, the seven pause cases among them
  (`a_paused_map_starts_nothing_and_releases_the_drivers_claim`,
  `a_paused_map_leaves_another_sessions_claim_alone`,
  `a_paused_map_with_no_claim_starts_nothing`,
  `a_paused_map_still_refuses_a_closed_ticket_as_usage`,
  `a_pause_wins_over_a_stopped_orchestrator`,
  `a_failed_release_keeps_the_pause_line_first_and_says_nothing_released`,
  `a_lifted_pause_launches_as_before`); 16 passed on `494d9264c` before the
  failed-release case was added.
- The SPEC pause sentence names `launch` beside `claim`. The skill's
  "Drive a programme" section (the tick drives; there is no driver-session
  exit list any more) says, in its by-hand `claim` then `launch` bullet, that
  `launch` on a held pause exits 8, starts nothing and releases the claim of
  the driver it names when that driver holds it; launch again once the pause
  lifts. → observed: SPEC's pause sentence names `launch` (exit 8, the same
  line) and its kill-switch sentence says a held pause is read first; the
  skill's bullet naming `relais programme claim` then `launch` says both exit
  8 on a paused map.
- Phase 1: `cargo clippy -p relais --all-targets -- -D warnings` and
  `cargo test -p relais` pass. → observed: the pre-commit gate of
  `494d9264c` and of `a74cf3be0` (cargo fmt, clippy, cargo test: 32 checks)
  passed; the first try of `494d9264c` failed on cargo fmt alone, fixed by
  `cargo fmt -p relais`.
- Piloted: the built binary on a scratch repository: approve the map, `programme claim` t2 as the driver, add `pause = { reason, until = "2999-01-01" }`, run `programme launch`. Expect exit 8, empty stdout, stderr `… is paused: … (until 2999-01-01)` then `nothing started; released the claim of <driver>`, and `programme session` naming no ticket. → observed: claim exit 0;
  launch exit 8; stderr `p is paused: pilot (until 2999-01-01)` then
  `relais: repo p t2: nothing started; released the claim of pilot-driver; do
  not retry until the pause lifts`; `programme session` printed
  `{"programme":null,"reason":"none"}`; no launches directory.
- Phase 1: `relais programme check docs/programmes/fleet-orchestrator` exits 0.
  → observed: exit 0 in the worktree with the Resolution written.

## Outcome
Done in one PR. `launch` refuses a paused map with exit 8, `claim`'s pause
line first, and releases the driver's own claim; the feature's Rules name it.

## Implementation review
- implementation-review (opus): round 1 approve-with-changes; stop assertion and feature Rule fixed; Phase tick and observed rows fixed here; delta approve-with-changes, closing items only.
- backend (sonnet): approve-with-changes, failed-release test added; claim kind kept deliberate: matches the failed-launch path; delta approve.
- lang:rust (sonnet): approve; unix (sonnet): approve; both carried by ancestry to `a74cf3be0`.
- tui (sonnet): approve-with-changes; deliberate: line 2 keeps fact then instruction, line 1 carries the reason; delta approve.
- About 330k tokens and 4 min of review across both rounds.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix,codex body-sha=37c684e5b1f1 -->
