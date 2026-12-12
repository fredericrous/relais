---
status: active
branch: prog/follow-ups/f103-write-lease-import-grouping
repos: [relais]
ticket: relais:follow-ups/f103-write-lease-import-grouping
plan-id: p-01M9P2JAHW4NVJ7TNJJD0DPJT9
---
# Group the imports in write_lease.rs like its siblings

## Review panel

👉 **Decide:** none — approve if an import-only reorder of write_lease.rs to match its siblings is the whole change.
📍 relais · 1 phase · next: Phase 1 (import block, then close the ticket). Panel: backend, lang:rust, tui, unix (all sonnet).
**Changed by review:** test baseline taken from origin/main instead of a fixed 171; line 7 named as staying.
**Verdicts:** 4 approve in round 1 (2 low findings accepted); 2 approve in round 2; 0 carried; words 259 → 280 (×1.08); remove 0, merge 0.
📄 Full reviews: [2026-12-12-write-lease-import-grouping.reviews.md](2026-12-12-write-lease-import-grouping.reviews.md)

## Goal

`crates/greenlift-admission/src/admission/write_lease.rs` has its `std`
imports split across two groups, with a blank line between
`use std::time::Instant;` and `use std::collections::BTreeMap;`. The sibling
child modules (`lifecycle.rs`, `decision.rs`, `training.rs`) keep one `std`
group, sorted, then a blank line, then `use super::…`. Make `write_lease.rs`
match them.

## Approach

- Replace lines 4-6 of `write_lease.rs` (the two `std` imports and the blank
  line between them) with one sorted group:
  `use std::collections::BTreeMap;` then `use std::time::Instant;`, then the
  existing blank line (line 7, which stays) and `use super::{…};`.
- No other line changes. No behaviour change. `.0` access on `TrainingStarts`
  and `WriteLeases` stays as it is (t30 recorded it as deliberate).
- Close the ticket: its Resolution names the grouping chosen and carries a
  `gist:` line, and `status = "closed"`.
- Rollback: `git revert` of the one code commit.

## Phases

- Phase 1 — `crates/greenlift-admission/src/admission/write_lease.rs` (the
  import block) and `docs/programmes/follow-ups/f103-write-lease-import-grouping.md`
  (the Resolution and status).

## Verification

- Before: `greenlift-admission` `write_lease.rs` has two `std` groups; the
  other three siblings have one. After: `write_lease.rs` has one `std` group,
  sorted, matching them.
- `cargo fmt --all -- --check` exits 0.
- `cargo test -p greenlift-admission` reports the same pass count as a run on
  `origin/main` before the change (record that count in the PR; it was 171
  when the plan was written).
- `git diff --stat` on the code commit lists only `write_lease.rs`.

## Non-goals

- The `.0` access on `TrainingStarts` and `WriteLeases`: t30 recorded it as
  deliberate.
- Any other module, any other import, any rustfmt configuration change.

## Code review

- relais: lang:rust (backend, unix, tui left out: an import reorder changes no behaviour or output)

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=23f1eb84ca2d -->
