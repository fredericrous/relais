+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a lapsed hold resumes and releases with its epoch on a real primary

## Question


On a real shared primary, check that a lapsed hold can be resumed and then
released with the resumed epoch. Needed before any node goes `external`; the
tests so far run on a `FakeState`.

Filed by the fold of flat-candle (PR #1594), from its leftovers.

## Look at

- `crates/greenlift/src/shared_state/tick.rs`: `renew`, `give_back_lease`.
- [flat-candle](flat-candle-renew-answering-lost-drops-the-lease-it-resumed.md).

## Answer looks like

A run against the deployed primary: lapse a hold, resume it, release it with
the resumed epoch; the row ends released. Facts and commands in the Resolution.

## Resolution

gist: on the deployed primary, a hold that lapsed by its own 30 minutes is resumed, then released with the resumed epoch; the row ends released.

- **What ran.** The deployed `relais-primary` on the homelab, image
  `main-9d92332`, pod `relais-primary-bb86b4b5b-kk9bc`, 0 restarts during the
  run. A throwaway binary on the Mac linked `greenlift` at 32a8e023f8 (with
  flat-candle's fix) to the relais-fabric client at 0edc574 and used the Mac's
  operator certificate. It called `hand_over`, `renew` and `release` of
  `shared_state/tick.rs` and the client's own `resume` and `release_ticket`.
  No clock or table was touched: the holds were taken 2026-12-29 11:06:37Z
  and left alone for 31 minutes, past their 1800 s.
- **Lapsed.** At 11:37:37Z by the primary's clock the four rows read 60 to 61 s past
  their expiry, each still naming its holder.

| Row | Step after the lapse | Answer |
|---|---|---|
| `renew-release`, epoch 1 | `release_ticket` without a resume | `LeaseLost`, epoch 1 |
| | `tick::renew` | `Renewed`; live for 1800 s, epoch still 1 |
| | `tick::release` | `Released`; `hold` is `None` |
| `stale-epoch`, claimed twice by one session, epoch 2 | `resume` with the epoch 1 lease | epoch 2 |
| | `release_ticket` with epoch 1 | `LeaseLost` |
| | `release_ticket` with the resumed epoch 2 | released; `hold` is `None` |
| | `resume` after that release | `LeaseLost` |
| `release-lapsed`, epoch 1 | `tick::release` alone, which resumes first | `Released`; `hold` is `None` |
| `other-node`, its record names a peer's session | `tick::renew` | `Lost`; the resumed hold is given back, `hold` is `None` (flat-candle) |

- **The epoch.** A resume after a plain lapse keeps the epoch. It changes only
  when the same holder claimed again, and then only the epoch `resume` answered
  releases the row, which is why `tick.rs` releases with the resumed token.
- **Limits.** Nothing took a lapsed row over during the run, and no task scope
  was set. No node was switched to `external`.
- **Built how.** The relais-fabric client pins relais v0.124.0 and does not
  compile against `greenlift` main as it is: the crate was renamed, and two
  matches in `crates/client/src/fleet.rs` lack `ResourceId::Decision`. The scratch copy
  changed those and nothing else of the client's source.
- **Left on the primary.** Four released leases and three records under the
  repository key `probe:homely-frost`, slug `run-2026-12-29`, which no map uses.
- **Evidence.** The probe's source and its output, on the Mac:
  `~/.claude/greenbelay/attestations/homely-frost/` (`main.rs`, `run.log`). It
  ran as `probe run-2026-12-29`, with `~/.config/relais/primary.env` exported.
