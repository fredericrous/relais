# Full reviews: grh release carries the marker

Every seat ran on sonnet. Codex (gpt-6-astra) was launched once and returned
`You've hit your usage limit`, valid until 2026-12-26; it was not relaunched.

## Round 1

- backend, approve-with-changes (32k tokens, 41 s): recovery covers only a
  failure before publication (medium); peel the tag and name the tests (low);
  the picture shows three parallel publications (low); Phase 3 omits the plan
  file (low). All applied.
- language (rust), approve (28k, 39 s): no finding.
- tui, approve-with-changes (23k, 34 s): name `grh install` and
  `grh uninstall` apart (medium); say what the changelog section holds
  (medium). Both applied.
- unix, approve-with-changes (30k, 32 s): the same recovery and
  install/uninstall findings. Applied through the other seats' patches.

## Round 2

- backend, approve-with-changes (21k, 18 s): the uninstall half of the binary
  check could pass without testing the marker (low).
- language (rust), approve (18k, 20 s).
- tui, approve-with-changes (16k, 16 s): `CLAUDE_CONFIG_DIR` leaks into a
  scratch HOME (medium).
- unix, approve-with-changes (22k, 27 s): the same leak, which could act on the
  real install (high); the same uninstall gap (medium). One patch fixed all.
- backend on the final body, approve (23k, 26 s): no finding.
