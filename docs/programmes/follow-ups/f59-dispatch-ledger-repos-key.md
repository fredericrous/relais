+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: t09's `repos` names `greenspotter`, not `adr-lint`; check no longer reports it.

`docs/programmes/dispatch-and-ledger/t09-profiles-per-gate.md` front matter
now reads `repos = ["relais", "amont", "amont-agent", "greenspotter",
"sre-agent", "grh"]`. `relais programme check docs/programmes/dispatch-and-ledger`
no longer names `adr-lint` (observed: exit 2, its one problem line now
names `amont-agent`, plus the map-status warning; before the edit it named
both). `amont-agent` is now `greenbelay` (decisions ADR-0076,
`harness.bundle-names`); that rename is left to a follow-up, outside this
ticket. `relais programme check docs/programmes/follow-ups` exits 0. Plan:
[2026-12-10-dispatch-ledger-repos-key](../../plans/2026-12-10-dispatch-ledger-repos-key.md).
