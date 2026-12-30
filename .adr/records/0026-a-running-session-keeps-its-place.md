---
id: ADR-0026
status: accepted
decisions:
  - key: programme.host-session-cap
    choice: one count covers the host - the live `work` claims of every programme on the node, those of ended sessions and of sessions launched into a cluster actor left out, plus one for each launched local session whose process still runs with no exit status written and that no counted claim names - against the slot cap plus a headroom (`GREENLIFT_DRIVE_SESSION_HEADROOM`, else machine.toml `[drive] session_headroom`, else 2); with no slot manager the cap is 1 with no headroom; no session starts on the host while load shuts the host slots; a slot held by a session with no claim is reported and not subtracted. `[resources] cluster_seats` bounds the actors, counted as the larger of those listed and those launched and still live
    replaces: [ADR-0025]
    reason: a claim is a lease that expires while a session waits and refreshes nothing, so counting claims alone lost a running session and the host ran above its cap
---
# 0026 — a running session keeps its host place

## Context

On 2026-12-27 a ticket session ran on after its pull request merged. Its claim had not been refreshed and was swept, so the host count, which read only claims, lost it: 6 sessions ran against a cap of 5, and `watch --all` showed 5.

## Decision

1. **Count.** A launched session takes one host place while its process lives: through its claim when a counted claim names it, else through its launch record. A record is running when it is not `cluster`, it has a pid, its `.exit` holds no status and the pid is still that process. The records are read before the claims, so a claim handed over between the two reads is not counted twice.
2. **Listing.** `relais programme watch` lists a running session that no live `work` claim names, marked `ticket closed` or `no claim`. It is only listed: no session is stopped, freed, resumed or relaunched, and no claim is refreshed.
3. **A record that does not read** is skipped by the count and by a plain `watch`, which name it. `--end-dead` and `--resume` stop on it, as before: a session read as no actor would be judged `dead` and freed.

## Consequences

- A session `watch` resumed runs under a new pid its record does not hold: only its claim counts it.
- A hung session keeps its place until a person ends its process. The `watch` row is where to look: `relais programme watch --all` names its pid, and `ps -ww -o etime,command -p <pid>` shows it.
- A record with no pid adds nothing: its claim counts it.
- `relais programme holders` still lists claims only, so `host full` points to `watch --all`.
