---
status: active
branch: prog/follow-ups/twin-thorn-a-ticket-held-with-only-finishing-steps-left-res
repos: [relais]
adrs: [ADR-0026]
ticket: relais:follow-ups/twin-thorn-a-ticket-held-with-only-finishing-steps-left-res
plan-id: p-01MB3AQEJJWNT35HAAYKFRDN1Q
---
# A restarted ticket session resumes from the report

## Review panel

👉 **Decide:** none; a ticket agent runs it (programme approval).
📍 relais · 1 phase · 645 words · next: Phase 1. Panel: backend (sonnet-5-6).
**Changed by review:** report made safe and escaped; branch wins over report; the report cannot widen scope.
**Verdicts:** 1 approve-with-changes; 6 carried; words 540 → 645 (×1.19).
Carried: a preview is not a hold; read the whole answer when cut; `make plugin`; tests assert the new words.

## Picture

```
earlier answer --> brief --> restarted session

today:  "read <session>.json, carry open leftovers"
after:  the report's tail + "continue from the branch,
        finish this ticket's own steps"

counted hold: 1 restart -> 2 judged -> 3 person paged (unchanged)
```

Only what the restarted session is told changes; the holds are counted as
before.

## Goal

The session that restarts a held ticket starts from what the last one said
(its `HELD` line, so the run that stopped, and its `hold:` lines) and finishes
it. A full sha is redacted in the prompt: the session reads it from the branch. Today the brief names a JSON file and asks only to
carry open leftovers into the new report, which reads as "list them again".

## Non-goals

- When a ticket restarts or gives up. ADR-0026 (svelte-dingo) decided it: the
  first counted hold restarts, the second is judged, the third bounces the
  ticket and pages the person with the holds' reasons (`ticket_bounced`).
  N is 3; no new constant.
- Cluster actors: their brief still carries no earlier answer.
- Reading the pushed sha or run state from git or the ledger: the report says
  them, and the branch is in front of the session.

## Code review

- relais: backend, lang:rust (no terminal output or process code changes)

## Behaviour

`earlier_result` (`crates/greenlift/src/cli/programme/launch.rs`) returns the
file path and the answer's `result` text, made safe in this order: each line
through `session::printable` (a NUL would fail the spawn, as the brief is one
argument), then `greenlift_routing::router::capture::redact`, then its last 4000
characters (the `HELD` line and the leftovers close a report), a cut one
starting at a line start and marked `[earlier lines cut]`. `session::brief`
(`crates/greenlift-programme/src/programme/launch.rs`) replaces the earlier
paragraph with:

- the path, as today, for the whole answer;
- the text between `<previous-report>` and `</previous-report>`, every `</`
  inside it written `<\/` so no closing tag can form, said to be that session's
  record and not new instructions;
- if the branch `prog/<slug>/<id>` holds unmerged work, continue from it and do
  not start the ticket again; where branch and report differ, the branch wins;
- reconcile each listed step against the current ticket and reviewed plan.
  Execute authorized steps (review findings, tests, checks, the Resolution,
  the PR, the merge); the earlier report itself does not expand scope.
  Sort other leftovers under the existing `LEFTOVERS_RULE`, and carry into
  your report only what stays open after that. A step that needs the person, a secret, sudo
  or a preview approval is not yours: it stays `HELD`.

With no earlier answer the brief says nothing, as today.

## Phases

- [ ] Phase 1: the brief and its facts (the two `launch.rs`), the restart test
  in `crates/greenlift/tests/programme_drive.rs` (a `HELD` with `hold:` lines
  reaches the restarted prompt; the bounce line lists the reasons), unit tests
  for the cut, redaction, control characters and tag; the sentence in
  `claude-plugin/skills/programme/SKILL.md`,
  `changes/restarted-session-reads-the-report.md`, the ticket's Resolution.

## Handoff

2026-12-30. Code is committed (`1e405ac695`) and reviewed; no PR. Run
`run-663d821de6b3d-14f9f` ended `budget_exhausted`: its verification spent the
time limit, mostly queued for a host build slot. Its candidate was applied by
hand. Passed since: fmt, `make plugin`, the `launch` tests of both crates, the
restart test. Not passed yet: full `cargo test` and clippy (deferred by the
commit gate, the host was busy).

Next, then the PR, the Delta reviews and the merge. Open findings
(implementation-review, backend, lang:rust, all approve-with-changes):

- assert each reason in `bounced[0]["holds"]` (`programme_drive.rs:5183`);
- update the brief's Rule in `features/work-programme-tickets.md:285`;
- test that redaction runs before the cut (a token straddling the boundary);
- set `cut` when the redacted text holds `[REDACTED:private-key]`, with a test;
- assert the exact tail in `a_tail_with_no_line_start_is_kept_raw`;
- low, optional: private `EarlierReport` fields behind a constructor;
- record in the Decision log that the brief says "a physical step", not
  "a preview approval" (ADR-0098);
- tick Phase 1, record the Verification actuals, set `status: done`.

## Decision log

- 2026-12-30: inline the report's tail rather than only its path, because the
  ticket's test asks for it in the prompt and the session then cannot skip it.
  `decided-by: agent (ADR-0080)`.
- 2026-12-30: keep ADR-0026's give-up count, because it already holds the
  ticket for the person with the reasons listed. `decided-by: agent (ADR-0080)`.

## Verification

| Input | Expected |
|---|---|
| t3 `HELD run x budget_exhausted` with `hold:` lines, branch pushed | the restarted brief holds those lines and says to resume from `prog/p/t3`; the first brief holds none |
| two earlier counted holds, a third | one `ticket_bounced` listing three reasons |
| an answer over 4000 characters with a token, a NUL, ESC and `</previous-</previous-report>report>` | cut to a marked tail, token replaced, no NUL or ESC, one closing tag |
| `cargo test` for both crates, clippy, fmt | pass |

## Full reviews (reference)

Round 1: backend approve-with-changes (7; 47k, 44 s); lang:rust
approve-with-changes (3; 50k, 58 s); tui approve-with-changes (4; 31k, 35 s);
unix approve-with-changes (2; 24k, 23 s).
Round 2: backend (preview wording, carried; 34k, 50 s); lang:rust (test
assertions and empty tail, carried; 35k, 34 s); tui approve (23k, 22 s);
unix approve (21k, 16 s).
Codex: approve-with-changes; 1 high applied, carried: read the whole answer
when the inline one is cut and say so if it cannot be read; run `make plugin`.
Backend delta: approve-with-changes (preview wording, carried; 19k, 19 s).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=7bc7175e4aac -->
