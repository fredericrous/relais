---
status: done
branch: prog/fleet-orchestrator/azure-bottle-capacity-skips-the-checkouts-the-drive-pass-coul
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/azure-bottle-capacity-skips-the-checkouts-the-drive-pass-coul
plan-id: p-01MB34ZG1JRMH98KZCP7FNCFK1
---
# Prove capacity is told the unread origins

## Review panel
📍 relais · 1 phase · 551 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve; 0 carried; words 512 → 551 (×1.08).
👉 **Decide:** none: a programme ticket, landing on the map's approval. Codex: approve.
**Changed by review:** a mutation on `capacity` alone; the pass mark and a `capacity` line are required.

## Picture

```
drive pass ── h1 h2 h3 hang ──> env: ORIGIN_TIMED_OUT, ORIGIN_NOT_READ
  └─> capacity ──> git (the fake one)
                    ├─ told.log     told to capacity: h1 h2 h3 (new)
                    └─ get-url.log  asked by capacity: none
```

The fake git records both halves, so a drive test sees a lost list and a stray read.

## Goal
`capacity` run by a drive pass is proven to be told the checkouts the pass
could not read, and to ask none of them for its origin. Today the drive test
shows only that it asked nothing, which holds even when it is told nothing.

## Non-goals
- No change to `capacity`, the drive or the gate: tests only, no release note.
- No origin read added to `capacity` so that it has one to skip.

## Code review
- relais: backend, lang:rust (unix, tui left out: tests only, no command, output or signal changes)

## Behaviour
- The ticket asks for a test in which `capacity` would read an unread origin.
  No such input exists. `capacity` resolves its map, its claim key, the claims
  and the slots, and none of these resolves a repository name. Probe: a map
  with `repos = ["beta"]`, where only an origin names `beta`, beside three hung
  checkouts: `capacity` exits 0 and asks no origin; `check` on the same map
  asks them and times out. In a drive the same map fails the pass before any
  `capacity` runs.
- So the test pins the two halves that can be seen in a real drive over hung
  checkouts: at least one git is logged from `capacity`, and every one carries
  `GREENLIFT_DRIVE_PASS=1` (without it `capacity` ignores the list) and `h1`,
  `h2` and `h3` in `GREENLIFT_ORIGIN_TIMED_OUT` or
  `GREENLIFT_ORIGIN_NOT_READ`; and each hung checkout is asked once, by
  `programme drive`. Both lists are split into paths and compared whole.
- That `capacity` honours the list is proven once, by mutation (Verification),
  and not by a lasting test. A later change that makes `capacity` start a
  `git remote get-url origin` in an unread checkout fails the drive test.

## Phases
- [x] Phase 1 — the fake git logs what its caller was told, and the shared
  drive test asserts it for `capacity`; ticket Resolution:
  `crates/greenlift/tests/programme_drive.rs`,
  `docs/programmes/fleet-orchestrator/azure-bottle-capacity-skips-the-checkouts-the-drive-pass-coul.md`

## Decision log
- 2026-12-30 — Extend `a_passs_children_ask_no_hung_checkout_again` rather than
  add a third drive test: each one waits out a real 30 s wall.
  decided-by: agent (ADR-0080).
- 2026-12-30 — Keep `inherit_unread` in `capacity`: it is one line and guards
  an origin read added later. decided-by: agent (ADR-0080).

## Verification
`cargo test -p greenlift --test programme_drive -- hung_plain whose_origin_it
hung_checkouts_cost`, on the branch and under three temporary mutations of
the product code, each reverted:
- Phase 1: no mutation → 3 passed.
- M1, only `capacity` loses the list (`SelfExec::probe` and
  `probe_all`, which run it, build with `pass_command`) → with the test as on
  main, 3 passed; with this change, the two children tests fail on what
  `capacity` was told.
- M2, `capacity` reads each sibling checkout's origin through its gate, and its
  `inherit_unread` call is removed → the children tests fail, a hung checkout
  asked by `programme capacity`.
- M3, the same read with `inherit_unread` kept → 3 passed: `capacity` honours
  the list.
- Clippy on the test target, `-D warnings`.

Observed, 2026-12-30:
- No mutation, on the branch rebased over 30bcf0b7c8 → 3 passed (71 s).
- M1 → the two children tests fail with `capacity not told`; with the test as
  on main, 3 passed.
- M2 → the children tests fail, `h2` asked by `programme capacity`; the dry-run
  wall test fails too.
- M3 → 3 passed. Every mutation is reverted: the diff touches no product code.
- `cargo clippy -p greenlift --test programme_drive -- -D warnings` → exit 0.

## Implementation review
implementation-review: approve-with-changes, then Delta the same; plan closed, clippy recorded, one claim narrowed here (106301 tokens, 48 s; 36089, 15 s).
backend: approve-with-changes, then Delta approve; gist narrowed to what the fake git sees (61965, 27 s; 20206, 14 s).
lang:rust: approve, Delta approve (48898, 20 s; 11577, 4 s).

## Full reviews (reference)

Round 1: backend and lang:rust approve-with-changes (41620 tokens, 58 s; 47273,
57 s), tui and unix approve (30989, 22 s; 34098, 28 s). backend 1 and lang:rust
1: a mutation must take the list from `capacity` alone; backend 2, lang:rust 2
and unix 1: require a `capacity` line, the pass mark and split paths. All
applied. Round 2: backend, lang:rust, tui and unix approve. Codex: approve, no
finding.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=9e4d481f0868 -->
