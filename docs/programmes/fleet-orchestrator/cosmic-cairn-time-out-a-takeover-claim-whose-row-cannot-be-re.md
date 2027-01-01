+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# time out a takeover claim whose row cannot be read back on the deployed primary

## Question

Filed from the answer of [mystic-rabbit](mystic-rabbit-a-timed-out-takeover-whose-row-cannot-be-read-ba.md) (greenlift PR #1861, merged as 85ac029557). Its four drive tests use the in-memory primary; no real `programme claim` was timed out against the deployed one while its row read-back failed. Check that the kept hold lapses, that no claim file stays on the node, and that another node then starts the ticket.

## Look at

- mystic-rabbit's Resolution and `settle_lost_takeover` in `drive/fleet.rs`, with the `Pass::drop_claim_file` path in `drive/steps.rs`.
- sparse-boot's Resolution, for how a real takeover claim is timed out on the deployed primary with probe rows.

## Answer looks like

A Resolution that records one real takeover claim timed out on the deployed primary while the row read-back fails: the hold is kept and lapses at its 30 minutes, no claim file remains on the node, and a peer then starts the ticket. Use probe rows and prune them afterwards. Never pass `--steal`. If the primary cannot be reached, say so and hold.


## Resolution

gist: with its row read-back cut on the deployed primary, a timed-out takeover claim kept its hold for 30 minutes and left no claim file, then a peer started the ticket.

- **What ran.** The deployed `relais-primary`
  (`main-9d92332@sha256:348ea1dd040081ec…`, 0 restarts), from three nodes on
  this Mac, `probe-a`, `probe-b` and `probe-c`, on 2027-01-01: a private build
  of origin/main (45d38b8466) linked to the relais-fabric client at 0edc574,
  two scratch programmes `r1` and `r2` under the key `probe:cosmic-cairn`,
  stand-in ticket sessions, set up as sparse-boot's were. `probe-a` started
  each `t1`; the leases lapsed by their own 30 minutes; `probe-b`'s
  `programme drive` took each over and its `programme claim` child reached the
  300 s wall. No `--steal`.
- **How the read-back failed.** A library loaded into `probe-b`'s processes
  stops the `programme claim` for good, as sparse-boot's did, and once it has
  stopped, refuses the drive's sends to the network. The primary, the grant,
  the clear and the wall were real; the outage was simulated on the node.
- **The drive.** Both passes printed `may have been taken over from probe-a
  (…): the claim did not answer and the primary was not read`, then `next:
  check the primary, then greenlift programme holders`.

| Claim stopped | Claim file of `probe-b`, claim hung | After the pass |
|---|---|---|
| `r1`: at the claim file's rename, before it printed | no `t1.toml` yet, only its staging file | no `t1.toml`; the staging file `.t1.toml.greenlift-<pid>-0` stays |
| `r2`: done, its lines printed, never exiting | `t1.toml` | gone |

- **The hold.** Both were kept: `programme holders` listed `probe-b`'s two
  holds, 11:05:28Z to 11:35:28Z, and a `--dry-run` of `probe-c` at 11:10 said
  `idle: nothing to start`. Both rows had their session cleared and still
  named `probe-a`.
- **The lapse.** At 11:35:47Z `programme holders` said `no holds`, and
  `probe-c`'s next `programme drive` of each programme claimed `t1` and
  launched it from its branch (`its recorded start never ran`).
- **The staging file.** It is no claim file: the claim store reads only
  `*.toml`. A claim killed between writing it and renaming it leaves it behind.
- **Probe rows.** Two lease rows, two fleet rows and three node beats were
  deleted in one transaction; the listing after is empty, and the other 34
  lease rows and 3 fleet rows hashed the same before and after. Evidence and
  the delete script: `~/.claude/greenbelay/attestations/cosmic-cairn/`, on the
  Mac.
