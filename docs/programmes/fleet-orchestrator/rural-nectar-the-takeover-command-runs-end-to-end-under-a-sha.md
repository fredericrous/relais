+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the takeover command runs end to end under a shared primary

## Question

From jade-grouse (greenlift PR #1634): run `greenlift native lease-fence` and the takeover end to end under a shared primary. This needs a node with external state, so it waits for one; name the node and the commands in the Resolution.

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.

## Resolution

gist: run end to end on the deployed primary, the takeover missed every ticket with a pushed branch; fixed, and a peer now resumes that branch at its next pass.

- **What ran.** The deployed `relais-primary` on the homelab, from two nodes on
  this Mac, `probe-a` and `probe-b`, on 2026-12-30 (UTC). Each node had its own
  state directory, checkout, host name and `machine.toml`; the scratch
  repository's key was `probe:rural-nectar`. The binaries were private builds of
  this tree, of main and of 63d7d3d99f (the commit before PR #1634), linked to
  the relais-fabric client at 0edc574 with the Mac's operator certificate.
  Leases lapsed by their own 30 minutes.
- **The commands.** On each node `greenlift programme drive <slug> --dir
  docs/programmes/<slug>`, with and without `--dry-run`; `greenlift native
  lease-fence --session <id> --cwd <worktree>`; `greenlift programme holders`
  and `launches`.

| Step | Answer |
|---|---|
| peer's pass before the lapse | `idle: nothing to start` |
| `lease-fence` while held; with the primary unreachable | exit 0; exit 27 |
| `lease-fence` on a lapsed lease nobody took | exit 0, lease renewed |
| run r1, peer's pass 9 and 10 minutes after two leases lapsed, main's build at 333190b7bc, branches pushed | `idle: nothing to start`: **the bug** |
| run r2, one lapsed ticket, main's build, `--dry-run` | `would run drained drained:t1`, a judgement run and no takeover |
| the same row of r2, this change, `--dry-run` | `would take over r2 t1 from probe-a` |
| run r1 again, peer's pass, this change, three lapsed tickets | each `taken over from probe-a (<session>)`, epoch 3 to 6, started from the pushed commit |
| peer's next pass | `idle: nothing to start` |
| old session's `lease-fence`; one with a terminal | exit 26; exit 28 |
| a real `claude` session with the plugin, as the old session | its tool call is refused: `lease lost: t1 is held by 51fc6ea1` |
| old node's pass | SIGTERM once to each of two sessions; the one with a terminal is warned |
| old node's next pass | both `DONE` reports refused; their unpushed commits are not on origin |
| new sessions' `lease-fence` | exit 0 |
| 63d7d3d99f | no `lease-fence` command (exit 2); after the lapse its peer's `--dry-run` names no takeover |

- **Two defects, both fixed here.** A pushed branch puts a ticket in flight, so
  `programme frontier` does not list it and the takeover, which read only that
  list, never saw it: it waited 24 hours for a judgement run. The pass now takes
  it from the parked branches, unless its map keeps it from starting. The drive
  also dropped the claim's `taken over from` line; it now prints it.
- **What fails without it.** In `drive/fleet/tests.rs`,
  `a_lapsed_ticket_with_a_pushed_branch_is_taken_over`,
  `a_pass_takes_over_the_free_pushed_ticket_and_leaves_the_blocked_one` and
  `a_takeover_says_the_node_and_session_it_took_the_ticket_from`.
- **Limits.** Both nodes ran on one Mac with faked host names, and their ticket
  sessions were stand-in scripts but for the two `claude` checks. The branches
  were pushed in the 63d7d3d99f run too, so that run does not isolate the takeover
  of a ticket with nothing pushed. No node was switched to `external`; the
  person's `machine.toml` was neither read nor changed. Evidence:
  `~/.claude/greenbelay/attestations/rural-nectar/`. In `r1.log` the build is
  labelled `new` throughout; until 04:58 UTC that binary was main's, before
  the first edit.
- Plan: `docs/plans/2026-12-30-takeover-from-a-pushed-branch.md`.
