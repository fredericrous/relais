---
status: approved
branch: prog/follow-ups/f162-hand-driver-backs-off-tick-maps
repos: [relais]
ticket: relais:follow-ups/f162-hand-driver-backs-off-tick-maps
---
# A hand driver cannot claim or launch on a map the tick drives

## Picture

```
tick pass  -- sets RELAIS_DRIVE_PASS=1 --> claim / launch  -> proceed
hand drive -- same pass code ------------> claim / launch  -> proceed (lock-serialised)
hand session, approved|standing map -----> claim / launch  -> exit 8, nothing written
ticket session refreshing its own claim -> claim           -> proceed
legacy / paused map                     -----------------> as today
```

## Phases

### Phase 1: the refusal

- `relais::programme::drive::PASS_ENV` (`RELAIS_DRIVE_PASS=1`) is set by `SelfExec::run`, the one place a pass runs its own `claim` and `launch`. Chosen over the drive lock because a child sees that lock busy whoever calls (a hand `claim` during a tick pass reads the same), so it cannot prove who is calling; an environment variable the pass sets can. It can be forged by a person; this enforces the practice, it is not a security boundary.
- `claim` refuses (exit 8, no claim) on an `approved` or `standing` map when the variable is unset, unless the session holds a live work claim on that ticket (a ticket session's refresh, as the pause path allows). `launch` refuses the same way before the claim moves. The line names the tick, says nothing was claimed or started, and names `pause` and `relais programme drive`. Legacy maps, paused maps (their own refusal first) and `proposed` maps (their own refusal) are unchanged.
- Tickets a hand driver already launched keep running: their sessions refresh their own live claims, and `launches` and `watch` do not call `claim` or `launch`.

### Phase 2: tests

- `programme_claims`: refused hand claim on approved and standing writes nothing; legacy still claims; the pass's own claim and a ticket session's refresh pass. `programme_launch`: a hand launch starts nothing and leaves the driver's claim; the pass's launch starts.
- ADR-0092's "holds by practice" line is amended in decisions through a follow-up ticket (this repository holds the decision records read-only from here).

## Goal
On a map the tick drives, only a drive pass claims or launches; a hand session backs off.
