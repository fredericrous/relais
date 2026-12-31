---
status: done
branch: prog/fleet-orchestrator/shy-rocket-resolve-dir-s-origin-view-note-has-no-test-of-it
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/shy-rocket-resolve-dir-s-origin-view-note-has-no-test-of-it
plan-id: p-01MB58RNGXM30GGS5K605FT7QF
---

# Origin-view note has its test

## Review panel

👉 **Decide:** none — approve if one binary-level test settles the ticket.
📍 relais · 1 phase · 289 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve; 0 carried; words 289 → 289 (×1.00).

## Goal

When git cannot list what origin's default ref holds, `resolve_dir` prints a note and reads the files instead. A test of the built binary shows that a git error of several lines reaches that note, and that every printed line starts with `greenlift: `.

## Non-goals

- No product code changes: `resolve_dir` already prints its notes through `listed_lines`.
- The wording of git's own error is not asserted, since it differs between git versions.

## Code review

- relais: backend, lang:rust (unix, tui left out: one test, no output change)

## Picture

```
origin/main ─▶ commit ─▶ docs/programmes tree (emptied object)
                              │ git ls-tree: exit 128, "error: …\nfatal: …"
                              ▼
origin_view_noted ─▶ resolve_dir ─▶ listed_lines ─▶ greenlift: …error: …
HEAD ─▶ sibling commit, readable                    greenlift: fatal: …
```

Only origin's tree is broken, so the files are still read and `frontier` exits 0.

## Behaviour

`frontier <dir> --no-fetch` in a repository whose `origin/main` names a commit with an emptied `docs/programmes` tree object, while `HEAD` is a sibling commit with trees of its own, prints git's error on more than one stderr line. The first starts `greenlift: <repo>: git failed in <repo>: exit 128: `, the last ends `; reading the files instead`, every one starts `greenlift: `, stdout lists the tickets of the files, and the exit status is 0.

## Phases

- [x] Phase 1 — add that test beside the two `heads_every_line` tests: `crates/greenlift/tests/programme_claims.rs`

## Verification

- Phase 1: `cargo test -p greenlift --test programme_claims heads_every_line` → the three tests pass → 2026-12-31: 3 passed, again after the review fix
- Phase 1: with `say_notes` changed to print `greenlift: {note}` once per note → the new test fails on git's second line; the change is then undone → 2026-12-31: it failed on `fatal: loose object … is corrupt`, printed bare; `check.rs` restored

## Decision log

- 2026-12-31 — done by hand, not through a relais run: one test in one file and one check (agent).
- 2026-12-31 — no release note: nothing a user sees changes (agent).

## Implementation review

- implementation-review: approve, delta approve (106k 40 s, 25k 13 s).
- backend: approve (57k, 25 s).
- lang:rust: approve-with-changes, delta approve; fixed: the `rev-parse` exit status is asserted (52k 19 s, 12k 4 s).

## Full reviews (reference)

Round 1, no findings: backend approve (29k, 50 s), lang:rust approve (25k, 37 s), tui approve (55k, 36 s), unix approve (21k, 22 s). Codex: approve, no findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=f23a9a67e1e9 -->
