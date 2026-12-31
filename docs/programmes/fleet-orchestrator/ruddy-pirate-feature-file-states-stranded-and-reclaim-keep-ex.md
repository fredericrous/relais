+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# feature file states stranded and reclaim keep exit status on closed stderr

## Question

Filed from the leftovers of [sour-snail](sour-snail-stranded-and-reclaim-notes-survive-a-closed-stde.md) (greenlift PR #1853, merged as 9bb142b2c8). `programme stranded` and `programme reclaim` now keep their own exit status when stderr is closed, but no file under `features/` says so. The feature file should state that the stranded pulls-cache note and the reclaim report notes keep their exit status when stderr is a closed pipe, in the same wording as the other closed-stderr feature statements.

## Look at

- The `features/` files that already state closed-stderr behaviour for other commands (for example the stop-a-running-command and reap paths), to copy their wording.
- `crates/greenlift/src/cli/programme/stranded/repository.rs` and `crates/greenlift/src/cli/programme/reclaim.rs`, to confirm what the notes do now.

## Answer looks like

A `features/` file for `programme stranded` and `programme reclaim` states that both keep their own exit status when stderr is closed, and the feature-file lint passes.
