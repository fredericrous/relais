---
status: active
branch: prog/follow-ups/t02-relais-reads-json-errors-on-stderr
repos: [relais]
adrs: []
ticket: greentopo:follow-ups/t02-relais-reads-json-errors-on-stderr
plan-id: p-01M9PKG0EXNB97D74806Q93WK3
---
# relais reads greentopo's --json error on stderr

## Review panel

👉 **Decide:** none — approve if relais should read greentopo 4.x's error document on stderr, 3.x's on stdout.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** stderr scanned by line, last first; detail escaped and capped; any exit outside 0/4–7 fails; real-caller test.
**Verdicts:** round 1: 4 approve-with-changes; round 2: 2 approve, 2 approve-with-changes; codex approve-with-changes; 9 carried; words 528 → 732 (×1.39); remove 0, merge 0.
📄 Full reviews: [2026-12-13-greentopo-errors-on-stderr.reviews.md](2026-12-13-greentopo-errors-on-stderr.reviews.md)

## Picture

```
greentopo resolve --json
  exit 0, 4-7 --> stdout --> verdict
  exit 1-3    --> stderr doc? --> stdout doc (3.x)? --> exit code
```

On a failure the message comes from the first stream that holds the error document.

## Goal

greentopo 4.0.0 (greentopo PR #76) writes the `--json` error document
of a failed command (exit 1, 2 or 3) on stderr and leaves stdout empty.
`parse_greentopo_output` reads only stdout, so a 4.x failure loses its
message: `ToolFailure` says `unparseable output: ""`. Read the stderr
document first, then the stdout one (greentopo 3.x), then fall back to
the exit code. This ships in a relais release before greentopo 4.0.0.

## Approach

- `crates/relais/src/context/mod.rs`: `parse_greentopo_output(exit_code, stdout, stderr)`.
  - Exits 0 and 4–7 (the verdicts): read stdout as today; stderr is
    not read, so noise there changes nothing.
  - Any other exit (1–3, and anything else, such as 124 or 137) is a
    failure, never a verdict, even with a verdict-shaped stdout. Its
    message is, in order: the first stderr line, scanning from the last
    line back, that parses as a JSON object with `"ok": false` and a
    string `error` (the document is one line, so a warning line before
    it cannot hide it); else the same document in stdout (3.x); else
    `greentopo resolve exited <code>: <first non-empty stderr line>`
    (a usage error is plain text there); else the current
    `unparseable output: <stdout>` wording.
  - A stderr line in the detail is Debug-escaped (no raw control
    character reaches a terminal) and cut to 200 characters. Only its
    first line is kept, which a test pins.
  - `ToolFailure.exit` is the process exit code, not the document's
    `exit` field.
  - The doc comment names the stream order. The caller at ~593 passes
    `&end.stdout, &end.stderr`; the existing test calls (~1473–1572) and
    the one at ~1869 (`(3, "")`, now `(3, "", "")`) are updated.
- Tests, in the same file's test module: 4.x (document on stderr, stdout
  empty) for exits 1, 2 and 3; 3.x (document on stdout, stderr empty);
  both present (stderr wins); a warning line before the document on
  stderr; a plain-text usage error (exit 2, first line in the detail); a
  10 KB line and an ANSI escape (escaped, capped); exit 137 with text on
  stderr; exit 3 with a verdict-shaped stdout (a failure); neither
  stream (the current fallback); a verdict exit with noise on stderr
  still reads stdout.
- Release note: a fragment under `changes/`.
- Release: after the merge, the next relais tag (a release already in
  flight, else one cut by `tag-release`) carries it; the greentopo
  ticket's Resolution names that version, in a greentopo docs PR.
  greentopo 4.0.0 (ticket t03, blocked by this one) is not tagged until
  that relais version is published.

## Fleet readers

- greenspotter `src/greentopo.rs`: `process::run` reports the first
  stderr line on a non-zero exit; already reads stderr. No ticket.
- greengate `crates/greengate-fleet/src/greentopo_hook.rs` (what
  `fix.rs` calls): runs `hook install` without `--json`, reads stderr
  first. No ticket.
- relais `context/guidance.rs` `run_tool` (`rules`, `relevant`,
  `candidates`): reports only `greentopo exit N` on failure and never
  read the document, so 4.0.0 changes nothing there. No change.
- `tool_versions` only records the version; relais enforces no
  greentopo minimum, and after this change it reads 3.x and 4.x alike,
  so no minimum is needed.

## Phases

- Phase 1: `crates/relais/src/context/mod.rs`, `changes/<fragment>.md`.

## Verification

- Input: stderr `{"error":"boom","exit":3,"findings":[],"ok":false}`,
  stdout empty, exit 3 → detail `boom`; the same on stdout with stderr
  empty (3.x) → `boom`; stderr `error: unexpected argument`, exit 2 →
  the detail holds that line. Checked by the new tests under
  `cargo test -p relais context::`.
- Through the real caller: a `#[cfg(unix)]` test drives
  `resolve_with_path` with a fake `greentopo` script that writes the
  document on stderr, leaves stdout empty and exits 3 (as the existing
  fake-script test near ~1852 does); the verdict's detail is `boom`. It
  fails if the caller swaps the two streams.

Rollback: revert the PR before the tag; after the tag, a fix ships as
the next version.

## Non-goals

- No change to `guidance.rs` failure messages.
- No greentopo minimum version check.

## Code review
- relais: backend, lang:rust (unix, tui left out: an internal parser; no flag, output or terminal change)

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=afcf63dd4dd5 -->
