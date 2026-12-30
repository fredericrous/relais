---
status: done
branch: prog/fleet-orchestrator/ashen-garlic-stranded-and-list-print-later-lines-of-a-multi-l
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/ashen-garlic-stranded-and-list-print-later-lines-of-a-multi-l
plan-id: p-01MB44B8YHSYMZSTPT7GRC0TZC
---

# Listed notes share one line rule

## Review panel

👉 **Decide:** none — approve if one shared line rule for all listed notes is the whole fix.
📍 relais · 1 phase · 407 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6). Codex: approve-with-changes, 1 carried.
**Changed by review:** six commands driven by the test; two note fixtures; Non-goals name the other callers.
**Verdicts:** 3 approve-with-changes, 1 approve; 3 carried; words 333 → 407 (×1.22).

## Goal

A programme command that prints a note spanning several lines heads every line with `greenlift: `, not only the first. The ticket names `resolve_dir`, `stranded` and `list`; the same loop is in `next`, `reap` and `waits`, so they are fixed with it.

## Non-goals

- Error lines (`greenlift: {path}: {error}`) and warnings keep their form.
- `take.rs` plan-holder notes, `reclaim.rs` report notes, and the lines `session.rs` or `repos.rs` print themselves are not touched. Every command that reads through `resolve_dir` (session, launch, claim, render and others) gets the rule for its resolution notes.
- No change to what a note says, to stdout or to an exit status.

## Code review

- relais: backend, lang:rust, unix (tui left out: same text, only the head is added to later lines)

## Picture

```
note "a\nb"  ──▶  check.rs: listed_lines  ──▶  greenlift: a
                  ▲                            greenlift: b
                  └ load_listed, resolve_dir, list, stranded,
                    next, reap, waits
```

Seven callers hand their notes to one function, which heads each line.

## Behaviour

Every note printed on the seven paths goes through one function in `check.rs`, with the rule `load_listed` already has: split on `\n` and `\r`, drop blank lines, head each line with `greenlift: `. A one-line note prints byte for byte as before. `waits` keeps its repository name: the note it hands the function is `<repo>: <note>`, so the name is on the first line only.

## Phases

- [x] Phase 1 — route the note loops through the shared rule, with a test that drives the binary on a multi-line note for `frontier` (`resolve_dir`), `stranded`, `list`, `next`, `reap` and `waits`: `crates/greenlift/src/cli/programme/check.rs`, `crates/greenlift/src/cli/programme/list.rs`, `crates/greenlift/src/cli/programme/stranded.rs`, `crates/greenlift/src/cli/programme/next.rs`, `crates/greenlift/src/cli/programme/reap.rs`, `crates/greenlift/src/cli/programme/waits.rs`, `crates/greenlift/tests/programme_claims.rs`, `changes/listed-notes-every-line.md`, `features/work-programme-tickets.md`

## Decision log

- 2026-12-30 — `next`, `reap` and `waits` are included, because they print the same `Listed::notes` with the same loop (agent, ADR-0080).
- 2026-12-30 — the `programme list` scenario in `features/work-programme-tickets.md` says every note line is headed: a visible behaviour of that command (agent).

## Verification

- Phase 1: a linked worktree whose directory name holds a newline (the repository path holds none, so no error line is involved) yields a `skipped` or set-aside note, then `frontier`, `stranded`, `list`, `next`, `reap` and `waits` (where the repository name heads the first line only) through the built binary → the note's second line appears on stderr as `greenlift: <that line>` (the assertion fails before the change), and no stderr line is that line without the head → 2026-12-30: with the change both `heads_every_line` tests pass; with the six source files at 17b1d7c3b8 both fail, the continuation line printed bare
- Phase 1: `cargo test -p greenlift` for the touched test targets → pass → 2026-12-30: after the rebase `programme_claims` 56 passed, clippy on `greenlift` (all targets) clean

## Outcome

The change is implemented and verified on this branch. A first session held it: relais run `run-663de62fd2785-10ceb` ended `cancelled` (the worker hit its wall time with its tests queued for a build slot), and its candidate was committed with two test expectations fixed by hand (`reap`'s summary line, `waits`' "no open ticket" line). The relaunched session rebased it onto `origin/main` (one conflict in `programme_claims.rs`: both sides appended tests, both kept), verified it again and closed the ticket, with no new relais run.

## Implementation review

- implementation-review: approve-with-changes, then delta approve-with-changes; both findings are these plan records, fixed here (122k 51 s, 30k 19 s).
- backend: approve-with-changes, delta approve; wording narrowed; `deliberate:` `resolve_dir`'s view note has no own test (66k, 58k).
- lang:rust: approve (52k, 26 s). unix: approve (49k, 24 s). The first session's round on the unrebased tree also passed.

## Full reviews (reference)

Round 1: backend, lang:rust, tui, unix, each approve-with-changes (44k, 56k, 40k, 41k tokens).
Round 2: backend, lang:rust, tui approve-with-changes; unix approve (43k, 48k, 42k, 32k).
Carried into implementation: two fixtures, one `skipped` note from a broken linked worktree for `stranded`, `list`, `next`, `reap` and `waits`, one set-aside note for `frontier`; run `frontier` with the programme directory and the other five without one.
Codex: approve-with-changes; carried: assert each note block whole and in order, first line included, with stdout and exit status.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=abc37380a144 -->
