+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the feature file states that `programme stranded` and `programme reclaim` keep their own exit status when stderr is a closed pipe.

`features/work-programme-tickets.md` holds one rule for both, under Rules, after the rules on the notes' heads. No other feature file stated closed-stderr behaviour, for `reap` or a stopped command either, so there was no wording to copy. The nearest is "a closed output pipe ends quietly" in `features/watch-host-slots.md`.

The rule places the reclaim report notes where the code says them on stderr: `reclaim_for`, which a tick and a clone that needs room call. `programme reclaim` itself prints its report on stdout. The rule does not claim that a whole tick survives a closed stderr, since other lines of a tick still print with `eprintln!`.

Checked: `greencrag check` exits 0 (0 errors; its 5 `after-malformed` warnings are on lines this does not touch), and the closed-stderr tests of `stranded`, `reclaim`, `reap` and `tick` pass.
