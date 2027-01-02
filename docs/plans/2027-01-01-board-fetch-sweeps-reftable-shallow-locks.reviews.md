# Full reviews: the board fetch sweeps reftable and shallow locks

Round 1: backend, lang:rust, tui, unix, each approve-with-changes.
Round 2: backend, lang:rust approve-with-changes (low only); unix, tui approve.
Codex (final): approve-with-changes, one medium.

## Carried into implementation
- The risk also covers a `git` that failed to spawn (`CommandEnd::NotRun` is swept): any lock removed then is another process's (codex, medium).
- "The sweep runs only after a killed fetch": name the subject (backend, low).
- The real-input check's holder is a `git` stub on `PATH` that stalls `fetch` and passes other subcommands to real git (backend, lang:rust, low).
- The reftable real check commits upstream first and fails on the lock without the change (lang:rust, unix, low).

## Rejected
- Drop the reftable sweep (backend): the ticket asks for it; `packed-refs.lock` carries the same whole-store risk.
- Name removed paths; add "remove it if no git is running" (tui, low): outside the ticket.
