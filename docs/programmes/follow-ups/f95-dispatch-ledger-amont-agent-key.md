+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Rename the amont-agent repos key in a dispatch-and-ledger ticket

## Question

(2026-12-12): `docs/programmes/dispatch-and-ledger/t09-profiles-per-gate.md` still names `amont-agent` in `repos`. That repository is now `greenbelay` (decisions ADR-0076, `harness.bundle-names`), so `relais programme check docs/programmes/dispatch-and-ledger` still reports it and exits 2. Found while closing [f59](f59-dispatch-ledger-repos-key.md), which renamed the `adr-lint` key and left this one out.

## Look at

- `docs/programmes/dispatch-and-ledger/t09-profiles-per-gate.md`, front matter.
- `greentopo resolve harness.bundle-names` (ADR-0076), to confirm the successor name.

## Answer looks like

`repos` names `greenbelay` in place of `amont-agent`, and `relais programme check docs/programmes/dispatch-and-ledger` no longer names `amont-agent`. The same one-word rename f59 made for `adr-lint`.
