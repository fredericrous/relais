# Full reviews (reference): one switch and ceiling

Reviewed body `046f606189e0`. Every panel seat ran on sonnet.

- **backend**: r1 approve-with-changes (57k, 49 s): blocking, no primary call under the orchestrator lock;
  high, a mirrored figure switches off week pacing; high, the page can be lost. r2 approve-with-changes (34k, 54 s): high,
  a late-landing trip pages nobody. Final body: approve-with-changes (35k, 54 s): high, a default budget
  would freeze the fleet's figure; fixed; then approve (36k, 6 s).
- **lang:rust**: r1 approve-with-changes (88k, 115 s): the lock; `stop` when no client is linked; a
  timed-out swap; seams in the fake. r2 approve-with-changes (44k, 55 s), two carried.
- **tui**: r1 approve-with-changes (43k, 35 s): one hint per refusal; `start` judges row and file; the
  figure's source. A flag to clear the standing ceiling was not taken: setting it again changes it.
  r2 approve-with-changes (28k, 20 s), one carried.
- **unix**: r1 approve-with-changes (37k, 36 s): the lock; an unmarked swap; an unreadable stop file;
  the flag pair. r2 approve-with-changes (21k, 18 s), one carried.
- **codex**: approve-with-changes: a delayed `start` over a newer local stop, two thresholds, a crash between
  swap and page: fixed. One switch read per watch resume: rejected, as the local file's read today.

Carried into implementation:

1. `start` changes nothing when the day's spend cannot be read (backend).
2. On a conflict, `start` never clears a stop newer than the one it read (backend), with its test.
3. The lost-mark check needs a refresh between the `stop` and the peer's `start` (lang:rust).
4. "The same stop" compares unix seconds (lang:rust).
5. An unknown outcome and a third conflict go to stderr with `run again:` and exit 3; `stop` then does not say
   `on this node only` (tui, unix).
