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

## Amendment (Phases 4 and 5), round 1

- **backend** approve-with-changes (76k, 82 s): 1 high, a refresh in progress counts against the wall; 2 no load bound; 3 missing tests; 4 collected fields unnamed; 5 stale header. All accepted.
- **lang:rust** approve-with-changes (71k, 85 s): 1 high, concurrent capacity children can under-report free places; 2 share the permits; 3 the wall is busy time, and the source needs `Send`; 4 test a helper that takes commands. All accepted.
- **tui** approve-with-changes (44k, 40 s): 1 say ordering lines as each repository ends; 2 say the cut remedy once; 3 label an interrupted probe. All rejected: no printed line changes in this plan.
- **unix** approve-with-changes (57k, 62 s): 1 define an unstarted probe's answer; 2 say lines after a signal; 3 end the serial asks at the first answer; 4 accept the second signal. All accepted.

## Amendment, round 2 and final

- **backend** approve-with-changes (47k, 45 s): 1 high, each gate needs its own running count, applied; 2 copy the answers out of the lock before `map_order`, carried; 3 a failed re-ask uses the smallest count, carried. Final delta: approve (17k, 7 s).
- **lang:rust** approve-with-changes (67k, 77 s): 1 same as backend 1, applied; 2 `&mut (dyn ReleaseSource + Send)`, no guard across a git read, `tick.rs`, carried; 3 compare the host's `free`, carried.
- **tui** approve (21k, 19 s), the three rejections accepted. **unix** approve (18k, 8 s).

## Second amendment (Phase 6), round 1

- **backend** approve-with-changes (63k, 51 s): 1 high, `status` and `HEAD` read together can lose a commit made between them; 2 the error rule across two batches; 3 stop taking checkouts after an error; 4 missing checks; 5 stale header. All accepted.
- **lang:rust** approve-with-changes (69k, 98 s): 1 high, the out-of-files test switch is a thread-local; 2 a serial-default batch method; 3 the error across two waves; 4 the signal after a slot; 5 named workers; 6 rendezvous tests; 7 an old note. All accepted.
- **tui** approve-with-changes (34k, 18 s): stale header, accepted. **unix** approve-with-changes (29k, 29 s): the signal after a slot, the second-signal note; accepted.

## Second amendment, round 2

- **backend** approve-with-changes (41k, 34 s): two low checks (no checkout taken after an error; a slot given back on failure), carried into implementation.
- **lang:rust** approve (35k, 35 s), **tui** approve (15k, 14 s), **unix** approve (18k, 5 s).
