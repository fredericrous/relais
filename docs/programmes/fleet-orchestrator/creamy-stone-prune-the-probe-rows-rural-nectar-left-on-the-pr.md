+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# prune the probe rows rural-nectar left on the primary

## Question

From rural-nectar (greenlift PR #1685), filed by its fold.
rural-nectar left ticket rows on the deployed primary under the repository key
`probe:rural-nectar`, and beats for the nodes `probe-a` and `probe-b`. All their
holds are released and no map uses them. Remove them, and only them, as
[pine-castle](pine-castle-prune-the-seven-probe-rows-stoic-brick-left-on-t.md) did.

## Look at

- The primary's rows under that key and the two nodes' beats, listed before any delete.
- `~/.claude/greenbelay/attestations/rural-nectar/`: the evidence. Keep it.

## Answer looks like

A listing names exactly those rows, all released; they are removed in one
transaction that rolls back on any other count, and a listing after shows none
and no other row changed.

## Resolution

gist: the four probe ticket rows, their four fleet rows and the two probe beats are gone from the deployed primary; no other lease, fleet row or beat changed

Done on 2026-12-30, in the primary's database `relais-primary` (cluster
`postgres/postgres-apps`), with `psql` on the Postgres primary pod.

- **Before.** A listing showed exactly four `lease` rows under
  `probe:rural-nectar` (`r1/t1`, `r1/t2`, `r1/t3`, `r2/t1`), all of kind
  `ticket`, all released. Each had one `fleet_row` record, still reading
  `running`. `fleet_node` held the two beats, `probe-a` and `probe-b`, and no
  other. No map on `origin/main` holds tickets `r1` or `r2` under that key.
- **Removal.** One repeatable-read transaction deleted the four records, the
  four lease rows and the two beats, and would have rolled back on any other
  count or on a probe row left over. The other 33 lease rows and 3 fleet rows
  hashed the same before and after, inside it.
- **After.** A new listing shows no lease row, fleet row or beat of the probe.
- **Audit rows kept.** 193 audit rows name the probe. They are history, not
  listed rows, and were not touched.
- **Evidence.** rural-nectar's directory was only read. The rows as they were,
  the delete script, its output and the listing after are in
  `~/.claude/greenbelay/attestations/creamy-stone/`, on the Mac.
