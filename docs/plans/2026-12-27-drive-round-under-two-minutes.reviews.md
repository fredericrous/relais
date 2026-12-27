# Reviews of "A drive round takes under two minutes"

Round 1 (sonnet), each approve-with-changes, every finding accepted:

- backend (67k, 94 s): dry-run cache age skews the figure, empty it before each
  run and time live rounds after the release; a signal-cut `gh` read is cached as
  `Unknown`; no estimate; `gh` is not in "every child"; no threshold for the lag.
- lang:rust (55k, 58 s): the wait can spin on a closed channel and must not take
  `collect`'s receivers; injectable tick and cap; the memory can double the
  staleness; the common-directory map is lost across `budgeted`; one
  `for-each-ref` loses the `origin/main` fallback on a missing object.
- tui (33k, 35 s): a cut read reaches the cache file; compare stderr too.
- unix (54k, 61 s): the cut read; `gh`'s own poll; a separate wake channel.

Round 2 (sonnet): tui and unix approve. backend and lang:rust
approve-with-changes: the next cuts of Phase 4 change the ordering's wall and the
seats listing, so they need an amendment (applied). lang:rust#2, carried into
implementation: `GhMainCi` takes its clock as a field, so the expiry test drives it.

Final body: backend approve (16k, 13 s).
