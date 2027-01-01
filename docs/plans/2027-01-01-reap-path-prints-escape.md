---
status: active
branch: prog/fleet-orchestrator/plucky-jar-reap-path-prints-escape-control-characters
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/plucky-jar-reap-path-prints-escape-control-characters
plan-id: p-01MB8E37HFDB1HZFH9F3AB53QG
---
# Reap path prints escape paths

## Review panel

📍 relais · 1 phase · 510 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 3 approve-with-changes, 1 approve; 0 carried; words 362 → 510 (×1.41).
👉 **Decide:** none — approve if escaping these four messages is enough.
**Changed by review:** four print sites named; the line-feed parser cut recorded as a non-goal.
Seats also: codex (gpt), approve-with-changes, 1 carried.

## Picture

```
 path "al\npha<ESC>/..."
        |
        v
 reap.rs / give_back.rs --> load::shown_path --> one line
                                                 "al\npha\u{1b}/..."
```

The path is escaped where the message is built, so the line stays whole.

## Goal
A path that reaches these messages holding a line break, a carriage return or an ESC cannot split or recolour the "could not clear the attempt on" line of `programme reap`, nor the "could not delete" and "could not move … aside" messages of the give-back.

## Non-goals
- The `{cause}` and `{error}` texts after the path: they are I/O errors, which do not quote the path.
- Other raw path prints of the reap: the report lines of `Entry::lines`, and the `UNKNOWN: <lock dir>` notes. They can still split or recolour the output; a follow-up ticket records them.
- Closed-stderr behaviour (ticket bright-fiord, closed).
- A worktree path holding a line break is cut earlier, by `parse_worktrees` (`git worktree list --porcelain` read line by line, without `-z`). Fixing that parser is a follow-up.

## Code review
- relais: lang:rust, unix (backend left out: only message text changes, no data flow, state or failure handling; tui left out: no layout, colour or interactive output changes, and unix covers terminal control characters)

## Behaviour
- Each of these messages shows its path through `programme::load::shown_path`, the crate's escape: every control character is spelled out (`\n`, `\r`, `\u{1b}`), every other character prints as it is. It is the same rule as the CLI's `holders::escaped`, which this crate cannot call (the CLI depends on the crate).
- "could not move <dir> aside" is the sibling of the "could not delete" message, on the same kind of path, and is escaped too.
- A path without control characters prints as before.
- A worktree path holding a line feed does not reach these messages whole today: `parse_worktrees` splits `git worktree list --porcelain` (no `-z`) by lines. The `\n` case is covered at the builder only; changing the parser is out of scope.

## Phases
- [x] Phase 1 — one pure line builder per message, called at all four print sites (`reap.rs` "could not clear"; `give_back.rs` "could not move aside", and both "could not delete" sites: `clear_leftovers`, which adds its `greenlift: give back: ` prefix, and the `Outcome::Failed` in `one`, sharing one unprefixed builder), each builder tested with a path holding `\n`, `\r` and ESC: `crates/greenlift-programme/src/programme/reap.rs`, `crates/greenlift-programme/src/programme/reap/give_back.rs`; a fragment `changes/reap-path-escape.md`.

## Decision log
- 2027-01-01 — use `shown_path` instead of moving `holders::escaped` into the crate, because the two apply the same rule. decided-by: agent (ADR-0080).
- 2027-01-01 — test the line builders rather than provoke each failure, as chalky-lodge did: making `append` or `remove_dir_all` fail mid-reap needs a fault the harness does not have. decided-by: agent (ADR-0080).

- 2027-01-01 — `shown_path` moves from `load/origins.rs` to `say.rs`, re-exported under its old name, because `reap` importing `load` closes a module cycle (`pre-commit-child-cycles-programme`). The Behaviour's `programme::load::shown_path` is that same function. decided-by: agent (ADR-0080).

## Verification
- `cargo test -p greenlift-programme --lib programme::reap`: each builder, given a path holding `\n`, `\r` and ESC, returns exactly one line with `\n`, `\r`, `\u{1b}` spelled out, compared whole. The same run keeps the existing reap and give-back tests green.
- `pre-commit-clippy` passes on the commit.

Observed on 2027-01-01, on f99004359 (after the rebase onto 8717aec509), path `/r/a<LF>b<CR>c<ESC>d`, cause `denied`:

| message | expected and actual |
|---|---|
| could not clear | `greenlift: reap: could not clear the attempt on /r/a\nb\rc\u{1b}d: denied` |
| could not delete | `could not delete /r/a\nb\rc\u{1b}d: denied` |
| could not move | `could not move /r/a\nb\rc\u{1b}d aside: denied` |

- For the control-free path `/r/my dir/é 'q' "d" \x`, each message prints it unchanged.
- `cargo test -p greenlift-programme --lib -- programme::reap programme::say`: 62 passed, 0 failed.
- The commit gate: 32 checks passed, clippy among them; `pre-commit-cargo-test` is left to the push by mode rnd.
- `display()` search: no hit is the path of one of the four messages.

## Implementation review
- implementation-review: approve-with-changes on tree a2f71b097eac, open: close the plan; record observed input and output on the final tree (89k, 46 s).
- open: limit the changelog's line-break claim (`parse_worktrees` cuts such a path); add a Rule to `features/work-programme-tickets.md` for these messages.
- lang:rust: approve-with-changes, open: re-export `shown_path` from `load.rs`; move its direct test to `say.rs` (46k, 23 s).
- unix: approve (56k, 26 s).

## Full reviews (reference)

Round 1: backend approve-with-changes (1 low, 45k, 29 s); lang:rust approve-with-changes (1 medium, 1 low, 32k, 37 s); tui approve (1 low, 37k, 22 s); unix approve-with-changes (1 medium, 57k, 52 s). All applied.

Round 2: backend approve-with-changes (1 low, 21k, 15 s), carried into implementation: check by search that no named message still formats its path with `display()`. lang:rust approve (19k, 16 s), tui approve (13k, 8 s), unix approve (20k, 12 s).

Codex: approve-with-changes, 1 low, carried into implementation: each builder also compares a whole message for a control-free path with spaces, quotes, backslashes and non-ASCII text.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=69d3968306dc -->
