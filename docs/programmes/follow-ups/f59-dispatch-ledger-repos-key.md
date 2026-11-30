+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Rename the adr-lint repos key in a dispatch-and-ledger ticket

## Question

(2026-11-28): `docs/programmes/dispatch-and-ledger/t09-profiles-per-gate.md` names `adr-lint` in `repos`, but the checkout is now `~/Developer/Perso/greenspotter` (decisions topo-spotter-rename t27), so `relais programme check` reports it.

## Look at

- `docs/programmes/dispatch-and-ledger/t09-profiles-per-gate.md`, front matter.

## Answer looks like

`repos` names `greenspotter`, and `relais programme check docs/programmes/dispatch-and-ledger` raises no warning about it.
