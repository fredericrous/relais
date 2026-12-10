---
status: done
branch: prog/follow-ups/f56-retired-aval-key-variants
repos: [relais]
adrs: []
ticket: relais:follow-ups/f56-retired-aval-key-variants
plan-id: p-01M9FZ6JT2MAEFH4SW7E70P7D3
---
# Split the retired aval key error

## Review panel
👉 **Decide:** none — approve if two unit variants, messages unchanged, and leaving `tooling.rs` to f55 close the ticket.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit.
**Changed by review:** the vague CLI check became a grep; both doc comments named; Resolution names f55 as carrier.
**Verdicts:** round 1 4 approve-with-changes; round 2 4 approve; 0 carried; words 388 → 444 (×1.14); remove 0, merge 0.
📄 Full reviews: [2026-12-10-split-retired-aval-key-error.reviews.md](2026-12-10-split-retired-aval-key-error.reviews.md)

## Picture
```
before:  RetiredAvalIntegrationKey { greentopo_also_set: bool }
                 |  false                    |  true
after:   RetiredAvalIntegrationKey     RetiredAvalKeyBesideGreentopo
         "rename the key aval to        "greentopo is already set:
          greentopo ..."                 remove the aval line"
```
The one variant with a flag becomes two unit variants; each keeps its
message.

## Goal
f56 (t22 review, lang:rust, 2026-11-27) asks for two changes in
`greenlift-policy`:

- `PolicyError::RetiredAvalIntegrationKey { greentopo_also_set: bool }`
  becomes two unit variants, `RetiredAvalIntegrationKey` (the `aval` key
  alone) and `RetiredAvalKeyBesideGreentopo` (both keys set). Each keeps
  its message word for word. `retired_topo_key` returns the error to raise
  instead of an `Option<bool>`.
- `probe_integrations_in` drops `.is_none().then(..).flatten()`. The
  f55 branch (`prog/follow-ups/f55-doctor-dangling-bin-wording`, in
  flight) already replaces that expression with `found_in_any_form`, so
  this plan leaves `tooling.rs` to f55 instead of editing the same lines.

The ticket's second half, renaming the internal `AvalCli`, `AvalVerdict`,
`aval_resolve*` and `run_aval` to greentopo names, is already done on
`origin/main`: none of those names is left under `crates/`. This plan
records that and renames nothing.

## Non-goals
- No message, behaviour or public path changes beyond the enum shape.
  `PolicyError` has no caller outside `policy/mod.rs` that matches the
  variant (checked with grep).
- The `aval` key stays refused in every TOML spelling, as today.
- `crates/greenlift-policy/src/tooling.rs` is not touched (f55 owns it).

## Code review
- relais: lang:rust (backend unix tui left out: one error enum and its test)

## Phases
- [x] Phase 1 — `crates/greenlift-policy/src/policy/mod.rs`: the two
  variants (each with its own one-line doc), their `Display` arms,
  `retired_topo_key` returning `Option<PolicyError>` (its doc comment
  rewritten from "holding whether `greentopo` is set" to "the error to
  raise"), and the test asserting the both-keys variant by
  value. Then the ticket's Resolution in
  `docs/programmes/follow-ups/f56-retired-aval-key-variants.md`. No
  `changes/` fragment: nothing a user sees changes.

## Verification
- `cargo test -p greenlift-policy` → green, with
  `the_retired_aval_key_is_refused_by_name_in_every_spelling` asserting
  both variants by value and both messages unchanged.
- `grep -rn 'greentopo_also_set' crates/` → no match (the flag is gone;
  `from_toml_str`, the only place the error is built, now returns the unit
  variants, and the test above checks both messages word for word).
- `grep -rnE 'AvalCli|AvalVerdict|aval_resolve|run_aval' crates/` → no
  match.
- `cargo clippy -p greenlift-policy --all-targets -- -D warnings` → exit 0.
- The ticket's Resolution names f55 as the carrier of the
  `then().flatten()` half, so a stalled f55 is seen when it is read.

## Decision log
- 2026-12-10 — `tooling.rs` is left to f55, because its branch already
  removes the `then().flatten()` and a second edit would only conflict.
- 2026-12-10 — the renames the ticket defers are found done on main, so
  this plan does only the split, because nothing is left to rename.

## Outcome
Observed (input → expected → actual), on 75377c140:
- `cargo test -p greenlift-policy --lib retired_aval` → the named test
  passes → `the_retired_aval_key_is_refused_by_name_in_every_spelling ...
  ok`, 1 passed, 0 failed; both variants compared by value, both messages
  unchanged.
- `grep -rn 'greentopo_also_set' crates/` → no match → exit 1, no output.
- `grep -rnE 'AvalCli|AvalVerdict|aval_resolve|run_aval' crates/` → no
  match → no match (the renames had already landed).
- `cargo clippy -p greenlift-policy --all-targets -- -D warnings` → exit
  0 → exit 0.
- The ticket's Resolution names f55 as the carrier of the
  `then().flatten()` half → written.
- The pre-commit gate: 28 checks passed. clippy and cargo test were deferred
  (host busy) and run at the push gate and on CI. The size warning on
  `policy/mod.rs` is about the file's earlier growth; this change makes the
  file shorter.

## Implementation review
- implementation-review (opus): r1 approve-with-changes (34k, 22 s); both findings (the unticked phase, no observed results) are fixed in this commit.
- lang:rust (sonnet): r1 approve (41k, 14 s); deliberate: both names kept, since the doc comments separate the two variants and nothing outside `policy/mod.rs` names them.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=1cdf7006dfbb -->
