# Full reviews: repositories cloned on demand

Round 1 on body 81f7e4487b06; round 2 on afebfbe09978; backend again on the
final body 901cd5f66226, after Codex. Every finding was accepted.

| reviewer | round 1 | round 2 | tokens |
|---|---|---|---|
| backend (sonnet) | approve-with-changes, 8 | approve-with-changes, 3; final: approve, 3 notes | 58k + 50k + 28k |
| lang:rust (sonnet) | approve-with-changes, 7 | approve-with-changes, 4 | 54k + 53k |
| tui (sonnet) | approve-with-changes, 7 | approve-with-changes, 3 | 33k + 35k |
| unix (sonnet) | approve-with-changes, 5 | approve-with-changes, 1 | 45k + 28k |
| codex (gpt-6-astra) | approve-with-changes, 4 | | |

## Carried into implementation

1. rust 8: a dry run neither recovers, clones nor writes the list; it says what
   it would do.
2. rust 9: the clone takes the held lock as an argument; several names are
   locked in sorted order; a locked name skips the ticket until the next tick,
   without counting a failure.
3. rust 10, tui: the below-target line counts `Kept` among the kept.
4. rust 11, backend 3: tests for a held lock, a dry run, the doubling wait, one
   event after an hour, and no gate run past the target.
5. unix: an interrupted hand `reclaim` prints its report, says so on stderr and
   exits with the signal's status.
6. backend 2: a clone also finishes a `.relais-removing-<name>` that the list
   says was removed.
7. tui 2: hand `reclaim` says on stderr that it checks checkouts.
8. tui 3: the page carries the repository, the reason and the clone command.
9. backend final 1: `refs/relais/*` leaves the origin gate only because the
   bundle covers it.
10. backend final 2: the bundle has no prerequisites; a failed restore fails the
    clone and keeps the bundle; after the rename the refs must equal its heads.
11. backend final 3: a busy `clone.lock` makes `launch` claim nothing; it and
    `repos clone` say another clone runs and exit 1.
