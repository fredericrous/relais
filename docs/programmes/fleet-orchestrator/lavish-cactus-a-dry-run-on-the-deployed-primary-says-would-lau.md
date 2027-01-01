+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a dry run on the deployed primary says would launch for an ended hold

## Question

Filed from the answer of [mighty-elder](mighty-elder-a-drive-dry-run-says-held-on-the-primary-for-a-t.md) (greenlift PR #1875, merged as
639ec7c574). Its test uses the in-memory primary; no real
`programme drive --dry-run` was run against the deployed one, because the
public binary has no primary client. Check that a dry run there says what the
real pass does for a ticket whose ended session still holds it.

## Look at

- mighty-elder's Resolution and `Pass::read_launches` in
  `crates/greenlift/src/cli/programme/drive/read.rs`.
- [sparse-daisy](sparse-daisy-a-takeover-whose-session-dies-at-once-on-the-pri.md)'s
  Resolution, for the private build and the probe rows on the deployed primary.

## Answer looks like

A Resolution that records one dry run on the deployed primary that prints
`salvage <ticket>` and `would launch <ticket>`, not `held on the primary`, with
the lease row unchanged afterwards, and the real pass then starting the ticket.
Use probe rows and prune them afterwards. Never pass `--steal`. If the primary
cannot be reached, say so and hold.

## Resolution

gist: on the deployed primary, a dry run for a ticket whose ended session still holds it says `would launch` and `salvage`, writes nothing, and the real pass then starts it.

Done on 2027-01-01 (UTC) against the deployed `relais-primary`
(`main-9d92332@sha256:348ea1dd040081ec…`, the image sparse-daisy used), from
one node on this Mac, `lc-a`, set up as sparse-daisy's were, with a private
build of main at 2ab2552e23 (mighty-elder's 639ec7c574 included) linked to
the relais-fabric client. One scratch ticket, `probe:lavish-cactus/r2/t1`.
`lc-a`'s `claude` was a script that pushes one commit on `prog/r2/t1`, then
exits 1 with no result line. Rows were read with a read-only `psql`
transaction.

| Time | Step | Primary's row afterwards |
|---|---|---|
| 14:31:22 | `lc-a` starts t1: `claimed t1`, `launched t1 584237a7`; the session pushes 21eb6ff and exits 1 | epoch 3, `lc-a`, session 584237a7, `running`, `attempts: 0` |
| 14:31:40 | `programme launches` | `ended`, `gone with no result; its claim is still held` |
| 14:31:50 | **`--dry-run`** | `would launch t1 (salvage)`, `salvage t1: starts from its branch when a place is free; held: gone with no result; its claim is still held`, `pass: 1 launched, 0 events, 0 held`; no `held on the primary`. Lease, fleet row and the node's beat byte-identical before and after; `holders` still names 584237a7 at epoch 3 |
| 14:31:59 | **real pass** | `claimed t1`, `launched t1 45576392`, the same `salvage t1` line; epoch 6, row names 45576392 |

- **Answer.** The dry run says what the real pass does: mighty-elder's fix
  holds against the deployed primary, and the dry run releases nothing.
- **Harness, not greenlift.** A first run, `r1`, seeded `prog/r1/t1` on the
  forge before any launch; the pass judged the branch as an event (`event
  drained r1 -> opus`) and claimed nothing, so it was dropped for `r2`, where
  the branch comes from the launched session as in a real death. The second
  stand-in's `git worktree add` failed on the branch still checked out by the
  first; the pass's reap reported it `kept prog/r2/t1: in use`.
- **Limits.** One node with a faked host name; the ticket's second death was
  not followed (sparse-daisy covers it). No `--steal`; `machine.toml` was
  neither read nor changed.
- **Probe rows.** The claim was released with `programme release r2 t1
  --session 45576392…`, then one lease row, one fleet row and one beat deleted
  in one checked transaction; the other 34 lease rows and 3 fleet rows hashed
  the same before and after, and no `probe:lavish-cactus/%` row is left.
- **Evidence.** `~/.claude/greenbelay/attestations/lavish-cactus/`, on the Mac
  (`r2.log`, `rows.log`, `before.txt`, `after.txt`, `delete.log`).
