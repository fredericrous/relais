+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# prune the probe rows lofty-bean left on the primary

## Question

From lofty-bean (greenlift PR #1785), filed by its fold.
lofty-bean left rows on the deployed primary under the repository key
`probe:lofty-bean` (one lease and one fleet row for ticket `r1/t1`), and beats
for the nodes `probe-a` and `probe-b`. The last lease lapsed by itself at
05:12 UTC on 2026-12-31, and no map uses them. Remove them, and only them, as
[creamy-stone](creamy-stone-prune-the-probe-rows-rural-nectar-left-on-the-pr.md) did.

## Look at

- The primary's rows under that key and the two nodes' beats, listed before any delete.
- `~/.claude/greenbelay/attestations/lofty-bean/`: the evidence. Keep it.

## Answer looks like

A listing names exactly those rows, all released or lapsed; they are removed in
one transaction. A listing after the removal shows none under that key and no
beat for either probe node, and no other row changes.

## Resolution

gist: lofty-bean's one probe lease and one fleet row are gone from the deployed primary; the probe beats were already gone; no other lease or fleet row changed

Done on 2026-12-31, in the primary's database `relais-primary` (cluster
`postgres/postgres-apps`), with `psql` on the pod `postgres-apps-2`.

- **Before.** A listing showed exactly one `lease` row and one `fleet_row`
  record under `probe:lofty-bean`, both for `r1/t1`. The lease was of kind
  `ticket`, not released, and lapsed (`expires_at` 1798693956, before the
  listing). `fleet_node` was empty: no beat for `probe-a` or `probe-b`.
- **The beats.** sparse-boot's probe ran later under the same two node names,
  and its prune (`sparse-boot/delete.log`) deleted two `fleet_node` rows. A
  node holds one row, so those were the only beats of those names.
- **Removal.** One repeatable-read transaction deleted the record and the lease
  row, and would have rolled back on any other count, a probe row left over or a
  probe beat. The other 34 lease rows and 3 fleet rows hashed the same before
  and after, inside it; `fleet_node` was empty both times.
- **After.** A new listing shows no lease row, fleet row or beat of the probe.
- **Audit rows kept.** Audit rows naming the probe are history, not listed
  rows, and were not touched.
- **Evidence.** lofty-bean's and sparse-boot's directories were only read. The
  rows as they were, the delete script, its output and the listing after are in
  `~/.claude/greenbelay/attestations/pure-noodle/`, on the Mac.
