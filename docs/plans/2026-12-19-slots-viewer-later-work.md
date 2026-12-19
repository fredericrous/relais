---
status: open
branch: prog/follow-ups/f220-slots-viewer-later-work
repos: [relais]
ticket: relais:follow-ups/f220-slots-viewer-later-work
---
# Slots viewer: the three pieces Phase 1 left for later

## Review panel

- pending — approve if dropping `--json` and fixing the Windows warnings by `cfg` gates is what you want.

## Picture

```
 left over by #1145                 this ticket
 ------------------                 -----------
 1 relais slots --json      -----> dropped (no consumer, a schema to keep)
 2 11 unmapped paths        -----> features/watch-host-slots.md
 3 Windows-only warnings    -----> cfg gates + `make lint-windows` + a CI step
```

## Goal

Each of the three leftovers is done with a check, or dropped with a reason.

## Decisions

- `--json`: dropped. It was a Non-goal of Phase 1 for lack of a consumer, and none has appeared; `relais programme capacity --json` already answers the machine's question (free slots). A public JSON frame is a schema the project then keeps. It reopens when a script needs holders or the queue.
- Feature file: `features/watch-host-slots.md` names `host_slots.rs`, `slots/`, `tui/`, `stdout.rs` and `outcome.rs`, with one scenario (`cli:relais slots`) and the viewer's rules.
- Windows lint: the clippy run reported 40-odd items, not the four named, across six crates (items and imports used only by unix code or by unix-only tests). Each is gated `#[cfg(unix)]`, or `#[cfg(any(unix, test))]` where tests use it on every platform; no `allow` or `expect`. A Makefile target `lint-windows` and a step in CI's Linux lint job (mingw for bundled SQLite) keep it clean.

## Verification

- `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings` → clean (was 11 errors in the first crate alone, then more behind it).
- `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` on the host → clean.

## Code review

- relais: backend, lang:rust

## Non-goals

- The Phase 2 `orchestrator` herdr space stays in `2026-12-16-slots-viewer.md`.
