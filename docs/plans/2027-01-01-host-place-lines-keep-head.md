---
status: active
branch: prog/fleet-orchestrator/placid-cheese-host-place-warnings-print-unprefixed-continuatio
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/placid-cheese-host-place-warnings-print-unprefixed-continuatio
plan-id: p-01MB8R2D8GJP34CV3VXN4T4FPH
---
# Host place warnings keep their head

## Review panel
👉 **Decide:** none — programme ticket, approved with the map.
📍 relais · 1 phase · 1 release · 310 words · next: Phase 1. Panel: backend, lang:rust, tui, unix, codex.
**Changed by review:** the first Verification row states its input and expected output.
**Verdicts:** 4 approve; 0 carried; words 288 → 310 (×1.08).

## Goal
Every stderr line a ticket launch prints while it asks for a host place starts with `greenlift: `, including the later lines of a `machine.toml` parse error.

## Non-goals
No change to the warning texts, to `capacity.rs`, `slots/mod.rs` or `host_slots.rs`, or to the other lines of `launch.rs` and `relaunch.rs`.

## Code review
- relais: lang:rust, unix (tui left out: no layout or interaction change)

## Picture
```
host_slots::{slot_settings, session_headroom, host_launches}
        |  "greenlift: warning: ...\n<more lines of the error>"
        v
host_place::ask --- before: say()          -> later lines bare
                \-- after:  tell_headed()  -> every line headed
```
The warnings keep their text and now pass through the head function on the way to stderr.

## Behaviour
With a `machine.toml` that does not parse, `greenlift programme launch` run by hand starts the session as before, and every stderr line starts with `greenlift: `.

## Phases
- [ ] Phase 1: every `say` call in `crates/greenlift/src/cli/programme/host_place.rs` goes through `super::drive::tell_headed`, and the `say` import goes. Tests in `crates/greenlift/tests/programme_launch.rs`: a hand launch through the binary with `not toml [` as `machine.toml` exits 0, prints at least two warning lines, and every stderr line is headed; a source guard, as `capacity_writes_stderr_only_through_the_head_functions` does for `capacity.rs`, fails on `eprintln!`, `eprint!`, `stderr()` or `say(` in `host_place.rs`. A release note goes in `changes/host-place-lines-keep-head.md`.

## Verification
| check | expected |
|---|---|
| `cargo test -p greenlift --test programme_launch`: hand launch with `not toml [` as `machine.toml` | exit 0, at least two `greenlift: warning: ` lines, no stderr line without `greenlift: ` |
| the binary test with the settings-warning loop back on `say` | fails |
| `greengate` commit gates | pass |

## Decision log
- 2027-01-01: the `starts.lock` wait line and the no-slots lines are routed too, though already headed, so the source guard can forbid every raw `say(`.

## Full reviews (reference)
- backend (sonnet): approve-with-changes, then approve; #1 low, applied. About 49k tokens, 70 s.
- lang:rust (sonnet): approve, approve; no findings. About 50k, 49 s.
- tui (sonnet): approve, approve; no findings. About 60k, 90 s.
- unix (sonnet): approve, approve; no findings. About 49k, 49 s.
- codex: approve; no findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=079e26f39218 -->
