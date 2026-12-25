# Full reviews: skills release and grh pin

Every seat ran on sonnet. Codex was not launched: its usage limit holds until
2026-12-26, as the sibling plan `2026-12-24-grh-release-carries-the-marker.md`
recorded.

## Round 1

- backend, approve-with-changes (33k tokens, 55 s): no check of an upgrade,
  which takes another code path than a fresh install (high). Applied.
- language (python), approve-with-changes (30k, 53 s): the same upgrade gap
  (medium, applied through backend's patch); compare skill and agent names with
  grh's part lists before the tag (low). Applied.
- language (rust), approve-with-changes (42k, 71 s): nothing checks all five
  sums (medium); no install check before the merge (medium). Both applied.
- tui, approve-with-changes (35k, 51 s): the upgrade gap (medium);
  `RETRO_SESSION_TIMEOUT` does not reach the Monday job (medium); an adopted
  `retro-weekly` is kept (low). All applied.
- unix, approve-with-changes (25k, 40 s): `grh install` needs `--yes` without a
  terminal (high); the upgrade gap (medium); the condition on `retro-weekly`
  in Behaviour (low); the same timeout wording (low). All applied.

## Round 2

- backend, approve (25k, 19 s); language (python), approve (22k, 18 s);
  language (rust), approve (24k, 17 s); tui, approve (21k, 17 s); unix, approve
  (20k, 16 s). No new finding.
