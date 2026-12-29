+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# prune the seven probe rows stoic-brick left on the primary

## Question

stoic-brick (greenlift PR #1613) left seven released rows on the deployed
primary under the repository keys `probe:stoic-brick` and `probe:stoic-brick-old`,
slug `p`. No map uses them. Remove them, and only them.

## Look at

- The primary's rows under those two keys, listed by key before any delete.
- `~/.claude/greenbelay/attestations/stoic-brick/`: the evidence. Keep it.

## Answer looks like

Listing by key shows exactly seven rows, all released, all under those keys. They
are removed. A listing after the removal shows none under either key, and no other
row changes.

## Resolution

gist: the seven probe rows and their seven records are gone from the deployed primary; no other lease or fleet row changed

Done on 2026-12-29, in the primary's database `relais-primary` (cluster
`postgres/postgres-apps`), with `psql` on the Postgres primary pod.

- **Before.** A listing by key showed exactly seven `lease` rows, all of kind
  `ticket`, all released: four under `probe:stoic-brick` (`held`, `lapsed`,
  `race`, `released`) and three under `probe:stoic-brick-old` (`held`, `race`,
  `released`). Each had one `fleet_row` record, still reading `running`.
- **Removal.** One repeatable-read transaction deleted the seven records and the
  seven lease rows, and would have rolled back on any other count. The other 33
  lease rows and 3 fleet rows hashed the same before and after, inside it.
- **After.** A new listing shows no lease row and no fleet row under either key.
- **Audit rows kept.** 2124 audit rows name those resources. They are history,
  not listed rows, and were not touched. With no lease left, the primary's own
  rule drops audit older than 7 days, keeping the newest of each op and outcome.
- **Evidence.** stoic-brick's directory is unchanged. The rows as they were, the
  delete script, its output and the listing after are in
  `~/.claude/greenbelay/attestations/pine-castle/`, on the Mac.
