# Reviews: Pass reads have one deadline

Reviewers ran on sonnet. Codex did not review: its one launch ended on a usage
limit that lasts until 2026-12-26.

## Round 1 (body d8441a705bb1)

- backend, approve-with-changes (68k tokens, 106 s): 7 findings, 6 accepted.
  Rejected: a per-tick log of read time (the Resolution states the measure).
- lang:rust, approve-with-changes (74k, 82 s): 3 findings, 2 accepted.
  Rejected: thread a `Result` through the later reads (conflicts with
  backend: they degrade).
- tui, approve-with-changes (50k, 45 s): 4 accepted.
- unix, approve-with-changes (66k, 92 s): 5 findings, 4 accepted. Rejected: a
  read wrapper around the branch selection (the gate meters itself).

## Round 2 (body 3fad4cd71574)

- backend, approve-with-changes (97k, 133 s): high, a `git_text` timeout would
  file a duplicate repair ticket: `git_text` left the plan.
- lang:rust (73k, 85 s), tui (45k, 47 s), unix (27k, 22 s):
  approve-with-changes, no blocker.

## Final body (05e7e799d507)

- backend: approve (20k, 15 s).

## Carried into implementation

1. backend: a held event whose preview read was cut is left unrun and
   unwritten, so the next pass judges it.
2. backend, lang:rust: tests for a cut in a later step (stranded keys kept,
   failure after `settle`), `driven_slugs` on a cut gate, and an early leave.
3. backend, tui: the hint drops `--no-fetch`, so it reaches a cut fetch.
4. tui: the hint starts with `time env`.
5. tui: the failure line names the later read that was cut.
6. unix: `<dir>` goes through `shell_quote`, tested with a space.
