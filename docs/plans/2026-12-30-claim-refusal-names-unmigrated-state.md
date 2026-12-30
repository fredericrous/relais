---
status: done
branch: prog/fleet-orchestrator/dusty-anvil-a-launched-ticket-session-s-own-claim-refresh-is
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/dusty-anvil-a-launched-ticket-session-s-own-claim-refresh-is
plan-id: p-01MB2RG2DTC8XMKRNC13Q4VK6T
---
# A claim refusal names relais state that was not migrated

## Review panel

📍 relais · 1 phase · 1 release · 816 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6); codex (high).
**Verdicts:** 3 approve, 1 approve-with-changes; 1 carried; words 689 → 816 (×1.18); codex 1 rejected.
👉 **Decide:** none — a programme ticket; the map's approval covers it.
**Changed by review:** the wording holds after a relais directory comes back; `rearm` stays; no lines under a state override.
📄 Full reviews: [reviews](2026-12-30-claim-refusal-names-unmigrated-state.reviews.md)

## Picture

```
session launched by relais 0.125.0
  its claim  -->  ~/.local/state/relais/claims      (live, kind work)

binary swapped to 0.129.0 at 23:37, before `greenlift migrate`
  its refresh reads  -->  ~/.local/state/greenlift/claims   (absent)

before:  exit 8  "driven by the tick"  next: set `pause` in map.md
after:   exit 8  "driven by the tick"  + relais state is also on disk
                                       next: greenlift migrate --dry-run
```

The holder check was right about the store it read; it read a store the
claim was never in.

## Goal

A launched session's own refresh passes on a tick-driven map, and a test
runs that exact path. When a refusal comes from a build whose state is not
migrated, it says so instead of advising `pause`.

## Cause

- The refused session, `1333ef89`, held a live `work` claim: the tick's
  driver `ee40a70a` created it at 22:36:10Z and handed it over at 22:36:21Z
  (`~/.local/state/relais/claims/log.jsonl`). `CLAUDE_CODE_SESSION_ID` and
  `RELAIS_SESSION_ID` both named that session, so the ids matched.
- The refusals are at 22:37:45Z and 22:39:30Z. fluent-ferry had installed
  0.129.0 at 22:37Z and put 0.125.0 back at 22:40Z. The message prefix
  `greenlift:` is the 0.129.0 binary's; 0.125.0 prints `relais:`.
- 0.129.0 reads `~/.local/state/greenlift`, which holds no `claims/`
  directory. `holds_live_work_claim` found nothing there and answered no.
- The check itself (f162's exception) ships since v0.113.0 and works: on
  0.125.0 this ticket's own launched session refreshed its claim, exit 0,
  2026-12-30.

## Behaviour

- On a machine where `GREENLIFT_STATE_DIR` is unset or empty (`migrate`
  refuses an override), the state directory in use is a `greenlift` directory
  and a real (not symlinked) `relais` directory stands beside it, a `claim`
  or `launch` refused as driven by the tick, and a `claim` refused by a
  pause, print after the refusal:

  ```
  claims are read from <home>/.local/state/greenlift
  relais state is also at <home>/.local/state/relais
  a claim made there is not seen here
  once the relais state is migrated, retry this command
  next: greenlift migrate --dry-run
  ```

  For the tick refusal these replace the `pause` advice. A `rearm` line still
  prints, after them, when the store in use holds the ticket's event (a `relais` directory
  can reappear after migration). Exit codes stay 8.
- Everywhere else the output is byte for byte what it was.
- Every other hand claim on a tick-driven map still exits 8.

## Phases

- Phase 1: the test of the launched path, and the refusal's cause
  - `crates/greenlift-core/src/paths.rs`: `relais_state_beside(dir)` returns the
    real `relais` directory beside a directory named `greenlift`, or none;
    `unmigrated_beside` uses it.
  - `crates/greenlift/src/cli/programme/claim_cli.rs`: the lines above, from
    one function; `refuse_tick_driven` prints them.
  - `crates/greenlift/src/cli/programme/take.rs`: the pause refusal prints
    them too.
  - `crates/greenlift/tests/programme_launch.rs`: a tick pass claims and
    launches on an approved map; the fake `claude` runs `programme claim` on
    its own ticket with no `--session`, using only the environment the launch
    gave it, and exits 0 with `refreshed your claim`. In the same run a claim
    under another session id exits 8. The fake records that
    `GREENLIFT_DRIVE_PASS` did not reach it, so the pass comes from the claim.
  - `crates/greenlift/tests/programme_claims.rs`: with `HOME` a scratch
    directory, no `GREENLIFT_STATE_DIR` and a real `.local/state/relais`,
    beside an existing `.local/state/greenlift` (the incident's layout) and
    without one, both refusals carry the lines and exit 8, stdout empty.
    With `relais` a symlink, or `GREENLIFT_STATE_DIR` set to a `greenlift`
    directory beside a real `relais`, each refusal's whole stderr equals
    today's text. With a held event in the `greenlift` store beside a real
    `relais`, the tick refusal keeps its `rearm --held` line.
  - `changes/claim-refusal-names-unmigrated-state.md`: the release note.
  - `docs/programmes/fleet-orchestrator/dusty-anvil-a-launched-ticket-session-s-own-claim-refresh-is.md`:
    the Resolution and `status = "closed"`.

## Verification

| Input | Expected | Actual |
|---|---|---|
| the launched-session test | own refresh 0, another session 8 | as expected |
| the launched-session test with the own-claim exception removed from the tick check in `take.rs` | fails: own refresh exits 8 | fails: left 8, right 0, `driven by the tick` |
| the unmigrated-state test on the old code | fails | fails, with the lines switched off |
| the unmigrated-state test on the new code | passes | passes |
| the built binary, scratch `HOME` holding relais state, `claim` | the five lines, exit 8 | as expected, stdout 0 bytes |
| the printed `greenlift migrate --dry-run` in that `HOME` after the refusal | not refused for a directory the `claim` made | the `claim` made none; exit 3, only because that relais orchestrator is not stopped |
| `programme_claims`, `programme_launch`, `programme_relaunch`, core tests | pass | 50, 41 and 19 pass; core 234 pass |
| `cargo nextest run --workspace` on the rebased tree | pass | 5879 pass, 0 fail, 7 skipped |

## Non-goals

- Reading claims from relais's directory. decisions:ADR-0073 moves state once
  and allows no fallback reader for a renamed product.
- Refusing every command on an unmigrated machine: agents verify worktree
  builds there (deep-prism). A guard for the tick alone is a leftover to file.
- Migrating this Mac: fluent-ferry and mild-goat hold that.

## Code review

- relais: backend, lang:rust, unix, tui

## Decision log

- 2026-12-30: name the cause at the refusal rather than block all claims on
  an unmigrated machine: a `relais` directory that came back by accident
  would otherwise stop the fleet. decided-by: agent (ADR-0080).
- 2026-12-30: relais run-663d3ae6233d7-4bf3 wrote the change and ended
  `budget_exhausted` in its verification (3792 s of the time limit, on a busy
  host). Its candidate is committed unchanged. Not done: the implementation
  review, the full suite, the ticket's Resolution.
- 2026-12-30: after the review the lines come before `rearm`, the retry line
  names the relais state, and `features/work-programme-tickets.md` says a
  refused claim names unmigrated state. The body edits follow those findings.
- 2026-12-30: rebased, the ticket's Resolution written, the `launch` Outcome
  added to the feature file and the full suite run: nothing is left of the
  "Not done" list above.

## Implementation review

- implementation-review: approve-with-changes (121k, 56 s): other-session assertion and feature line fixed; core tests run; ticket closure waits for the held run.
- backend: approve-with-changes (67k, 394 s): the same assertion, fixed.
- lang:rust (51k, 21 s) and unix (50k, 29 s): approve.
- tui: approve-with-changes (51k, 27 s): lines moved before `rearm`; retry line reworded.
- Deltas: the closing one: implementation-review approve-with-changes (55k, 37 s), suite now recorded; backend, lang:rust, unix, tui approve; tick leftover reported to the fold.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=70d2c4e1058b -->
