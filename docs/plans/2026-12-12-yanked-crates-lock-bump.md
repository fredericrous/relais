---
status: done
plan-id: p-01M9NS5T9W5MPNA5RBYK3XGWZZ
branch: prog/follow-ups/f94-yanked-crates-lock-bump
repos: [relais]
ticket: relais:follow-ups/f94-yanked-crates-lock-bump
---
# Bump four yanked crates in Cargo.lock

## Review panel

👉 **Decide:** none — approve if a lock-only bump of four patch releases is the whole change.
📍 relais · 1 phase · next: `cargo update` and close the ticket. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** Verification names before/after audit, diff scope and tests; rollback and expected versions added.
**Verdicts:** 4 approve-with-changes in round 1, 2 in round 2; 4 carried (`--precise`, expected-not-required versions, unrelated-advisory note, grep check); words 99 → 168.

## Goal

`cargo audit` warns on four yanked crates: serde, serde_core, serde_derive
1.0.229 and pin-project-lite 0.2.17. Bump them to the next non-yanked release.

## Approach

- `cargo update -p serde -p serde_core -p serde_derive -p pin-project-lite`
  (the `name@version` form if a spec is ambiguous). Expected: serde,
  serde_core and serde_derive 1.0.230, pin-project-lite 0.2.19.
  Only `Cargo.lock` changes; no manifest edit.
- Rollback: `git revert` of the one lockfile commit.
- Close the ticket with its Resolution.

## Phases

- Phase 1 — `Cargo.lock` and
  `docs/programmes/follow-ups/f94-yanked-crates-lock-bump.md`: the bump and
  the ticket's closure.

## Verification

- Before: `cargo audit` lists 4 yanked warnings. After: `cargo audit --deny warnings` exits 0 and prints none.
- `git diff --stat` lists only `Cargo.lock` and the ticket file, and the lock diff touches only the four crates.
- `cargo check --workspace --locked` and `cargo test --workspace --locked` pass.

## Code review

- relais: backend, lang:rust (unix, tui left out: no output change)

## Verification record

- `cargo audit --deny warnings` before: 4 yanked warnings; after: exit 0.
- `cargo update` printed four `Updating` lines: serde, serde_core, serde_derive 1.0.229 → 1.0.230, pin-project-lite 0.2.17 → 0.2.19; `git diff --stat` lists only `Cargo.lock` and the ticket.
- `cargo check --workspace --locked`: exit 0.
- `cargo test --workspace --locked`: stopped by the 10 min limit; the crates that finished (7 result lines) passed, none failed. The pre-push gate (`amont land`) runs the full workspace tests on this tree; the land is the check for the rest.
- `git diff --text -U0 Cargo.lock`: 16 changed version and checksum lines (4 crates × version and checksum, old and new), no other crate.

## Implementation review

- implementation-review: approve-with-changes; test-run gap recorded above (land runs the rest), Resolution wording fixed. Drift: `Cargo.lock` unmapped, advisory.
- code-review backend: approve; the binary lock diff checked with `--text`. lang:rust: approve; no findings.

## Non-goals

No manifest or code change.

## Full reviews (reference)

Round 1: backend, lang:rust, tui, unix all approve-with-changes (verification, version pin, diff scope). Round 2: backend and lang:rust approve-with-changes; `--precise` and a `name =` grep carried as not needed (`cargo update` already resolved the versions; `name =` lines are diff context).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=71a50d041d58 -->
