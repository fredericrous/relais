---
status: done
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
- [x] Phase 1: every `say` call in `crates/greenlift/src/cli/programme/host_place.rs` goes through `super::drive::tell_headed`, and the `say` import goes. Tests in `crates/greenlift/tests/programme_launch.rs`: a hand launch through the binary with `not toml [` as `machine.toml` exits 0, prints at least two warning lines, and every stderr line is headed; a source guard, as `capacity_writes_stderr_only_through_the_head_functions` does for `capacity.rs`, fails on `eprintln!`, `eprint!`, `stderr()` or `say(` in `host_place.rs`. A release note goes in `changes/host-place-lines-keep-head.md`.

## Verification
| check | expected | actual |
|---|---|---|
| `cargo test -p greenlift --test programme_launch`: hand launch with `not toml [` as `machine.toml` | exit 0, at least two `greenlift: warning: ` lines, no stderr line without `greenlift: ` | before the fix: failed at the per-line assertion on the bare TOML error lines. After: passed (exit 0 asserted, two or more warning lines, no unheaded line), with `--test programme_relaunch` |
| the binary test with the settings-warning loop back on `say` | fails | exit 101: `every_line_a_hand_launch_says_about_a_bad_machine_toml_is_headed` FAILED at the per-line assertion |
| `greengate` commit gates | pass | `greengate commit`: 32 checks passed; `pre-commit-cargo-test` skipped by mode rnd |

## Decision log
- 2027-01-01: the `starts.lock` wait line and the no-slots lines are routed too, though already headed, so the source guard can forbid every raw `say(`.
- 2027-01-01: `features/work-programme-tickets.md` gained one sentence on the host place lines, because the review found the headed-lines rule named `capacity` and the drive only.
- 2027-01-01: `relaunch` has no binary test of its own: it calls the same `host_place::ask` (deliberate).
- 2027-01-01: control characters that a `machine.toml` error quotes are still unescaped, as before this change; left for a follow-up.

## Implementation review
- implementation-review (opus): approve-with-changes, delta approve-with-changes; plan record and feature rule fixed. 99k+33k, 56 s.
- lang:rust (sonnet): approve; no findings. 59k, 30 s.
- unix (sonnet): approve; no findings; `relaunch` test and unescaped controls noted above. 57k, 20 s.

## Full reviews (reference)
- backend (sonnet): approve-with-changes, then approve; #1 low, applied. About 49k tokens, 70 s.
- lang:rust (sonnet): approve, approve; no findings. About 50k, 49 s.
- tui (sonnet): approve, approve; no findings. About 60k, 90 s.
- unix (sonnet): approve, approve; no findings. About 49k, 49 s.
- codex: approve; no findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=079e26f39218 -->
