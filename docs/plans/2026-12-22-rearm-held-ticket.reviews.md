# Full reviews: A released held ticket starts on the next drive pass

## backend (sonnet)
Round 1 approve-with-changes (20k, 25 s): untimed launch never clears (high, accepted); budget hold lift (rejected: the person's explicit act, ceiling still applies); lock/atomic write (accepted); observability lines (accepted); code-review profiles (accepted); SPEC bullet (accepted, removed); picture (rejected).
Round 2 approve-with-changes (28k, 16 s): clear before launch, state lock guarantee, spend note, picture: carried into implementation.
Codex delta approve-with-changes (34k, 17 s): next-pass clear rule `launched_at >= released_at`, crash-after-spawn and Done-only refusal tests, picture, covered pre-release Held: carried into implementation.

## lang:rust (sonnet)
Round 1 approve-with-changes (21k, 23 s): untimed launch (high), running row clears, strict `<`, lock, stranded eligibility, skip_serializing_if: all accepted.
Round 2 approve-with-changes (25k, 13 s): SPEC note, after_run/already JSON tests: carried.
Codex delta approve (28k, 16 s): keep a running-row-clears test: carried.

## tui (sonnet)
Round 1 approve-with-changes (17k, 23 s): truthful success line (high), filled next: line (high), refusal format, already released, dry-run/json shapes, pilot line, help text: all accepted.
Round 2 approve (25k, 14 s): test refuse_tick_driven output: carried.
Codex delta approve-with-changes (28k, 14 s): refusal says "held or ended"; rearm should report not-startable at release time: carried (wording fixed in code; startability stays a dry-run line, since rearm does not load the map).

## unix (sonnet)
Round 1 approve-with-changes (19k, 26 s): busy-lock hint, stderr summary, one envelope, exit 2 via own path, strict boundary: all accepted.
Round 2 approve-with-changes (25k, 9 s): refusal all on stderr, already-released on stdout: carried.
Codex delta approve-with-changes (29k, 13 s): stale untimed-row test wording, dry-run lines on stdout: carried.

## codex (gpt, high effort)
rework: [blocking] parked released ticket never on the frontier; [high] clear before launch loses the release; [high] suppression swallows Done folds; [medium] closed-ticket releases not persisted. All four applied (clear after launch instead of a recovery record, since every recorded launch carries its time).
