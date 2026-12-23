---
status: done
branch: prog/fleet-orchestrator/azure-shore-actor-denials-typed-and-loud
repos: [relais]
ticket: relais:fleet-orchestrator/azure-shore-actor-denials-typed-and-loud
plan-id: p-01MAHWCJRQR6V0EWF5GB227B9M
---
# Actor denials say what they skipped

## Review panel

none — approve if a parser with no consumer yet should report skipped lines this precisely.
📍 relais · 1 phase · next: none, the last phase. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** 400 target from open lines only; counts scoped in both texts; continuation lines ignored.
**Verdicts:** round 2: 2 approve, 2 approve-with-changes; 2 carried; words 578 → 791. ⚠ codex: usage limit.

## Picture

```
gateway log line -> access line? -no-> Envoy logger line: ignored
                        |              anything else: skipped.malformed
                       yes
                        v
              this actor's SAN? -no-> not counted
                        |
                        v
      time: Absent | At(in run) -> denial? -> verified
            Unreadable ----------------> skipped.unreadable_time

denial forms: chain=denied | 403 no upstream | [egress] code=403
  clienthello, chain null, NR  -> target = destination
  400 codec_error, no authority -> target = authority of this SAN's
                                   last earlier [egress] open line
```

Every line ends verified, counted as skipped, or dropped by a named filter.

## Goal

`relais::actor_denials::read` skips no log line without saying so, keeps the
denials it did read when coverage is Unknown, gives typed reasons and a
three-state time, and counts the two refusal forms and the `bad address`
lookup that t64 measured. The map has no `## Goal anchor`.

## Phases

- [x] Phase 1 — the parser and its tests:
  `crates/relais/src/actor_denials.rs`,
  `docs/programmes/fleet-orchestrator/azure-shore-actor-denials-typed-and-loud.md`

1. **Three-state time.** `enum LineTime { Absent, Unreadable, At(DateTime<Utc>) }`.
   Absent: no `time` key, JSON `null`, or no `time=` field. Unreadable: any
   other value that is not RFC 3339 (a number included). `Absent` stays in the
   run window, as today; `Unreadable` is never in it.
   `ActorDenial.time` becomes `Option<DateTime<Utc>>`.
2. **Count what is skipped.** `struct Skipped { malformed: usize,
   unreadable_time: usize }`.
   - `malformed`: a non-blank line that is a `{` line serde cannot parse, or
     is neither an access-log form nor Envoy's own logger line (it starts
     `[YYYY-MM-DD `; 307 of 1164 real lines, never an access record). Indented
     lines after a logger line are its continuation (3 in the live log), tested
     before trimming, and are not malformed. A `{` line with no string `actor`,
     or an `[egress]` line with no `peer_san`, is malformed.
   - `unreadable_time`: a line naming the actor's SAN whose time is
     Unreadable.
   - Lines of other actors and lines outside the run window are filtered by
     design and not counted.
3. **Typed coverage.** `enum DenialCoverage { Incomplete(Skipped),
   Unknown { reason: UnknownReason, skipped: Skipped } }`;
   `enum UnknownReason { LogUnread(LogReadError), LogStartsAfterRun {
   log_origin, run_start }, NoLineForActor }`;
   `enum LogReadError { Forbidden, Failed(String) }`; `read` takes
   `Result<&str, LogReadError>`. `Display` on `DenialCoverage` gives the text;
   both the Incomplete and the Unknown text name the counts when either is
   non-zero, each with its scope: "N unrecognised lines in the gateway log (any
   actor, any time)" and "N of this actor's lines with an unreadable time".
   `Forbidden` reads "reading the gateway log was forbidden"; `Failed(why)`,
   "the gateway log could not be read: {why}".
4. **Keep verified denials under Unknown.** Only an unread log yields none.
   A line naming the SAN with an Unreadable time counts as seen for the actor,
   so it never yields `NoLineForActor`.
5. **Two new denial forms.**
   - `"leg":"clienthello"`, `chain` null or absent, `"flags":"NR"`: target is
     `destination`.
   - `"status":400`, `"details":"http1.codec_error"`, `authority` null: target
     is the `authority` of the nearest earlier `[egress]` open line (`flags=-
     up_bytes=0 down_bytes=0`) with the same SAN (the gateway writes it when
     the tunnel opens, before any request in it; checked on the live log),
     `None` when there is none. Close lines are never used.
     Lines are interleaved across actors, so the match is by SAN. Two tunnels
     of one actor open at once can cross; the doc comment says so.
6. **`bad address`** joins the failed-lookup marks.
7. **Tests** (beside the current ones): a 403 with a non-null `upstream` and
   empty `details`; an `[egress]` line with an unreadable time; malformed
   lines counted and named in the text, Envoy logger lines not; verified kept
   under each Unknown reason that has a log; the two new forms, taking the
   400's target from the right actor's line in interleaved real lines;
   `bad address` counted; a numeric `time` is unreadable and a `null` one stays
   in the window; a clienthello with `chain` absent counts; a 400 with no open
   line has target `None`; a close line of another port between the open line
   and the 400 does not change the target; an unreadable-time line counts as
   seen; the counts appear in both coverage texts.

## Non-goals

No consumer, `kubectl` call or grant (good-moon); no feature file
(sylvan-wheel); no `--tail` correction (lithe-statue). An `[egress]`-only
connection (a client that closes at once) stays uncounted, as t64 found.

## Code review
- relais: backend, lang:rust (unix, tui left out: a library with no command or output)

## Verification

| Check | Expected |
| --- | --- |
| `cargo test -p relais --lib actor_denials` | all pass |
| the parser over the live gateway log for `t64-probe/narrow-1797978747` (a throwaway test, not committed) | 400 targets `10.107.192.69:8317` twice and `10.111.133.163:22` once; clienthellos include `10.111.133.163:22` and `1.1.1.1:53`; malformed 0, unreadable 0 |
| repository gates at commit and `amont land` | pass |

Observed (2026-12-23): 31 module tests pass. Live log, `narrow-1797978747`:
400s target `10.107.192.69:8317` twice and `10.111.133.163:22` once,
clienthellos `10.111.133.163:22` and `1.1.1.1:53`, one 403
`cliproxy.cliproxy:8317`, malformed 0, unreadable 0. Commit gates pass.

## Decision log

- decided-by: agent (ADR-0080): the ticket gained a third form while the work
  ran (flat-oyster's fold): `leg":"passthrough"`, `flags":"UH"`, no status and
  no upstream counts as a denial; its target is `sni`, the name asked for,
  rather than `dialed`. Added after the panel.
- The relais run ended `blocked (env_missing)` on a test that fails without
  this change too (`a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun`); its candidate was applied and verified by hand.

## Implementation review

- implementation: approve (opus; round 1 approve-with-changes: third form, plan, names, all fixed; two deltas approve; closure delta approve-with-changes, 66k, 77 s).
- backend: approve (sonnet; pinned real lines, dropped-tunnel target, holds-until, passthrough guards all fixed).
- lang:rust: approve (sonnet; dropped-tunnel target, `Error` impl, private Skipped text all fixed).
- after the rebase onto ADR-0020: all three approve (84k, 64k, 56k); backend's low finding (a clienthello denial drops its `sni`) goes to the session report as a follow-up.
- deliberate: the flaky test leaves the ticket file; follow-ups `nomad-lava` holds it.
- deliberate: plan item 5 and the Picture name two forms; the Decision log carries the third.

## Full reviews (reference)

Round 1: backend (51k, 81 s), lang:rust (35k, 69 s), tui (20k, 23 s), unix (32k, 45 s), all approve-with-changes; all findings accepted.
Round 2: tui and unix approve; backend and lang:rust approve-with-changes, one low finding each, carried: committed tests for indented continuation lines, an indented line after no logger line, and a line with no `actor` or `peer_san`.
Codex: not run, usage limit reached.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=a428d251b821 -->
