+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a takeover whose session dies at once, on the primary

## Question

From lofty-bean (greenlift PR #1785), filed by its fold.
lofty-bean made a takeover fail by a refused start (no `claude` on PATH), which
fails before anything runs. A takeover whose session spawns and then dies
straight away is a different failure and was not tested. Check on the deployed
primary what the next pass does with that ticket, or name why it is not
restarted.

## Look at

- lofty-bean's Resolution ("How the launch was made to fail") and its scripts in
  `~/.claude/greenbelay/attestations/lofty-bean/`.
- dizzy-dome's Resolution: a failed drive launch counts as a hold against
  `drive::HOLD_CAP`.

## Answer looks like

A Resolution that records, from the primary's rows and the launch record, one
takeover whose session exits at once and the next pass after it. Never pass
`--steal`. Prune the probe rows afterwards. If the primary cannot be reached,
say so and hold; do not test on fake state.

## Resolution

gist: on the deployed primary, a takeover whose session exited 1 at once was released and started again from its branch by the same node's next pass, once; a second death goes to a judgement run.

Done on 2026-12-31 (UTC) against the deployed `relais-primary`
(`main-9d92332@sha256:348ea1dd040081ec…`), from two nodes on this Mac,
`probe-a` and `probe-b`, set up as lofty-bean's were, with a private build of
main at 0e1540dabc linked to the relais-fabric client at 0edc574. One scratch
ticket, `probe:sparse-daisy/r1/t1`. `probe-b`'s `claude` was a script that
writes one line to stderr and exits 1, so the launch itself succeeded. Rows
were read with a read-only `psql` transaction.

| Time | Step | Primary's row afterwards |
|---|---|---|
| 12:16 | `probe-a` starts t1; its stand-in session pushes a commit and stays | epoch 3, `probe-a`, session 0bdcf499 |
| 12:47:06 | **`probe-b` takes it over** after the lapse: `taken over from probe-a`, `launched t1 29b3982d`, exit 0; the session exits 1 about a second after it starts | epoch 6, `probe-b`, session 29b3982d, `running`, `attempts: 0`, lease live until 13:17 |
| 12:47:22 | `programme launches` on `probe-b` | `ended`, `gone with no result; its claim is still held` |
| 12:47:31 | **`probe-b`, next pass** | `salvage t1: starts from its branch`, `launched t1 cc9471c3`; epoch 9, row names cc9471c3, `attempts: 0` |
| 12:47:48 | `probe-b`, `--dry-run`, after cc9471c3 also exited 1 | `would run ended cc9471c3… on opus`: no further direct restart |
| 12:47:50 | `probe-a`, `--dry-run` | `idle: nothing to start` |

- **Answer.** The ticket is restarted by the next pass, with no wait for the
  lease to lapse and no model run: that pass releases the ended launch's claim
  and salvages the unmerged branch (ADR-0026). This is once only. The death is
  one counted hold (`events.json`: `counts: true`, `salvaged: true`), so a
  second one is left to a judgement run, and `drive::HOLD_CAP` bounds what
  follows.
- **Between the two passes** the row looks healthy (`running`, a named
  session, a live lease). The peer does not take it.
- **What differs from a refused start** (lofty-bean): there the row is left
  with no session and no launch record, and no hold was counted. Here the row
  keeps the session, the record and its `.exit` file stay, and the hold counts.
- **Limits.** Both nodes ran on one Mac with faked host names. The judgement
  run was read from a dry run, not run. The pushed branch existed: a session
  that dies on a ticket's first start, with no branch, was not tested. No
  `--steal`; `machine.toml` was neither read nor changed.
- **One wrong line.** The dry run at 12:47:22 printed `salvage t1: …` then
  `idle: 1 ready, held on the primary`, and the real pass 9 s later started
  t1.
- **Probe rows.** `probe-a`'s stand-in was stopped by its own next pass
  (`lease lost`), the last claim released with `programme release`, then one
  lease row, one fleet row and two beats deleted in one transaction; the other
  34 lease rows and 3 fleet rows hashed the same before and after.
- **Evidence.** `~/.claude/greenbelay/attestations/sparse-daisy/`, on the Mac.
