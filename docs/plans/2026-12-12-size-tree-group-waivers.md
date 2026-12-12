---
status: done
branch: prog/follow-ups/f88-size-tree-gate-on-untouched-files
repos: [relais]
ticket: relais:follow-ups/f88-size-tree-gate-on-untouched-files
adrs: [ADR-0089]
plan-id: p-01M9KVBH13DNMWEJMVN1TW0NSG
---
# Answer the size-tree group findings with waivers

## Review panel

👉 **Decide:** none — approve if answering the 13 group findings with dated waivers (not a gate change) is right.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** waiver reasons reworded with expiry owner; negative control, fmt, clippy and `head -n1` checks added.
**Verdicts:** round 1 four approve-with-changes; round 2 rust, tui, unix approve, backend approve-with-changes; 2 carried (pre-edit `head -n1`, negative-control wording); words 307 → 433 (×1.41, verification only); remove 0, merge 0.

## Goal

`greenspotter size --tree` (pre-push `greenspotter-size-tree`, advisory) exits 1 on
origin/main for 13 package-group findings: runner, programme, coordinator,
doctor, shared_state, adapter, install, context, hook (directory packages) and
prune, seed, reap, quiet (single-file modules). No file is over the 1000-line
ceiling (33 files, equal to the merge-base), so the ratchet is silent. The
gate reads the whole tree by design (greenspotter follow-up f06: the check and
its pack declaration stay; the repositories answer "not yet"). So it is red on
every push for main's own tree, whatever the push touches.

Decision: keep the gate whole-tree and answer each finding the way ADR-0089
says, with `// holds-until: 2027-03-31 — <reason>` on line 1 of the group's
entry file (`mod.rs`, or the module file). Not `group_lines` (it would hide
future groups) and not a gate change (the owner is greenspotter; its design
question, report only new or grown groups, is recorded in f06 as the person's
call).

## Phases

### Phase 1: waivers

- Add the one-line waiver to line 1 of `crates/relais/src/runner/mod.rs`, `programme/mod.rs`, `coordinator/mod.rs`, `doctor/mod.rs`, `shared_state/mod.rs`, `adapter/mod.rs`, `install/mod.rs`, `context/mod.rs`, `hook/mod.rs`, `prune.rs`, `seed.rs`, `reap.rs` and `quiet.rs` (all under `crates/relais/src/`); the reason names
  the relais-modularise programme (splits of the directory packages) or, for the four single files, "single-file module kept whole until relais-modularise decides whether it joins a package". The date is a placeholder for the relais-modularise review; when it passes the waiver stops holding and the gate goes red again, and the programme owner renews or splits. Line 1 of every file is a `//!` doc line today (read before the edit), so the `//` waiver goes before it, which Rust allows.

A push that adds lines to an over-limit file still fails: the ratchet (count of
files over 1000 must not rise) and `size --staged` growth (200 lines in 30 days)
are untouched and not waivable by these group waivers.

## Verification

Observed on the pushed tree:

- `greenspotter size --tree` → exit 0 (was 1 with 13 group findings); `size count --tree` → 33 over 1000, equal to the merge-base.
- Negative control (waiver deleted from `quiet.rs` in a throwaway commit) → exit 1, one finding naming the `quiet` group.
- `cargo fmt --check` and `cargo check -p relais` → exit 0 (gates; clippy deferred to CI by the busy host).
- `git diff --stat origin/main` → 13 source files +1 line each, plus the ticket file +11/−1 and the plan.
- Carried: the output does not name the waived groups (greenspotter prints nothing on a pass).

## Implementation review

- implementation-review (opus): approve-with-changes; plan status, diff-stat wording and ticket wording fixed; no code finding; drift candidate (no feature owns `shared_state`) deliberate: comment-only.

## Code review

Declared code review for relais: none — comment-only change, no logic, data or interface touched; `cargo check` covers compilation.


Your steps: none.



<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=050db9e9308a -->
