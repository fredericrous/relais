---
status: approved
branch: prog/relais-modularise/patchy-bridge-outside-tools-read-both-names
repos: [grh, skills, chezmoi, homelab]
ticket: relais:relais-modularise/patchy-bridge-outside-tools-read-both-names
---
# Outside tools read both names of relais

## Review panel

none — a drive ticket; each change is a read of an extra spelling, tested in
its own repository. relais itself is unchanged.

## Goal

Step 1 of t34's order of the cut: grh, the skills, the chezmoi tools and
homelab's launchers accept both `relais` and `greenlift` spellings of every
name they read, so relais can ship as greenlift without breaking them.

## Phase 1: one PR per repository

- grh: `foreign_markers` also holds `greenlift:begin`; the e2e script sets and
  excludes both state directories.
- skills: the worktree sweep reads `GREENLIFT_STATE_DIR` or `RELAIS_STATE_DIR`
  and both state directories, and runs `greenlift` else `relais`; retro-weekly
  runs `greenlift` else `relais`; the retro skill keeps its relais-only ledger
  condition until the cause query reads both; the content check lists `greenlift:begin`.
- chezmoi: the sweep template gets the same change; the `mcp__…__run` hook
  matcher accepts both ids; `greenlift.toml` is ignored like `relais.toml`.
  The `relais hook` command lines stay: they change with the machine cut (E).
- homelab: the ticket launcher takes `GREENLIFT_BIN`, else `greenlift`, else
  `relais`; the handoff script reads both ledger names.

## Non-goals

No rename in relais. The `relais hook` entries in chezmoi, the Dockerfile pin
and the `relais-actor` names belong to later tickets (E, G).

## Verification

Observed on 2026-12-23: skills `python3 -I -m unittest discover -s tests`, 317
tests before the review fixes and 318 after, on the final commit, both OK; grh
`cargo test --lib skills`, 12 passed (one asserts the shipped `catalog.toml`
lists both markers); homelab `bash scripts/substrate/ticket-launch/test-launch.sh`,
PASS including the `GREENLIFT_BIN` case; chezmoi `settings.json.tmpl` renders to
valid JSON (the widened matcher was not exercised against a live hook) and the sweep template renders and compiles. Not checked by an input and a result: grh's e2e script (two lines of environment and exclusions, a CI job runs it) and homelab's handoff script (a one-off proof script; its binary and ledger choice is shell, read, not run).

Review (implementation-review): the state variable of one tool no longer hides
the other's directory; the catalog test reads the shipped file; the retro skill
keeps its relais-only ledger condition until the cause query reads both. Not
changed here: greenbelay's fork rule matches only `mcp__relais__run` (ticket
pale-glen), and the launcher's `relais programme holders` call follows the
binary it finds.
