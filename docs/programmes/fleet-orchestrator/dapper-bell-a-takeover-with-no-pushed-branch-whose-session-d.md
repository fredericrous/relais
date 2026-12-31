+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a takeover with no pushed branch whose session dies at once

## Question

From sparse-daisy (greenlift PR #1828), filed by its fold.
sparse-daisy showed that, when a takeover's session dies at once and the ticket
has a pushed branch, the next pass releases the claim and salvages it from
that branch, once. A takeover of a ticket with no pushed branch whose session
dies at once was not tested. Check on the deployed primary what the next pass
does with that ticket, or name why it is not restarted.

## Look at

- sparse-daisy's Resolution (its probe table and "Limits") and its scripts in
  `~/.claude/greenbelay/attestations/sparse-daisy/`.
- lofty-bean's Resolution, for the probe-node setup.

## Answer looks like

A Resolution that records, from the primary's rows and the launch record, one
takeover with no pushed branch whose session exits at once and the next pass
after it. Never pass `--steal`. Prune the probe rows afterwards. If the
primary cannot be reached, say so and hold; do not test on fake state.

## Resolution

gist: on the deployed primary, a takeover with no branch whose session died at once was not restarted: the next pass released the claim and sent the launch to a judgement run

Done on 2026-12-31 (UTC) against the deployed `relais-primary`
(`main-9d92332@sha256:348ea1dd040081ec…`), from two nodes on this Mac,
`dapper-a` and `dapper-b`, set up as sparse-daisy's were, with a private build of
main at daad95404a linked to the relais-fabric client at 0edc574 (its two
`publish.workspace = true` lines set to `publish = false`, or the build fails).
One scratch ticket, `probe:dapper-bell/r1/t1`. `dapper-a`'s stand-in session
made no branch and stayed. Every `claude` on `dapper-b` wrote one line to stderr
and exited 1. Rows were read with a read-only `psql` transaction.

| Time | Step | Primary's row afterwards |
|---|---|---|
| 22:05:02 | `dapper-a` starts t1; no `prog/` branch anywhere | epoch 3, `dapper-a`, session d5bb4b12 |
| 22:35:40 | **`dapper-b` takes it over** after the lapse: `taken over from dapper-a`, `launched t1 c522f169`, exit 0; the session exits 1 | epoch 6, `dapper-b`, session c522f169, `running`, `attempts: 0` |
| 22:35:53 | `programme launches` on `dapper-b` | `ended`, `gone with no result; its claim is still held` |
| 22:36:00 | **`dapper-b`, next pass** | `event ended t1 -> opus 84459e9d`, no launch; lease `released: true`, fleet row unchanged |
| 22:36:30, 22:36:51 | two more passes; each judgement run dies too | `the last run failed, starting another` |
| 22:37:13 | fourth pass after the takeover | `3 runs failed … nothing starts it again`, `held t1`, exit 1; a `drained` run starts, dies and is retried once |
| 22:37:46 | `dapper-a`, real pass | `lease lost r1 t1: stopped d5bb4b12; dapper-b holds the ticket` |
| 22:38:19 | `dapper-a`, next real pass | report refused, `r1 t1 is on dapper-b`; nothing starts |

- **Answer.** The next pass does not restart the ticket. It releases the claim
  and starts one judgement run. The direct restart needs an unmerged branch for
  the ticket (`Pass::salvage`, `drive/holds.rs`), and there is none. The death
  is one counted hold (`counts: true`, no `salvaged`).
- **When the judgement run also dies**, it is tried 3 times, then
  `session_given_up` and `ticket_held` (`pushed: null`) go to `events.jsonl`.
- **The peer does not take it either.** The row still says `running` on
  `dapper-b` and its hold was released, and a released hold is never open to a
  takeover (`tick::open_to_takeover`). `dapper-a` leaves it to `dapper-b`.
- **Against sparse-daisy** (pushed branch): there the same next pass released
  the claim and started the ticket again from the branch.
- **Not tested.** What a working judgement run decides: the stand-in died every
  time, so no relaunch, close or hold was chosen by a model. `rearm --held` was
  not run. Both nodes ran on one Mac with faked host names. No `--steal`;
  this Mac's own `machine.toml` was neither read nor changed.
- **One wrong line.** `dapper-a`'s refused report says `its commits stay
  unpushed on local branch prog/r1/t1`; the stand-in creates no branch, and the
  checkout listed `main` alone.
- **Probe rows.** `dapper-a`'s stand-in was stopped by its own pass, then one
  lease row, one fleet row and two beats were deleted in one transaction; the
  other 34 lease rows and 3 fleet rows hashed the same before and after.
- **Evidence.** `~/.claude/greenbelay/attestations/dapper-bell/`, on the Mac.
