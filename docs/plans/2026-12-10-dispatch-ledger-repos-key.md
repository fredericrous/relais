---
status: done
branch: prog/follow-ups/f59-dispatch-ledger-repos-key
repos: [relais]
adrs: []
ticket: relais:follow-ups/f59-dispatch-ledger-repos-key
plan-id: p-01M9G5QNH623T6MRVTDXMKG1DP
---
# Dispatch ledger repos key

## Review panel
👉 **Decide:** none — approve if renaming one `repos` entry closes f59 and `amont-agent` goes to the inbox.
📍 relais · 1 phase · next: Phase 1. Panel: backend (sonnet); ⚠ codex: usage limit.
**Changed by review:** Verification records before and after; the Non-goal says where the `amont-agent` follow-up goes.
**Verdicts:** round 1 1 approve-with-changes; round 2 1 approve; 0 carried; words 230 → 276 (×1.20); remove 0, merge 0.
📄 Full reviews: [2026-12-10-dispatch-ledger-repos-key.reviews.md](2026-12-10-dispatch-ledger-repos-key.reviews.md)

## Picture
```
t09-profiles-per-gate.md  repos = [..., "adr-lint", ...]
                                        |  renamed checkout
                                        v
                          repos = [..., "greenspotter", ...]
```
One word in a closed ticket's front matter follows the repository rename.

## Goal
f59 asks that the closed dispatch-and-ledger ticket
`t09-profiles-per-gate.md` name `greenspotter` in its `repos` key instead
of `adr-lint`: the checkout was renamed to `~/Developer/Perso/greenspotter`
(decisions topo-spotter-rename t27), and `relais programme check` reports
`adr-lint` as not a git repository under the root.

## Non-goals
- The ticket's body text is history and keeps the name `adr-lint` where it
  describes what was looked at then.
- `amont-agent`, which `check` also reports in the same `repos` key, has no
  checkout under `~/Developer/Perso` and no known successor name; it is out
  of this ticket, not guessed at. A ticket agent writes only its own ticket
  file, so it goes in the inbox and in the report's follow-ups, which the
  drive's event run files as a ticket.
- The map's missing status block (a warning, not this ticket) is left alone.

## Code review
- relais: none — one word in a closed ticket's TOML front matter, no code.

## Phases
- [x] Phase 1 — `docs/programmes/dispatch-and-ledger/t09-profiles-per-gate.md`:
  `adr-lint` becomes `greenspotter` in `repos`. Then the Resolution of
  `docs/programmes/follow-ups/f59-dispatch-ledger-repos-key.md`, with
  `status = "closed"` and a `gist:` line. No `changes/` fragment: nothing a
  user sees changes.

## Verification
- `relais programme check docs/programmes/dispatch-and-ledger`: before the
  edit it lists `adr-lint` as not a git repository; after it, no line names
  `adr-lint`, and the `amont-agent` line and the map-status warning remain.
- `relais programme check docs/programmes/follow-ups` → exit 0, with f59
  closed (it guards the Resolution's front matter).

## Outcome
- `relais programme check docs/programmes/dispatch-and-ledger` → before: two problem lines (`amont-agent`, `adr-lint`); after: exit 2, one problem line (`amont-agent`) and the map-status warning. `adr-lint` gone.
- `relais programme check docs/programmes/follow-ups` → exit 0, f59 closed.
- Correction to the Non-goals: `amont-agent` does have a successor, `greenbelay` (decisions ADR-0076, `harness.bundle-names`). The inbox follow-up names it.

## Implementation review
- opus, round 1: approve-with-changes, 45k, 21 s. Fixed: Resolution names `greenbelay` as successor; observed results recorded.
- opus, delta: approve, 17k, 14 s. Both resolved; Non-goal correction carried here in Outcome.

<!-- panel: repos=relais adds= reviewers=backend body-sha=66a25578d852 -->
