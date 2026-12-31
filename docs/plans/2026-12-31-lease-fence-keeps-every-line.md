---
status: active
branch: prog/fleet-orchestrator/rapid-walrus-lease-fence-keeps-every-line-of-a-multi-line-err
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/rapid-walrus-lease-fence-keeps-every-line-of-a-multi-line-err
plan-id: p-01MB508A13GD61XPTSAEZCQ91T
---
# Lease-fence keeps every line

## Review panel

📍 relais · 1 phase · 1 release · 663 words · next: implement Phase 1. Panel: backend, lang:typescript, tui, unix.
**Verdicts:** 4 approve; 0 carried; words 631 → 663 (×1.05). 1 low carried (lang:typescript, round 2); codex: not run.
👉 **Decide:** none — approved with the programme.
📄 Full reviews: [2026-12-31-lease-fence-keeps-every-line.reviews.md](2026-12-31-lease-fence-keeps-every-line.reviews.md)
**Changed by review:** only `exitCause` joins lines (`lineOf` unchanged); the Goal holds within the 160 cut; a long-path test.

## Picture

```
 stderr, exit 1              lease-fence.ts          transcript
+-----------------------+   +------------------+   +-----------------------+
| greenlift: … git      |   | last own line    |   | lease not checked:    |
|   failed …: fatal:    |-->| + lines after it |-->|   … fatal: unknown    |
|   unknown extension:  |   | joined by space, |   |   extension: bogus;   |
| <tab>bogus            |   | then cut to 160  |   |   the tool call runs  |
+-----------------------+   +------------------+   +-----------------------+
```

The fence keeps the command's own line and the lines that continue it.

## Goal

When `greenlift native lease-fence` fails with an error of more than one line,
the fence's `lease not checked` line keeps the lines that continue the reason,
within the 160-character cut, not only the line that starts `greenlift: `.

## Findings

The command writes one line on its own paths: `unread` joins whitespace, the
lost-lease lines carry an id and a holder label, and the invalid-session usage
line carries the session id the plugin passed. One error path writes more: an
ordinary error is printed by `cli::main` as `greenlift: {e}`, and the
repository-key read (`shared_repo_key_at` → `git_failed`) puts git's whole
trimmed stderr into it. Git's stderr can span lines. Measured on git 2.x with an
unknown extension in `.git/config`, `git remote get-url origin` writes
`fatal: unknown repository extension found:` then `\tbogus`, and the fence logs
only the first, which drops the extension's name. Other git failures do the same:
the dubious-ownership `safe.directory` hint, and a `warning:` line before a
`fatal:` one. `docs/cli.md` says "at most one stderr line", which is false for
this path.

## Non-goals

- The Rust side: `cli::main` prints every command's errors, and flattening them
  there would change every command's output. The fence is where the cut lives.
- The 160-character cap, the throttle and the fence's own words.

## Code review
- relais: backend, lang:typescript (unix, tui left out: the command's output is unchanged and the fence's line keeps its words)

## Behaviour

- `exitCause` takes the last line that starts with the command's
  prefix (`OWN_LINE`), strips the prefix, and joins it with every non-blank line
  after it, trimmed, with one space. The cause is then cut by `flatten` as
  before. Lines before the own line (a warning the command did not write) are
  still dropped. With no own line, `exitCause` keeps the first line (a usage
  error, a panic). `lineOf` is unchanged: the deny lines are one line.
- The existing test that pinned a trailing `hint` line as dropped now expects
  it joined, since a line after the command's own line is its continuation.
- New tests: the measured git stderr through exit 1 logs `… found: bogus`.
- `docs/cli.md`: an ordinary error's line may continue on later lines (git's
  stderr), and the plugin joins them. The paragraph on the `lease not checked`
  line, and the comments on `lineOf` and `exitCause`, stop saying the command's
  reason is one stderr line.
- Release note `changes/lease-fence-keeps-every-line.md`.

## Phases

- [ ] Phase 1: `claude-plugin/hooks/lease-fence.ts`,
  `claude-plugin/tests/lease-fence.test.ts`, `docs/cli.md`, the release note.

## Decision log

- 2026-12-31: written by the ticket session; the programme's approval covers it.
- 2026-12-31: the fence joins the lines (the ticket's first option) rather than
  the command writing one line, since the multi-line text comes from the shared
  error printer in `cli::main`. decided-by: agent (ADR-0080).
- 2026-12-31: no real-binary run reaches the repository read on this host. Its
  `machine.toml` selects the local state (exit 0 first), and a temporary one
  with `shared_state = "external"` exits 3 in this public build, which has no
  shared-state client. The test's input is git's measured stderr instead.

## Verification

- Phase 1, tests: `make plugin` passes, with the new cases.
- Phase 1, input: git's measured stderr for an unknown extension, wrapped by
  `greenlift: native lease-fence: git failed in …: exited 128: ` → expected the
  logged line ends `found: bogus; the tool call runs, the next one asks again`,
  also with a repository path of 60 characters or more.

<!-- panel: repos=relais adds= reviewers=backend,lang:typescript,tui,unix body-sha=ab558d5d36f1 -->
