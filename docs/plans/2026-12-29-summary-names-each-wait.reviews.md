# Reviews: Summary names each wait

## Round 1 (all sonnet-5-6, all approve-with-changes, every finding accepted)

- backend (48.8k tokens, 52 s): [high] the picture and the first check described states one map cannot reach; [medium] several returns of `Walk::start` recorded no cause; [medium] a refused claim had no stated reason.
- lang:rust (64.8k, 152 s): [blocking] `--lib` runs none of these tests; [high] name the push sites; [high] the map cause bumps read must stay apart from the summary's list; [medium] missing test cases.
- tui (46.6k, 56 s): [medium] appended suffixes read as part of the last group; [low] the picture showed strings the program never prints.
- unix (59.3k, 59 s): [medium] refused claims had no group; [low] "byte for byte" was wrong.

## Round 2

- backend: approve. tui: approve.
- lang:rust: approve-with-changes; [low] assert that a bump's borrowed wait text names no sibling. Carried into implementation.
- unix: approve-with-changes; [low] an unspawned cluster launcher prints no `skipped` line: say `not started; see the lines above`. Carried into implementation.

## Codex (gpt-6-astra)

- approve-with-changes; [medium] an unconfirmed launch counts as started, so it must not enter the list; test a budget refusal, an unconfirmed launch and a sibling. Carried into implementation.
