---
status: done
branch: prog/follow-ups/f295-native-runs-use-built-in-prices
repos: [relais]
adrs: []
ticket: relais:follow-ups/f295-native-runs-use-built-in-prices
plan-id: p-01MAM7E1K3T5TQPZTMQMKQ4DWT
---
# Native runs use built-in prices

## Review panel
👉 **Decide:** none — approved by the programme's approval (ticket session).
📍 relais · 2 phases · 1 release · next: nothing, done. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** full `rearm` store name; doctor merges the list itself; refusal states the unit and version.
**Verdicts:** 2 approve, 2 approve-with-changes; 2 carried into implementation; words 717 → 857 (×1.20); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-24-native-runs-built-in-prices.reviews.md)

## Picture

```
before   machine.toml ----------> native runs, import, spend, doctor
         machine.toml + list ---> session router only

after    machine.toml + list ---> all of them
         (a machine entry wins for its model)
```

Every command prices from one table: your entries first, then the list that ships in relais.

## Goal
A native run whose alias resolves to a model that only relais's built-in list
prices passes the preflight and books a known cost. `claude-sonnet-5-6` and
`claude-opus-5-6` join that list, so the homelab and greengate tickets held by
`native_unpriced` can run without an edit to `machine.toml`.

## Non-goals
- Fetching prices, or pricing a model neither list names: it stays unknown,
  and a native run on it is still refused.
- Filling a missing fast rate, or a missing id, of a model the machine prices:
  the machine's entry wins whole.
- Repricing usage rows already booked.
- The `Option<PriceTable>` parameters of the native adapter: tests use `None`.

## Stock option
None, because no new tool or file is added: the built-in list and its merge
already exist in relais, and this makes every command read them.

## Code review
- relais: backend, lang:rust (unix, tui left out: three message wordings, no command, flag or exit code)

## Behaviour
- `built_in_prices()` prices `claude-sonnet-5-6` ($2 in, $10 out, $0.10 cache
  read, $2.50 and $4 cache writes) and `claude-opus-5-6` ($4, $20, $0.20, $5,
  $8, fast $8 / $40). The label becomes `relais built-in 2026-12-24`: every
  row was read again that day and the others are unchanged.
- `relais run` and `relais dataset replay` (preflight and booking),
  `relais native usage`, `relais usage import`, `relais report` and the
  orchestrator's spend measure price from the machine's table with the
  built-in list filling the models it does not price. A machine table the list
  adds rows to is labelled `<version> + relais built-in 2026-12-24` on every
  cost, as the router's already is.
- The preflight still refuses an alias last observed as a model neither
  prices: `native_unpriced: sonnet runs as X, which has no built-in price and
  no [[pricing.models]] entry in <machine.toml>; add one (rates: …; $1 is
  1000000, and [pricing] needs a version)`. The run-end detail gives the same
  hint.
- With no `[pricing]` table, an alias never observed now goes on with the
  existing warning instead of a refusal; the runtime check still ends the run
  after an attempt it cannot price.
- `relais doctor` warns only for a model neither prices: `X has no built-in
  price and no [pricing] entry; …`. A machine with no `[pricing]` table is no
  longer a warning of its own. The all-clear says every model in use `has a
  price`.

## Phases
- [x] Phase 1 — the two rows, the date label and the header:
  `crates/greenlift-core/src/orchestration/pricing.rs`. `price_table_of`
  applies `with_built_in_defaults()`, `load_machine_pricing` goes and
  `native usage` reads the same table: `crates/relais/src/cli/ctx.rs`,
  `crates/relais/src/cli/native.rs` (and out of the state-builder census test
  in `ctx.rs`). The empty-table branch of `verdict` goes,
  and the refusal's wording: `crates/relais/src/native_pricing.rs`. Doctor:
  `crates/relais/src/doctor/local_state.rs`, which reads the settings itself, so
  `PricingConfig::of` applies the list too and `Unconfigured` goes. Tests through the binary:
  `crates/relais/tests/it/native_usage.rs`,
  `crates/relais/tests/it/release_scenarios.rs`,
  `crates/relais/tests/it/session_router.rs`. Docs: `docs/INTEGRATIONS.md`,
  `docs/SPEC.md`, `features/run-a-task-verified.md` (one Rule: a run is
  refused only on a model neither list prices); release note `changes/native-runs-built-in-prices.md`.
- [x] Phase 2 — after the merge: release the next version from main
  (`CHANGELOG.md`, `Cargo.toml`, `Cargo.lock`,
  `claude-plugin/.claude-plugin/plugin.json`) unless another session's release
  already carries it, upgrade the installed relais, then release the held
  tickets with `relais programme rearm <store> --held --ticket <id>`, each after a
  `--dry-run`. `<store>` is the full drive-state name, since the bare slug
  matches several and exits 2: homelab t177, t183 and t189, greengate f90.

## Verification
- Core test: one million tokens of each kind on each new model → $18.60 for
  Sonnet 5.6, $37.20 for Opus 5.6, and $61.20 for Opus 5.6 in fast mode →
  **passed** (`greenlift-core`); rates read on the live page 2026-12-24.
- `relais run` through the binary, no `[pricing]` table, alias last observed
  as `claude-sonnet-5-6` → passes the preflight and books a known cost. The
  same run with the alias last observed as a made-up model → `native_unpriced` →
  **passed**: $0.0003 booked, then exit 3 with no worker launched.
- Preflight, no `[pricing]` table, alias never observed → a warning, no refusal →
  **passed**.
- `relais usage import`, no `[pricing]` table, a `claude-sonnet-5-6` transcript →
  a known cost → **passed**: 210 micro-USD, labelled `relais built-in 2026-12-24`.
- `relais native usage` with no `[pricing]` table on `claude-sonnet-5-6` → a
  cost event with an amount; on a made-up model → unknown, naming the model →
  **passed**.
- A machine entry for a built-in model → its rate is the one booked →
  **passed**.
- `relais doctor` on this machine with the built binary → no pricing warning
  for `claude-sonnet-5-6`, `claude-opus-5-6` or `claude-fable-5-2` →
  **passed**: "every model in use in the last 30 days has a price"; the
  installed 0.119.0 warns on `claude-fable-5-2` and `claude-opus-5-6`.
- The fallback removed from the loader → the run, usage and import tests
  **failed**, as they should.
- `cargo test --workspace` → **passed** but for 3 Ctrl-C tests of the programme
  commands, which fail only in a detached run and pass attached.
- Phase 2: the installed `relais --version` is the release, and each held
  ticket's `rearm` exits 0 → **passed**: 0.120.0 installed, `relais doctor` finds
  every model priced, and t177, t183, t189 and f90 are released for the next
  drive pass. Their next runs were not observed here.

## Decision log
- 2026-12-24 — native runs fall back to the built-in list. decided-by: agent
  (ADR-0080), the ticket's recommendation: the cost label already names the
  list, and a run blocked on a published price protects nobody.
- 2026-12-24 — the fallback sits in the one loader every command shares, not
  in the native path alone, because two tables would book a worker's cost and
  a session's cost at different coverage.
- 2026-12-24 — the merge lives in `MachineSettings::price_table()`
  (`crates/greenlift-policy/src/policy/machine.rs`), which the router
  (`crates/greenlift-routing/src/router/state.rs`) calls too, because the review
  found it written three times.
- 2026-12-24 — the fast-mode reason is reworded after all: two reviewers read it
  as claiming an entry that may not exist, and the plugin reads only its first
  word.

## Implementation review
- implementation-review (opus): approve-with-changes; docs and records fixed. Delta:
  approve-with-changes, both left were this commit (111k + 48k).
- backend (sonnet): approve-with-changes, 2 low fixed. Delta: approve (61k + 25k).
- lang:rust (sonnet): approve-with-changes, 1 low fixed. Delta: approve (67k + 24k).

## Outcome
Shipped in v0.120.0 with the host session cap (#1361). Two macOS CI jobs never
got a runner: the release PR merged on its other checks, and the release's Intel
build was run again before it published.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=f484b628cefa -->
