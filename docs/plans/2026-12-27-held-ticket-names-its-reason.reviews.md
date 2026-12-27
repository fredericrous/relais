# Full reviews: a held ticket names its reason

## Full reviews (reference)

Round 1: backend, lang:rust, tui, unix, all approve-with-changes; findings
applied. Round 2: all resolved bar one low; new medium and low findings are
carried into implementation. Codex: one high applied, one medium carried
(a cluster `fork-pr` refusal offered from `ship.rs` must count too). Backend
delta: approve-with-changes, three medium carried.

Carried into implementation:

- A `done`, `finish` or older entry with no reason reads `no reason reported`.
- Page identity of `ticket_bounced`: repository key, ticket, third hold's key.
- Forgiving clears the `paged` mark, so a later bounce pages again.
- A `ticket_held` with `reason` and no `class` keeps its old page identity.
- The digest lists bounced tickets from current `events.json` state until
  rearm or close (`notify/notifier.rs`).
- `--json` of `rearm --held` and `--rerun` carries `"forgiven": N`.
- Also touched: `read.rs`, `holds.rs`, `store.rs`, `notify.rs`, `queue.rs`,
  `ship.rs`. t45 is Behaviour 4.
- The bounced ticket leaves `ready` right after `read_frontier`; a live ticket
  map that will not start this pass records demand 0; the `bounced` line comes
  from the hold records.
- Tests: whole reason on both pages; 300 cut on a multi-byte boundary; two
  bounces in a day page twice; `programme launch` under a pass refuses; an
  unreadable `events.json` exits 1; demand reads 0 after a bounce.
