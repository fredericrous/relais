+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the lock sweep's repeat-signal deferral has one bound and a decision

## Question

Since dusty-saddle (greenlift PR #1924) the board fetch holds its signal guard through the ref-lock sweep, so a repeat SIGINT or SIGTERM there is only recorded. That can hold a repeat for about 10 s (two 5 s phases), or for as long as one filesystem call blocks. Rule `cli.signals.ctrl-c-exits` says cleanup is bounded by a timeout and a second Ctrl-C skips the rest of it, and no recorded decision grants this sweep an exception. Source: leftover of dusty-saddle (greenlift PR #1924).

Decision (decided-by: agent (ADR-0080)): keep the deferral, since skipping the sweep leaves a `<ref>.lock` that breaks the next fetch, and narrow it. Bound the whole sweep by one wall-clock limit that starts when a repeat arrives, so a blocked filesystem call cannot hold the exit past it, then exit 130 or 143 whatever the sweep's state. Record the exception in a decision record that `cli.signals.ctrl-c-exits` points to (scope: the board-fetch lock sweep).

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: `fetch_board`, `clear_fetch_locks` and their deadlines.
- greenlift `interrupt::reading()` and how a recorded repeat is acted on.
- `greentopo rule cli.signals.ctrl-c-exits`, and where the repository records local decisions.

## Answer looks like
A test sends a repeat signal into a sweep whose filesystem call blocks, and shows the command exits 130 (143 for SIGTERM) within the one bound. A decision record grants the sweep its bounded exception, and `greentopo resolve` finds it.
