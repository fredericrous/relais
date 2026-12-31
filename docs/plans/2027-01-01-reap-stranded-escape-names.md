---
status: active
branch: prog/fleet-orchestrator/chalky-lodge-headless-reap-and-stranded-prints-escape-control
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/chalky-lodge-headless-reap-and-stranded-prints-escape-control
plan-id: p-01MB75CGD3VPM7DZFVMYK83QVH
---
# Reap and stranded prints escape names

## Review panel

📍 relais · 1 phase · 631 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve-with-changes; 3 carried; words 449 → 631 (×1.41).
👉 **Decide:** none — approve if escaping the names greenlift puts on the line is enough.
**Changed by review:** causes on `stranded:` lines escaped; a stricter end-to-end test; dedup on the raw line.
Seats also: codex (gpt), approve-with-changes, 1 carried.

## Picture

```
 dir name "al\npha<ESC>"
      |
      v
 reap / stranded print --> holders::escaped --> stderr, one line
                                                "al\npha\u{1b}"
```

The name is escaped on its way to stderr, so it stays on one line.

## Goal
A repository or map directory name holding a line break or an ESC cannot split or recolour a `greenlift: reap` or `greenlift: stranded:` stderr line where greenlift itself puts the name on it (a name repeated inside an error cause or note body is nutmeg-bison's). The names print through `holders::escaped`, as `headed_lines` already does for its heads.

## Non-goals
- The multi-line bodies of notes and error causes (git stderr, forge errors): ticket nutmeg-bison. A cause already printed on a `greenlift: stranded:` line is escaped with that line.
- The stdout listing of `programme stranded` and the text report of `programme reap`.
- Any change to what a name without control characters prints. One exception: a cause carried inside a `Context::say` line (shared state unread) has its line breaks and tabs spelled out.

## Code review
- relais: lang:rust, unix

## Behaviour
- `programme stranded`: every line `Context::say` prints (`greenlift: stranded: <line>`) is escaped whole, so it stays one line. It carries the repository name, sometimes a branch and an error cause.
- `say_failure` escapes its whole first line (`<repo> [<branch>]: <cause line>`) and, separately, the `next:` command, keeping the newline between them; `say_causes` escapes its whole `greenlift: stranded:` line, cause included. The command of a pathological name stays one line and is no longer runnable as pasted; when escaping changed it, the line ends with `  # escaped, not runnable as pasted`.
- The other `greenlift: stranded: <repo>` lines of `stranded/repository.rs` (claim read error, launch-records error, `say_causes`, its `next:`) escape the repository name, the branch, the slug; the fence-marker path, which holds the slug directory, is escaped too, as is the whole `skipped launch record <entry>` line, whose record path holds it as well.
- `programme reap`: the slug is escaped in `ProbeFailure::line`, in the `launches <slug> …` error of `read_launches` and in the `launches <slug> interrupted` line. The skipped-map path of "too many open files" is escaped.
- The other `reap <slug>` prints already go through `note_lines` (brave-hazel), which escapes its head.

## Phases
- [ ] Phase 1 — escape the names at each print site, moving each inline `say` format that changes into a pure line builder that the site calls, and test each builder with `\n`, `\r` and ESC: `crates/greenlift/src/cli/programme/reap.rs`, `crates/greenlift/src/cli/programme/stranded.rs`, `crates/greenlift/src/cli/programme/stranded/repository.rs`, `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`, `crates/greenlift/tests/programme_stranded.rs`; a fragment `changes/reap-stranded-escape-names.md`.

## Decision log
- 2027-01-01 — escape the whole `Context::say` line rather than each of its five callers, because a later caller is then covered. decided-by: agent (ADR-0080).
- 2027-01-01 — the `next:` command is escaped with the same escape, not ANSI-C quoted, because the ticket asks for whole lines through that escape. decided-by: agent (ADR-0080).

## Verification
- `cargo test -p greenlift --bin greenlift programme::reap` and `programme::stranded`: each extracted line builder, given a name holding `\n`, `\r` and ESC, returns one line with `\n`, `\r`, `\u{1b}` spelled out.
- `cargo test -p greenlift --test programme_stranded`: a dry run over a repository whose directory name holds `\n`, `\r` and ESC prints no raw ESC or `\r` on stderr, every non-empty stderr line starts with `greenlift:` or `next:`, and at least one `greenlift: stranded:` line holds the name with `\n`, `\r`, `\u{1b}` spelled out. The test fails on the code before the change.
- The built binary run by hand on such a scratch repository shows the same.
- `reap`: for each inline print site (`too many open files`, `launches <slug> interrupted`), the line comes from the tested builder; a search of `reap.rs` for `{slug}` and `display()` inside `say(` finds no unescaped repository or map name.

## Full reviews (reference)

Round 1, all approve-with-changes: backend (4 findings, 59k, 45 s), lang:rust (3, 57k, 43 s), tui (3, 48k, 53 s), unix (3, 48k, 58 s). Applied by plan-apply; tui#1's rename instruction replaced by the "not runnable" comment (decided-by: agent, ADR-0080).

Round 2, all approve-with-changes, carried into implementation: test the `next:` suffix present and absent; the `say_failure` builder returns two lines; the "unchanged output" exception also covers `say_failure` and `say_causes` causes, and the claim-read and launch-records lines are escaped whole.

Codex: approve-with-changes, one medium, carried into implementation: deduplicate (`say_once`, `say_causes`) on the raw line and escape only what is printed.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=1c6639bb5c88 -->
