+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A paused programme starts no session

## Question

`relais programme launch` does not read the `pause` key, so a driver that
claimed a ticket before the pause can still start its session. Should
`launch` refuse on a paused map?

Recommendation: yes, with the same exit and `is paused:` line as `claim`. A
pause stops new work; running sessions are left alone.

## Look at

`relais programme launch`, the `pause` resolver (t13),
`t29-paused-map-claim-refresh.md` § Resolution.

## Answer looks like

On a paused map `launch` starts nothing and says why, with a test, and the
claim is not left held by a session that never started; or the Resolution
says why a launch should pass.

## Resolution

gist: on a paused map `relais programme launch` starts nothing and exits 8 with `claim`'s `is paused:` line, releasing the driver's own claim on the ticket; a claim a running session holds is left alone.

- Plan: `docs/plans/2026-12-09-launch-reads-the-pause.md`, reviewed by the panel (backend, rust, tui, unix, two rounds and a delta) and Codex.
- `launch` reads the pause after the open-ticket check (a closed ticket stays a usage error, exit 2) and before the kill switch, so a paused map with the orchestrator stopped exits 8, not 3. Stderr's first line is the one `claim` prints on the same map; the second is `relais: <repo> <slug> <id>: nothing started`, with `; released the claim of <driver>` only when the release happened, and `; do not retry until the pause lifts`. No launch record is written and the launcher is not run.
- The release goes through `release_claim`, which deletes only a claim the named driver's session id holds; a failed release is one warning line and the claim ends at its 8 h hold. The tick's drive pass already skips a paused map and releases after any failed launch; its second release finds no claim and exits 0.
- Tests: six new cases in `crates/relais/tests/programme_launch.rs` (driver's claim released, another session's claim kept, no claim, closed ticket, pause over a stopped orchestrator, lifted pause launches).
- Docs: the SPEC pause sentence names `launch`; the SPEC kill-switch sentence names the pause's precedence; the skill's by-hand `claim` then `launch` bullet says both exit 8 on a paused map; a `changes/` fragment.
