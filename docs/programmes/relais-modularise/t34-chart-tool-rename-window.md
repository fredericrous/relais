+++
type = "research"
mode = "afk"
status = "open"
blocked_by = ["t33-crate-programme"]
repos = ["relais", "decisions"]
+++
# Chart the window in which relais becomes greenlift

## Question

t04 decided that the tool rename ships in one window. epic-vocabulary's t01
closed on 2026-12-16 with no vocabulary rename, so the window holds the tool
rename alone. What does it move, in what order, and what points at each name
from outside this repository? This ticket renames nothing.

## Look at

- t04 (`t04-names.md`), Resolution: the surfaces named so far (the binary,
  the plugin, the `relais.toml` key in 37 repositories, the `mcp__relais__*`
  ids, homelab).
- decisions ADR-0076 (`harness.bundle-names`) and `harness.renames`: what a
  name a program reads must follow, and the census scope.
- The two earlier censuses and what they missed: decisions
  `docs/programmes/greenrack-rename/t10-census.md` and
  `greensummit-rename/t07-census.md`, then follow-ups f43, f59, f117, f194,
  f297, f300, f358 and f359.
- Consumers outside the tree, which nothing in it names: chezmoi,
  `~/.claude` (settings, skills, agents, memory), each repository's
  `relais.toml` and plan front matter, ticket `repos` entries, the state
  directory, environment variables, the Homebrew formula, homelab.

## Answer looks like

- One row per surface: the old name, the new, who reads it, whether both
  spellings work for a time and for how long.
- A census command that lists every name a program reads, inside and
  outside the repository, with its count today; the same command, at zero
  outside an allowlist, closes the window.
- The order of the cut and what can break at each step.
- The tickets the window needs, written into this map.
