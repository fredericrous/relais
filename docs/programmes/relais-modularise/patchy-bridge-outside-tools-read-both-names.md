+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t35-split-programme-crate-files", "t37-programme-children-cycles"]
repos = ["grh", "skills", "chezmoi", "homelab"]
+++
# Outside tools read both names

## Question

Make grh, the skills, the chezmoi tools, the worktree sweep and homelab's launchers read both spellings of every name in t34's table that they read.

## Look at

- Step 1 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- Each consumer released or applied, with both spellings checked; relais itself unchanged.

## Resolution

gist: merged in grh, skills, dotfiles and homelab: the sweep, retro-weekly, grh's catalog, chezmoi's sweep and matcher and homelab's launchers read both `relais` and `greenlift` (not yet released or installed; the retro skill's cause query stays relais-only); relais is unchanged.

Plan: `docs/plans/2026-12-23-outside-tools-read-both-names.md`. One pull request
per repository, branch `prog/relais-modularise/patchy-bridge-outside-tools-read-both-names`:

- grh: `foreign_markers` holds `greenlift:begin` beside `relais:begin`; the e2e script sets and excludes both state directories.
- skills: the worktree sweep holds a run under either state directory (each tool's env var, else its default) and asks `greenlift` else `relais` for holders; retro-weekly runs `greenlift` else `relais`; the content check lists `greenlift:begin`.
- chezmoi: the sweep template likewise; the run-fork hook matcher accepts `mcp__(relais|greenlift)__run`; `greenlift.toml` is ignored like `relais.toml`. The `relais hook` command lines stay for the machine cut.
- homelab: the ticket launcher takes `GREENLIFT_BIN`, else `greenlift`, else `relais`; the handoff script reads both ledgers.

Merged 2026-12-24, each on its own default branch: skills
[#168](https://github.com/greenharness/skills/pull/168) (all checks green;
the skills sweep and retro are read from the repository, so a `grh` update
places them), grh [#100](https://github.com/greenharness/grh/pull/100) and
dotfiles [#84](https://github.com/fredericrous/dotfiles/pull/84) (their
macOS jobs were never acquired by a runner; every other check green, merged on
those), homelab #2460 on Forgejo (every check green). Not released as tags: grh
ships `catalog.toml` with its next release, and chezmoi applies on `chezmoi
apply`; an apply before E installs the sweep tool, and E runs it again for the `relais hook` entries.

Why ticket C may start before the installs: C changes only relais's tree and
release; nothing on this machine runs a greenlift binary until the machine cut
(ticket E), which installs, applies chezmoi and restarts sessions. The installs
are leftovers for the fold to file, each added to the machine switch ticket's `blocked_by` (see the report): a grh release that carries
the catalog marker, a skills release and pin bump, and `chezmoi apply` for the
sweep tool, each to land before E.

Names these tools read that are not changed here: the retro skill's `relais:`
cause query (reads `~/.local/state/relais` only, in relais), the Dockerfile
pin and the `relais-actor-*` names (tickets E and G).
