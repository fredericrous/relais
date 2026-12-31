+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# stranded and reclaim notes survive a closed stderr

## Question

Filed from the leftovers of [brave-hazel](brave-hazel-reap-stranded-take-and-reclaim-print-later-lines.md) (greenlift PR #1790, merged as 0aab993559); it predates that change.

The stranded pulls-cache note (`crates/greenlift/src/cli/programme/stranded/repository.rs`) and the reclaim report notes (`crates/greenlift/src/cli/programme/reclaim.rs`) still print with `eprintln!`, which panics when stderr is a closed pipe (`programme stranded 2>&1 | head`), so the command exits 101. The plan-holder notes print through `say_notes`, which [arctic-cave](arctic-cave-reap-path-eprintln-calls-panic-on-a-closed-stder.md) already covers; this ticket is the other two. Should they print through a writer that drops a closed-pipe error, as the reap's note now does through `say`?

## Look at

- The `eprintln!` calls for these notes in `stranded/repository.rs` and `reclaim.rs`.
- `say` in the reap path, which brave-hazel used for its note.

## Answer looks like

A test runs each command with stderr a pipe closed by the reader and a note to print: it exits with its usual status, not 101, and prints no panic.

## Resolution

gist: `programme stranded` and `programme reclaim` keep their own exit status when stderr is closed.

Yes. Every stderr line in `reclaim.rs`, `stranded.rs`, `stranded/repository.rs`, the drive's `tell` and `floor_or_default` drops its write error (`ctx::say`, `programme::say` in the programme crate), and `clippy::print_stderr` is denied there. Plan: [stranded and reclaim survive a closed stderr](../../plans/2026-12-31-stranded-reclaim-survive-closed-stderr.md).
