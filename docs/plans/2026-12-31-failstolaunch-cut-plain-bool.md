---
status: done
branch: prog/fleet-orchestrator/jolly-bale-the-failstolaunch-fake-s-cut-is-a-plain-bool
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/jolly-bale-the-failstolaunch-fake-s-cut-is-a-plain-bool
plan-id: p-01MB5XTCNJS8HE5R3SY9N97D0V
---
# FailsToLaunch cut is a bool

## Review panel

📍 relais · 1 phase · 195 words · next: Phase 1: make the field a bool. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 4 approve; 0 carried; words 195 → 195 (×1.00).
👉 **Decide:** none — approve if a test-only one-field type change is wanted.
**Changed by review:** nothing.

## Picture

```
 FailsToLaunch::failing          -> cut = false --+
 FailsToLaunch::cut_after_launch -> cut = true  --+--> launched() reads it
                                                       (never written again)
 field type: Cell<bool>  =>  bool
```

Both constructors set the flag once, so it needs no `Cell`.

## Goal

The test fake `FailsToLaunch` in the drive tests says by its type that `cut` is
fixed at construction. Test-only; nothing a user sees changes.

## Non-goals

- The `CUT` thread-local signal and the `launches` counter stay `Cell`s: both are
  written after construction.
- No change to any non-test code, and no release note.

## Code review

- relais: lang:rust (unix and tui left out: test-only, no output change)

## Behaviour

No behaviour change. The drive tests pass as before.

## Phases

- [x] Phase 1 — in `crates/greenlift/src/cli/programme/drive.rs`, make
  `FailsToLaunch::cut` a `bool`: the field, the two constructors and the read in
  `launched`.

## Verification

- Phase 1: `cargo test -p greenlift drive::`, clippy with `-D warnings` on tests
  and `cargo fmt --check` → all pass, the same test count as before → observed:
  `cargo test -p greenlift drive::` 333 passed, 0 failed, before and after the
  edit; `cargo clippy -p greenlift --all-targets -- -D warnings` finished with
  no warning; `cargo fmt --check` exit 0.

## Decision log

- 2026-12-31 — no changelog fragment, because only a test fake changes.

## Implementation review

- approve-with-changes (implementation-review, opus): plan closed and commands recorded, both fixed; 72k tokens, 18 s.
- approve (lang:rust, sonnet): no findings; 35k tokens, 8 s.

## Full reviews (reference)

- backend (sonnet): approve, no findings; 18k tokens, 15 s.
- lang:rust (sonnet): approve, no findings; 14k tokens, 15 s.
- tui (sonnet): approve, no findings; 15k tokens, 10 s.
- unix (sonnet): approve, no findings; 17k tokens, 12 s.
- codex: approve, no findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=3e03fcc61ab0 -->
