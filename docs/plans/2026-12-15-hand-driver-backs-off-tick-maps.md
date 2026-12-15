---
status: approved
branch: prog/follow-ups/f162-hand-driver-backs-off-tick-maps
repos: [relais]
ticket: relais:follow-ups/f162-hand-driver-backs-off-tick-maps
plan-id: p-01M9VNF4JJY407T5VDF8D3YSAP
---
# A hand driver cannot claim or launch on a map the tick drives

## Review panel

Round 1: six seats; the env-leak finding (all of them) is fixed: `with_environment` in `crates/relais/src/programme/launch/claude_code.rs` removes `RELAIS_DRIVE_PASS` from the launched session, with a unit test.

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

- Files: `crates/relais/src/programme/launch/claude_code.rs`, `crates/relais/src/programme/drive.rs`, `crates/relais/src/cli/programme/drive.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/programme/launch.rs`.
- `relais::programme::drive::PASS_ENV` (`RELAIS_DRIVE_PASS=1`) is set by `SelfExec::run`, the one place a pass runs its own `claim` and `launch`. Chosen over the drive lock because a child sees that lock busy whoever calls (a hand `claim` during a tick pass reads the same), so it cannot prove who is calling; an environment variable the pass sets can. It can be forged by a person; this enforces the practice, it is not a security boundary.
- `claim` refuses (exit 8, no claim) on an `approved` or `standing` map when the variable is unset, unless the calling session's own id holds a live work claim on that same ticket (a ticket session's refresh, as the pause path allows; it never prompts). The value must be exactly `1`. `launch` refuses the same way before the claim moves. The refusal is stderr only, three lines (the ticket line names the ticket; the others stay under 80 columns): `relais: refused: <repo> <slug> <id>: <slug> is driven by the tick`, `nothing claimed, nothing started`, and `next: set `pause` in map.md to drive by hand` (no pause command exists). Legacy maps, paused maps (their own refusal first) and `proposed` maps (their own refusal) are unchanged.
- `with_environment` and the resume path remove `RELAIS_DRIVE_PASS` from the launched session, so a ticket session never inherits the pass's proof (unit test).
- A hand `drive` runs the unchanged pass through `SelfExec`, so it proceeds.
- Tickets a hand driver already launched keep running: their sessions refresh their own live claims, and `launches` and `watch` do not call `claim` or `launch`.

### Phase 2: tests

- Files: `crates/relais/tests/programme_claims.rs`, `crates/relais/tests/programme_launch.rs`.
- `programme_claims`: refused hand claim on approved and standing writes nothing; legacy still claims; the pass's own claim and a ticket session's refresh pass. `programme_launch`: a hand launch starts nothing and leaves the driver's claim; the pass's launch starts.
- ADR-0092's "holds by practice" line is amended in decisions through a follow-up ticket (this repository holds the decision records read-only from here).

## Verification
- Hand `claim` on an approved map, `RELAIS_DRIVE_PASS` unset: exit 8, no claim file, stderr 3 lines, the last two under 80 columns.
- With `RELAIS_DRIVE_PASS=1`: exit 0, claim written.
- Hand `launch`: nothing started, the driver's claim unchanged.
- Launched session environment: `RELAIS_DRIVE_PASS` absent (unit test).

## Goal
On a map the tick drives, only a drive pass claims or launches; a hand session backs off.

## Non-goals
No change to `drive`, `launches` or `watch`; no forgery protection; refusals are not logged (stderr only).

## Code review
- relais: backend, lang:rust, unix

<!-- panel: repos=relais -->
