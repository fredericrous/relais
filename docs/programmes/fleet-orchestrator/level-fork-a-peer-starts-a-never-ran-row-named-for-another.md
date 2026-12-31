+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a peer starts a never-ran row named for another node

## Question

From lofty-bean (greenlift PR #1785), filed by its fold.
On the deployed primary, lofty-bean showed the same node starting again a row
whose recorded start never ran. It did not test a peer: `probe-b` still had its
own session alive on the ticket, so it stayed idle. Check on the deployed
primary that a peer with no session of its own alive on the ticket starts a
never-ran row that names another node, or name why not.

## Look at

- lofty-bean's Resolution (its table and "The peer" bullet) and its scripts in
  `~/.claude/greenbelay/attestations/lofty-bean/`.
- murky-hearth's test `a_parked_branch_whose_start_never_ran_is_started_again`.

## Answer looks like

A Resolution that records, from the primary's rows, a failed start on one node
and the peer's next pass starting the ticket, or the named reason it does not.
Never pass `--steal`. Prune the probe rows afterwards. If the primary cannot be
reached, say so and hold; do not test on fake state.

## Resolution

gist: on the deployed primary, a peer with no session on the ticket started a never-ran row naming another node at its next pass, with a parked branch and without one

Done on 2026-12-31 (UTC) against the deployed `relais-primary` on the homelab
(image `main-9d92332`, database `relais-primary`, pod `postgres-apps-2`). The
client was a private build of main at 1e302cb547 (it reports 0.129.0), linked
to the relais-fabric client at 0edc574. Three nodes ran on this Mac under the
key `probe:level-fork`: `level-a` had no `claude` on its PATH, so its start
failed, and `level-c` was the peer, with no earlier session on either ticket
below. Rows were read with a read-only `psql` transaction after each step.

| Time (UTC) | Run | Step | Primary's row for t1 afterwards |
|---|---|---|---|
| 11:45:22 | r2, no branch | `level-a` pass: `failed t1: could not start claude`, claim released | `node: level-a`, `session: null`, `running`, `attempts: 0`; lease epoch 3, released |
| 11:45:44 | r2 | `level-c`, next pass: `launched t1 2497ef17…` | `node: level-c`, session 2497ef17, `attempts: 0`; lease epoch 6, live |
| 11:46:18 | r3, parked branch | `level-a` pass: the same failure | `node: level-a`, `session: null`, `running`, `attempts: 0`; lease epoch 3, released |
| 11:46:23 | r3 | `level-c`, `--dry-run`: `would start r3 t1 from its branch: its recorded start never ran` | unchanged |
| 11:46:25 | r3 | `level-c`, next pass: `its recorded start never ran, starting from its branch`, `launched t1 aaa3f65e…`; the session started from `origin/prog/r3/t1` | `node: level-c`, session aaa3f65e, `attempts: 0`; lease epoch 6, live |

- **Answer.** The peer starts it, at once: a failed start releases its lease, so
  there is no lapse to wait for. `--steal` was never passed.
- **Limits.** All nodes ran on one Mac with faked host names, and the ticket
  sessions were a stand-in script. The failed start was the ticket's first one,
  not a takeover's as in lofty-bean; the row it leaves has the same node,
  session, state and attempts. r3's branch was pushed to the scratch forge by
  hand. A first run, r1, was set up for another sequence and dropped after one
  start. A launch that spawns and then dies was not tested.
- **The installed client.** The Mac's relais (0.125.0+fabric.1) and the tag
  v0.129.0 do not hold murky-hearth (c1c317f371), so this shows the behaviour
  of main, not of what the Mac runs.
- **Probe rows.** Pruned in one transaction that rolls back on any other count:
  4 fleet rows, 4 lease rows and 3 beats deleted, 45 other rows unchanged. The
  listing afterwards showed none. Audit rows were not touched.
- **Evidence.** `~/.claude/greenbelay/attestations/level-fork/`, on the Mac:
  `r1.log` to `r3.log`, `rows.log`, the session logs, the scripts and the prune
  script with its output.
