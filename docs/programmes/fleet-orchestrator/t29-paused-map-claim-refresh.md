+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A pause does not cut off a session already on its ticket

## Question

The `pause` key refuses a claim, and that includes the refresh a session
makes at each commit on a ticket it already holds. The prose pauses it
replaced stopped new starts only. Should a refresh of a live claim by its
own holder pass on a paused map?

Recommendation: yes. A pause stops new work; a session already running
finishes its ticket and keeps its claim.

## Look at

The `pause` resolver (t13) and `relais programme claim`;
`t16-move-the-follow-ups-pauses.md` § Resolution.

## Answer looks like

On a paused map the holder's refresh exits 0 and every other claim is still
refused, with a test for each, or the Resolution says why the refusal stays.

## Resolution

gist: on a paused map, `relais programme claim` refreshes and exits 0 for the session's own live `work` claim on the ticket; every other claim stays refused with exit 8 and the `is paused:` line, `--steal` included.

- Plan: `docs/plans/2026-12-08-programme-pause-claim-refresh.md`, reviewed by the panel (backend, rust, tui, unix, two rounds) and Codex. The holder check is a separate `Kind::Work` match on `claims_of`, not `holds_own_claim`: that function also matches a `handoff` and decides whether the board is asked. A session whose end was recorded (an `ended/<session>` tombstone) gets no refresh, since `claims_of` ignores its work claims.
- Tests: seven new cases in `crates/relais/tests/programme_claims.rs`: the holder's refresh (backdated, then moved, stdout empty, the existing refresh line); another session with and without `--steal`, and the holder's claim of another ticket, each refused with the claim files unchanged; a held `handoff` (refused, not taken over); a claim older than `WORK_HOLD_SECS`; an ended session's tombstone; a held ticket closed since (the usage error, exit 2); an abandoned map (its status refusal); a claim held in another programme does not pass a paused map.
- Docs: the exit-8 sentences in `docs/SPEC.md` and the programme skill name the holder's exception; the SPEC sentence on an unapproved map's exit 8 names the pause too (a pause lifts).
- Accepted window: the holder check reads the claims without the lock. A release between the check and the write creates the claim anew on the paused map; a steal by another session in that window makes the holder's plain refresh refuse and write nothing. Only a holder's `--steal` already in flight in that window takes the claim back; a later `--steal` is refused while the pause holds, because the claim then names the other session.
- Follow-up: `relais programme launch` does not read the pause, so a driver that claimed before the pause can still start a session. Not changed here.
