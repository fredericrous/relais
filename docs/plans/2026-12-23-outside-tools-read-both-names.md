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
  runs `greenlift` else `relais`; the retro skill checks both ledgers; the
  content check lists `greenlift:begin`.
- chezmoi: the sweep template gets the same change; the `mcp__…__run` hook
  matcher accepts both ids; `greenlift.toml` is ignored like `relais.toml`.
  The `relais hook` command lines stay: they change with the machine cut (E).
- homelab: the ticket launcher takes `GREENLIFT_BIN`, else `greenlift`, else
  `relais`; the handoff script reads both ledger names.

## Non-goals

No rename in relais. The `relais hook` entries in chezmoi, the Dockerfile pin
and the `relais-actor` names belong to later tickets (E, G).

## Verification

skills `python3 -m unittest discover -s tests`; grh `cargo test --lib skills`;
homelab `bash scripts/substrate/ticket-launch/test-launch.sh`.
