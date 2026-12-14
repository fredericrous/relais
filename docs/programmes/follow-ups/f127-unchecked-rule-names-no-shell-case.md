+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The "unchecked" rule does not say what `wait` prints without a shell

## Question

Filed from f71's backend review. `features/work-programme-tickets.md` (Rule 7,
line 157) says a waited-on session's report "left without a status is said to
be unchecked". But `programme wait` stays silent on `ExitRead::NoShell`
(`crates/relais/src/programme/launch/record.rs`, around line 193): a session
with no `.exit` file, such as a remote session or a non-Unix host. Nothing
prints for it, so the rule as written overstates what a person is told.

Should the rule name the no-shell case as silent, or should `wait` say
"unchecked" for it too?

## Look at

- `features/work-programme-tickets.md`, Rule 7 (around line 157).
- `crates/relais/src/programme/launch/record.rs`: `ExitRead::NoShell` and its
  callers in `await_exit`.
- `crates/relais/src/cli/programme/launches.rs` (around line 369), which also
  treats `NoShell` as no status.

## Answer looks like

Either the rule's wording narrowed to name the no-shell case as silent, with
the reason (no shell can write a status here), or `wait` prints the unchecked
warning for `NoShell` too, with a test that pins whichever is chosen.

## Resolution

gist: `wait` stays silent for the no-shell case; Rule 7 now names it, and a test pins it.

A session with no `.exit` file (remote, non-Unix) has no shell that could write a
status, so a missing one says nothing about its report. Rule 7 in
`features/work-programme-tickets.md` names both cases. `ExitRead::is_unchecked`
(Gone, TimedOut) drives the warning; the `NoShell` test asserts it false.
