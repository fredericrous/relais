+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a failed takeover is checked on the live primary

## Question

murky-hearth (greenlift PR #1743) was tested on fake state only, and its
Resolution says nothing was run against a live shared primary. Confirm on the
deployed primary that a takeover whose launch fails is taken over again at the
next pass, or name why not.

## Look at

- murky-hearth's Resolution and its two tests:
  `a_parked_branch_whose_start_never_ran_is_started_again` and
  `a_parked_restart_whose_launch_fails_leaves_its_map_open`.
- `relais programme takeover` as run on the deployed primary in rural-nectar.

## Answer looks like

A Resolution that records, from the primary's rows and the launch record, one
failed takeover followed by the next pass: the ticket is taken over again or
the reason it is not is named. Never pass `--steal`. If the primary cannot be
reached, say so and hold; do not test on fake state.

## Resolution

gist: on the deployed primary, a takeover whose launch could not start left the row running with no session, and the next pass of the same node started the ticket again from its branch

Done on 2026-12-31 (UTC) against the deployed `relais-primary` on the homelab
(database `relais-primary`, pod `postgres-apps-2`), from two nodes on this Mac,
`probe-a` and `probe-b`, built as rural-nectar's were. The scratch repository's
key was `probe:lofty-bean`, with one ticket, `r1/t1`. The binary was a private
build of main at c1c317f371, which holds murky-hearth (PR #1743; no release tag
holds it yet). It was linked to the relais-fabric client at 0edc574. Rows were
read with a read-only `psql` transaction after each step.

| Time (UTC) | Step | Primary's row afterwards |
|---|---|---|
| 03:41 | `probe-a` starts t1; its session pushes one commit | lease epoch 3 to `probe-a`'s session cd5aaea0; row `running`, that session |
| 03:41 | `probe-b`, `--dry-run`, before the lapse | `idle: nothing to start` |
| 04:11 | `probe-b`, after the lapse | `taken over from probe-a (cd5aaea0…)`; session 10996af3 starts from the pushed branch (this takeover did not fail) |
| 04:12 | `probe-a` | `lease lost r1 t1: stopped cd5aaea0…`; the next pass refuses its report |
| 04:42 | **`probe-a`, after `probe-b`'s lapse, with no `claude` on its PATH** | `taken over from probe-b (10996af3…)`, then `failed t1: could not start claude: claude: no such executable; the claim was released`. Lease epoch 9, `released: true`; row `node: probe-a`, `session: null`, `state: running`, `attempts: 0` |
| 04:42 | `probe-b`, `--dry-run` | `idle: nothing to start` (its own session 10996af3 was still alive) |
| 04:42 | `probe-a`, `--dry-run` | `would start r1 t1 from its branch: its recorded start never ran` |
| 04:42 | **`probe-a`, next pass, `claude` back on PATH** | `r1 t1: its recorded start never ran, starting from its branch`, `launched t1 46844850…`. Lease epoch 12, live; row names session 46844850, `attempts: 0` |
| 04:42 | `probe-b`, two passes | `lease lost r1 t1: stopped 10996af3…; probe-a holds the ticket`, then its report refused; `idle` both times |

- **Answer.** One failed takeover, then the next pass started the ticket again.
  The pass after the failed start was the same node's, and it was not counted
  (`attempts` stayed 0). No 24-hour judgement run was involved. The failed
  start left no launch record: `programme launches` on `probe-a` still listed
  only the old session cd5aaea0, as `done`, and `forget_record` drops the
  record by design. The evidence is the primary's row and the pass's
  `failed t1` line.
- **The peer.** `probe-b` did not pick up the never-ran row while its own
  session on t1 was alive. It stopped that session at its next real pass,
  because `probe-a` already held the ticket again. A peer starting a never-ran
  row named for another node was not tested with no session of its own alive.
- **How the launch was made to fail.** `GREENLIFT_LAUNCHER` cannot do it: the
  drive drops it from the `programme launch` child (`pass_command`), so the
  first attempt with it set took the ticket over normally (the 04:11 row).
  Taking `claude` off the node's PATH hits `executable()` in the detached
  launcher, which is a refused start before anything runs. A launch that
  spawns and then dies straight away was not tested.
- **Limits.** Both nodes ran on one Mac with faked host names, and the ticket
  sessions were rural-nectar's stand-in script. The PATH used for the failing
  pass also lacked the forge's `git-upload-pack`, so that pass's fetch failed
  and it used the last fetch. Its catch-up set `probe-a`'s diverged local
  branch aside in `refs/set-aside/r1/t1/…`. `--steal` was never passed. The
  person's `machine.toml` was neither read nor changed. The probe's lease, fleet
  row and two beats are still on the primary; the last lease lapses by itself
  at 05:12 UTC.
- **Evidence.** `~/.claude/greenbelay/attestations/lofty-bean/`, on the Mac:
  `r1.log` (every command and its output), `rows.log` (the primary's rows
  after each step), the two session logs, both launch records and the scripts.
