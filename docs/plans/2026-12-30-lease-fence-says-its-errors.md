---
status: done
ticket: relais:fleet-orchestrator/muddy-ermine-the-plugin-lease-fence-reports-the-errors-it-swa
branch: prog/fleet-orchestrator/muddy-ermine-the-plugin-lease-fence-reports-the-errors-it-swa
repos: [relais]
adrs: [ADR-0122]
plan-id: p-01MB2B5AW5N97Y94QENESKBVT7
---
# The lease fence says its errors

## Review panel

📍 relais · 1 phase · 610 words · next: implement phase 1. Panel: backend, lang:typescript, tui, unix (sonnet); codex (high).
none — approve if one log line per kind of failure is the right noise level.
**Changed by review:** lines keyed by cause kind; the usage error itself is shown; a real-`$` test of the wiring.
**Verdicts:** 2 approve, 3 approve-with-changes; 3 carried; words 467 → 610 (×1.31), test cases, kept (decided-by: agent).
📄 Full reviews: [reviews](2026-12-30-lease-fence-says-its-errors.reviews.md)

## Picture

```
tool.call -> fence.check
  exit 0 / 26 / 27 / 28         as today
  other exit, no spawn, timeout,
  no directory, thrown effect   -> $.ui.log("lease not checked: <cause>")
                                   and the call runs, as today
```

A check that fails still lets the call run; it now leaves one line saying why.

## Goal

From jade-grouse (PR #1634): `claude-plugin/hooks/lease-fence.ts` lets a tool call
run when its check fails, in the `default` branch and three `catch` blocks, and says
nothing. A ticket session can then work on a lease nobody confirmed with no trace of
the cause. Each of these paths says what failed.

## Behaviour

1. **The line.** `greenlift · lease not checked: <cause>; the tool call runs, the next
   one asks again`. It is one line whatever the cause holds: ANSI escapes are removed,
   each whitespace run becomes one space, `escapeDisplay` (`consent.ts`) escapes the
   rest, and the text is cut at 160 characters with `…`. Causes:
   - any other exit: `greenlift native lease-fence exited <code>: <stderr line>`, the
     last line starting `greenlift: `, else the first non-blank one (a usage error of
     an older binary, or a panic, names itself there); without stderr, no `: …`;
   - the command did not run or timed out: `greenlift native lease-fence did not
     run to its end: <error message>`;
   - the session has no known directory: `this session's directory is not known`;
   - the environment or the clock could not be read: `<error message>`.

   A toast that throws on exit 28 comes after the lease time is recorded, so its line
   is `greenlift · lease warning not shown: <the warning>; the tool call runs`.
2. **Where.** `$.ui.log`: a dim transcript row and the debug log, not sent to the
   model. A toast is gone in 4 s, and a launched session usually has nobody watching.
3. **How often.** A failed check is asked again on every tool call, so a line is said
   once per session per 30 minutes (`CONFIRM_MS`) for each kind of cause (each exit
   code, did not run, no directory, environment, clock), whatever its text. With no
   session id or no time to compare, it is said once per kind per module load.
4. **Unchanged.** Which calls run and which are denied, on every exit. A `log` that
   throws is swallowed: the fence never throws.

## Phases

- [x] Phase 1: the lines and their tests. `claude-plugin/hooks/lease-fence.ts`,
  `claude-plugin/hooks/fx.ts` and `claude-plugin/hooks/register.ts` (the `log`
  effect), `claude-plugin/tests/lease-fence.test.ts`, `docs/cli.md` (the lease-fence
  paragraph), `changes/lease-fence-says-its-errors.md`

## Verification

- `make plugin` → validate passes and every test passes. New tests: each cause of
  Behaviour 1 gives its exact line and lets the call run, a clap usage error and a
  multi-line 5000-character message included; the same kind twice, with another text,
  says one line, again after 30 minutes; two alternating kinds say one line each; a
  throwing environment or clock, called twice, says one line; a throwing toast says its
  own; a `log` that throws lets the call run; exits 0, 26, 27 and 28 log nothing. One
  test on the real `$`, with `on('ui.log', …)`, gets the line.
- Mutation: with `lease-fence.ts` from `origin/main`, every new test that expects a
  line fails; with `log` removed from `register.ts`, the real-`$` test fails. Restored.
- Piloted: `claude -p --plugin-dir claude-plugin` with `GREENLIFT_SESSION_ID` set, no
  `greenlift` on PATH, `--debug-file`, two tool calls → the debug log holds the
  line once and both calls ran.

## Non-goals

- Denying a call on a failed check: ADR-0122's fence lets it run.
- The Rust command and its messages, and `catch` blocks in other hook modules.

## Code review
- relais: lang:typescript

## Outcome

- `make plugin` (validate and the suite) → passed in the relais run; again on the final
  code: 675 passed, 0 failed.
- Mutation, `lease-fence.ts` from `origin/main` → 12 tests fail, each one that expects a
  line; `log` removed from `register.ts` → `on the real $, a failed check logs its line
  and the call runs` fails. Both on a scratch copy.
- Piloted, no `greenlift` on PATH, two Bash calls → both ran (`one`, `two`); the debug
  log holds the line once: `$.ui.log: greenlift · lease not checked: greenlift native
  lease-fence did not run to its end: … Executable not found in $PATH: "greenlift"; the
  tool call runs, the next one asks again`.
- relais run `run-663d069c94cb7-7603`: accepted, one attempt.

After a rebase onto PR #1670, which gave the fence its owner, the rule sits in
`features/share-state-between-nodes.md`; the duplicate in `work-programme-tickets.md` is gone.

## Implementation review

- implementation-review (opus): approve after two deltas; 4 findings fixed (plan closed, the real-`$` test, two wordings); 162k, 114 s.
- lang:typescript (sonnet): approve after one delta; 3 findings fixed (`say`'s parameter, `FailureKind`, the test); 76k, 37 s.
- deliberate: `claude-plugin/hooks/fx.ts` stays out of the feature map, since every hook shares it.

<!-- panel: repos=relais adds= reviewers=backend,lang:typescript,tui,unix body-sha=8e158bcc2868 -->
