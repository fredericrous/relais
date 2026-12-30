+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a launched ticket session's own claim refresh is refused as driven by the tick

## Question

Seen on 2026-12-29 by the launched ticket session of
[pine-castle](pine-castle-prune-the-seven-probe-rows-stoic-brick-left-on-t.md)
(greenlift PR #1652). `relais programme claim` refused it twice with exit 8
(`fleet-orchestrator is driven by the tick`), though the claim file named that
session and the launch brief and the ticket protocol both say a session's own
claim refreshes it (f162's exception: a session holding a live work claim on
the same ticket goes on). The installed build printed `greenlift 0.129.0`.

Why does the holder's refresh fail on a launched session, and what makes it
pass? Reproduce it (a tick-launched session on a tick-driven map running
`claim` on its own ticket), fix the cause, and add a test of that exact path.

## Look at

- `crates/greenlift/src/cli/programme/take.rs` (the `tick_driven` /
  `permitted` / `holds_live_work_claim` check) and `holds_live_work_claim`:
  which session id it compares (the environment the launched session sees vs
  the id the claim file names), and whether the claim counts as live
  (`WORK_HOLD_SECS`, kind `work` vs the driver's claim handed through `--steal`).
- Whether the installed 0.129.0 build carries this check at all (the version
  the session ran vs the release that added f162's exception).
- `crates/greenlift/tests/programme_claims.rs` around the `is driven by the
  tick` cases.

## Answer looks like

The cause named with evidence, a fix, and a test where a launched session's
own claim refresh on a tick-driven map exits 0; every other hand claim there
still exits 8.

## Resolution

gist: the holder check works; the refusing binary read a state directory that was not migrated, and the refusal now says so

- **Cause.** The session `1333ef89` held a live `work` claim, handed to it by
  the tick's driver at 22:36:21Z on 2026-12-29
  (`~/.local/state/relais/claims/log.jsonl`). At 22:37Z another ticket
  installed 0.129.0, which reads `~/.local/state/greenlift`; that directory
  held no claims, so the check found none. The two refusals, at 22:37:45Z and
  22:39:30Z, carry the `greenlift:` prefix only that build prints. 0.125.0 was
  back at 22:40Z.
- **Ruled out.** The session ids matched, the claim was live and of kind
  `work`, and f162's exception ships since v0.113.0. On 0.125.0 this ticket's
  own launched sessions refreshed their claim, exit 0, on 2026-12-30.
- **Fix.** The holder check is unchanged. A `claim` or `launch` refused by the
  tick, and a `claim` refused by a pause, now name both directories and print
  `next: greenlift migrate --dry-run` when a real relais state directory stands
  beside the default greenlift one. It still exits 8: claims are not read from
  the relais directory, since decisions:ADR-0073 moves state once with no
  fallback reader. The refresh passes once the state is migrated.
- **Test.** `a_session_the_tick_launched_refreshes_its_own_claim_and_no_other_session_may`
  in `crates/greenlift/tests/programme_launch.rs`: the launched session's own
  claim exits 0, another session's exits 8. It fails with the exception removed.

Plan: `docs/plans/2026-12-30-claim-refusal-names-unmigrated-state.md`.
