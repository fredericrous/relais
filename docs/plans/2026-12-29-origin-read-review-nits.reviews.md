# Reviews: Origin-read review nits

## Full reviews (reference)

- Round 1 (sonnet): backend approve-with-changes, 3 findings (54k, 61 s);
  lang:rust approve-with-changes, 3 (45k, 40 s); tui approve-with-changes, 3
  (41k, 45 s); unix approve-with-changes, 4 (43k, 46 s). All accepted but
  tui#3 (a sentence saying why no command is shown).
- Round 2: all approve-with-changes, no blocker (48k, 52k, 18k, 60k).
  Carried: choose the command within one group only (timed-out when any, else
  not-read); no-command endings are `not matched.` for the drive line,
  `<path> timed out` or `in one command` for the refused read; the choice fn is
  `pub` and shared; a refused read sees only what was unread then.
- Codex: approve-with-changes, 1 medium, carried: rework the under-half-wall
  test's 1.5 s sleep in a 2 s wall before adding the two-spawns assert (seed the
  busy time instead).

