---
status: done
branch: prog/fleet-orchestrator/t72-transcript-lookup-reads-one-level
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t72-transcript-lookup-reads-one-level
plan-id: p-01MAG8GWGD7P9ENP6XQZ7TCT03
---
# Transcript lookup reads one level

## Review panel
👉 **Decide:** none — approved by the programme's approval (ticket session).
📍 relais · 2 phases · next: nothing, done. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** plain-id guard with tests; symlinked slugs followed by both; timing thresholds.
**Verdicts:** 1 approve, 3 approve-with-changes, codex approve-with-changes; 2 carried; words 409 → 567.

## Picture

```
before                                  after
~/.claude/projects                      ~/.claude/projects
 └─ <slug>/            read              └─ <slug>/            listed once
     ├─ <id>.jsonl     wanted                ├─ <id>.jsonl     stat: found
     └─ <id>/          read                  └─ <id>/          never opened
         └─ subagents/ read (16k dirs)
```

The picture shows that a lookup now stops at the project slugs and never opens a session's directory.

## Goal
A tick stops walking all of `~/.claude/projects` for each session transcript
it looks up, so a round is not spent listing `subagents/` directories.

## Non-goals
- The cost of reading and parsing the transcripts an import does find.
- The git calls of a pass (ticket `t60-pass-loads-the-map-once`).

## Code review
- relais: backend, lang:rust (unix, tui left out: no command, flag or output changes)

## Behaviour
- `paths::find_transcript` looks only for `<projects>/<slug>/<id>.jsonl`: one
  listing of `<projects>`, then one stat per slug. An id that is not one plain
  path component finds nothing: the guard is that
  `Path::new(&file).file_name()` equals the whole of `file` = `<id>.jsonl`
  (`Path::components` would let `a/` through).
- `Transcripts::index` lists `<projects>` and each `<slug>/`, and opens no
  directory below a slug.
- Both follow a `<slug>` that is a symlink to a directory, and both accept
  `<id>.jsonl` only when it is a file, not a directory.
- A `.jsonl` deeper than one level is no longer found (decided-by: agent,
  ADR-0080). Claude Code writes a main transcript at `<slug>/<id>.jsonl`, and
  `paths::subagent_transcripts` already assumes that layout. On 2026-12-23
  this Mac held 4,692 main transcripts, all one level down. The 3 deeper files
  the ticket counted are workflow `journal.jsonl` files under
  `<session>/subagents/workflows/`, which no lookup asks for.
- No new index for the spend reading (`cli/orchestrator.rs` `measure`, one
  `import_session` per measured session): a lookup is now about 60 stats.

## Phases
- [x] Phase 1 — one-level lookup and index, with a test each, and the doc
  comments of `find_transcript`, `transcript_at` and `Transcripts` no longer
  saying the tree is walked:
  `crates/greenlift-core/src/paths.rs`,
  `crates/greenlift-programme/src/programme/host.rs`,
  `crates/relais/src/cli/programme/launch/transcript.rs` (doc comment; also
  fix the "walks" comments in `host.rs`),
  `changes/transcript-lookup-one-level.md`
- [x] Phase 2 — merge, release, upgrade the installed relais, time a tick,
  then close the ticket:
  `docs/programmes/fleet-orchestrator/t72-transcript-lookup-reads-one-level.md`

## Decision log
- 2026-12-23 — the release-build timing of Phase 1 is measured on the released
  binary in Phase 2: a local release build did not get a host slot in hours.
- 2026-12-23 — deeper `.jsonl` files are not looked for (see Behaviour).

## Verification
- Phase 1: a test with a UUID `<id>` (`index` drops other stems) plants
  `<slug>/<id>/subagents/<id>.jsonl` and nothing one
  level down → `find_transcript` returns `None` and `Transcripts::index` has no
  path for the id. Red on the walk, green after.
- Phase 1: a test plants `<slug>/sub/x.jsonl` and a `.jsonl` outside
  `<projects>` → `find_transcript` returns `None` for the id `sub/x` and for
  the outside file's absolute path without its extension. Red without the guard.
- Phase 2: `relais usage import --session <absent uuid>` timed with the
  installed binary (before: 31.96 s and 12.78 s, load 83 to 149) and with the
  released binary → under 1 s.
- Phase 2: tick start to `spend.json` written and to the first `pass:` line,
  and the round length, from the tick pane, with the load and the number of
  sessions `measure` imports. Expected: tick start to `spend.json` under
  5 min at a comparable load; if the round stays long, the Resolution says
  what the remaining time is spent on. Before: the round
  that ended 02:00:08 on 2026-12-23 took 70 min (load about 100); the round
  started 02:01:08 wrote `spend.json` at 02:24:56 and had no pass line at
  02:32.

## Observed (Phase 1, 2026-12-23)
- `cargo test --lib -- paths:: programme::host`: 9 + 9 passed, load about 300.
- With the old walk put back in `find_transcript`:
  `a_transcript_below_a_slug_is_not_found` FAILED (8 passed, 1 failed); green
  again with the change.
- Not run: the plain-id test without its guard, and `Transcripts::index` on
  the old walk. clippy was deferred to CI by the busy host.

## Outcome
Shipped in v0.118.0 (PRs #1300, #1304). Absent-id lookup: 0.05-0.07 s. Tick
start to `spend.json`: 26 s at load 31, 112 s at load 535. The first pass line
was not captured after the release; the ticket's Resolution has the figures.
Rounds stayed long (28 min at load 31-500, 70 min at load 535-940); the cause
was not profiled.

Not obtained: a profile of the remaining round time, the first pass line after
the release (the orchestrator was stopped at 14:59) and the number of sessions
`measure` imported. t60 carries the profile and the first pass line.

## Implementation review
- implementation-review: approve-with-changes, Delta approve-with-changes (84k, 41 s; 36k, 31 s); all fixed.
- backend: approve-with-changes, Delta approve (61k; 19k); deliberate: an unreadable directory stays silent, as before.
- lang:rust: approve-with-changes, Delta approve (48k; 21k); both fixed.
- deliberate: no feature file owns `paths.rs`; a feature file is outside this ticket.

## Full reviews (reference)
- backend r1 approve-with-changes (36.8k, 41 s): deeper files, symlinks, thresholds, UUID test, stale comments, caption (rejected).
- lang:rust approve-with-changes (34.8k, 38 s): plain-id guard, UUID test id, stale comments.
- tui approve (18.8k, 19 s): guard test.
- unix approve-with-changes (30.7k, 43 s): symlinked slugs, files only.
- backend r2 approve (22.8k, 21 s): carried: a test for the symlinked slug and a directory named `<id>.jsonl`.
- codex approve-with-changes: carried: a test that records which directories each lookup lists.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=eccdb36a796f -->
