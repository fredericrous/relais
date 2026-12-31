---
status: done
branch: prog/fleet-orchestrator/viral-tavern-a-long-single-error-line-pushes-its-reason-out-o
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/viral-tavern-a-long-single-error-line-pushes-its-reason-out-o
plan-id: p-01MB5WRB22DD6FR0V0J8856ZDH
---
# Lease-fence shortens its own directory

## Review panel

📍 relais · 1 phase · 1 release · 654 words · next: implement Phase 1. Panel: backend, lang:typescript, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve-with-changes; 6 carried; words 523 → 654 (×1.25).
👉 **Decide:** none — approved with the programme.
📄 Full reviews: [2026-12-31-lease-fence-shortens-its-own-directory.reviews.md](2026-12-31-lease-fence-shortens-its-own-directory.reviews.md)
**Changed by review:** only long causes rewritten; `safe.directory` stays literal; path boundaries are a delimiter list.

## Picture

```
 git's error, exit 1        lease-fence.ts        transcript
+----------------------+   +------------------+   +----------------------+
| git failed in /wt:   |   | the session's    |   | git failed in <cwd>: |
| fatal: detected      |-->| directory is     |-->| fatal: detected      |
| dubious ownership    |   | written <cwd>,   |   | dubious ownership    |
| ... '/wt' ... /wt    |   | then cut to 160  |   | ...                  |
+----------------------+   +------------------+   +----------------------+
```

The long part of these lines is the directory the session already knows.

## Goal

The fence's `lease not checked` line keeps the reason of a long error line when
the length comes from the session's own directory.

## Findings

The cut keeps the cause's first 100 and last 59 characters. Run under bun with
this ticket's own worktree path (58 characters) and git's measured
dubious-ownership stderr, the line reads
`… git failed in /Users/…/relais-wt-viral-tavern: exit 1…/Users/…/relais-wt-viral-tavern'; …`:
`detected dubious ownership` is gone, both with git's hint lines and with the
first line alone. `git failed in <path>: exit 128: ` already takes over 100
characters before git's words start, and git names the path again after them.
So the worktree path is no reason for the cut to stay as it is: it is what
loses the reason.

## Non-goals

- The 160-character cap, the 100/59 split, the throttle and the fence's words.
- Cutting from the front: the reason of an ssh failure is at the start of its
  line (an existing test).
- A long path that is not the session's directory, or a long error without one:
  cut as before.
- The Rust error texts, and the deny and warning lines (exits 26 to 28).

## Code review
- relais: backend, lang:typescript (unix, tui left out: the command's output is unchanged and the fence's line keeps its words)

## Behaviour

- In `exitCause`, before the cut, and only when the flattened cause is over
  `CAUSE_CAP` (a shorter one keeps the full path), each occurrence of the
  session's `cwd` that is a whole path is written `<cwd>`. Before it comes the
  start of the text, whitespace, a quote, `(`, `=` or `:`; after it comes the
  end of the text, `/`, whitespace, a quote, `)`, `:`, `,` or `;`. With a `cwd`
  of `/w/t1`, `/w/t1/.git/config` is written `<cwd>/.git/config`. The path
  right after `safe.directory ` stays literal: it is part of a command git asks
  the person to run. A `cwd` of `/` is left alone. Matching is literal.
- A path git spells differently (a symlink resolved) stays and is cut as before.
- Tests: the measured dubious-ownership stderr, whole and first line only, with
  a long `cwd`, keeps `detected dubious ownership`; every occurrence and a child
  path are rewritten; a `cwd` holding `+` and `(` matches literally; sibling
  directories (`-old` and `+old`), the `cwd` behind another path segment and a
  `cwd` of `/` are not rewritten; a short cause is unchanged.
- `docs/cli.md` says that in a long exit-code cause the plugin writes the
  session's directory as `<cwd>`.
- Release note `changes/lease-fence-shortens-cwd.md`.

## Phases

- [x] Phase 1: `claude-plugin/hooks/lease-fence.ts`,
  `claude-plugin/tests/lease-fence.test.ts`, `docs/cli.md`, the release note.

## Decision log

- 2026-12-31: written by the ticket session; the programme's approval covers it.
- 2026-12-31: the cut must keep the reason, by shortening the known directory
  rather than moving the cut. decided-by: agent (ADR-0080).

- 2026-12-31: a `cwd` of 5 characters or fewer is left alone (the mark would not
  be shorter), which covers `/` (Codex's plan finding).
- 2026-12-31: git's exit reads `exit 128`, not `exited 128` as the input below
  words it; the new fixture uses the binary's wording.

## Verification

- Phase 1, tests: `make plugin` passes; the long-`cwd` cases fail against the old
  hook (the sibling and `/` cases guard against over-rewriting and pass on both).
- Phase 1, input: exit 1, `cwd` = D (this ticket's 58-character worktree path),
  stderr `greenlift: native lease-fence: git failed in D: exited 128: fatal: detected dubious ownership in repository at 'D'`,
  then the lines `To add an exception for this directory, call:` and
  `git config --global --add safe.directory D` → expected `detected dubious ownership` in
  the logged line, with and without the hint lines.
- Observed, tests: `make plugin` → 682 pass, 0 fail. The same suite against the
  old hook → 679 pass, 3 fail: the three new cases.
- Observed, input, with git's hint: `… git failed in <cwd>: exit 128: fatal: detected dubious ownership in repository a… /Users/fredericrous/Developer/Perso/relais-wt-viral-tavern; …`;
  first line only: `… fatal: detected dubious ownership in repository at '<cwd>'; …`.
  git's stderr was measured with `GIT_TEST_ASSUME_DIFFERENT_OWNER=1`; no real
  `greenlift` run reaches this read on this host, as in rapid-walrus.

## Outcome

Shipped in one phase. The cap and its split are unchanged; a long path still
shortens git's `safe.directory` command in the line.

## Implementation review

- implementation-review: approve-with-changes (98k, 63 s): test flag and `q` split and renamed, plan recorded; `exit` wording deliberate.
- implementation-review delta: approve-with-changes (33k, 30 s): path length 58, fixed here.
- backend: approve, no finding (66k, 65 s). lang:typescript: approve, no finding (44k, 16 s).

<!-- panel: repos=relais adds= reviewers=backend,lang:typescript,tui,unix body-sha=2f37659f11dd -->
