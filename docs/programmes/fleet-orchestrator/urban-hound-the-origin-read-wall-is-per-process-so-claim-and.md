+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# the origin-read wall is per process, so claim and launch each get their own 30 s

## Question

The 30 s wall on `git remote get-url origin` reads (fresh-apple, PR #1614) is kept per
process. A `drive` starts `claim` and `launch` child processes, and each gets its own 30 s
wall, so a round with hung checkouts can still spend 30 s per child. Should the wall reach
the children (for example through an environment deadline or a shared file), and if so
what does a child do past it?

## Look at

- `crates/greenlift-programme/src/programme/load/origins.rs`: the wall and its single-flight
  cache, per process.
- The `claim` and `launch` spawn sites in `drive.rs`.
- Resolution of fresh-apple: "Not covered: the wall is per process".

## Answer looks like

A merged change, or a recorded decision not to extend the wall, with a test that a drive
with hung checkouts bounds the total of origin reads across its child processes.

## Resolution

gist: a drive pass names the checkouts whose origin it could not read to its `claim`, `launch` and `capacity` children, which do not ask them again to resolve a name.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/urban-hound-the-origin-read-wall-is-per-process-so-claim-and.md

The wall reaches the children as the pass's result, not as a deadline: a spent deadline
would also stop a child reading healthy checkouts, so it could not resolve a name the pass
had resolved. The pass sets `GREENLIFT_ORIGIN_TIMED_OUT` and `GREENLIFT_ORIGIN_NOT_READ`;
a child honours them only inside a pass. A name that needs such a checkout fails closed at
once with `not read: the drive pass could not read this origin`, and so does the shared
identity of a checkout whose read timed out.

Test: `a_passs_children_ask_no_checkout_whose_origin_it_could_not_read` in
`crates/greenlift/tests/programme_drive.rs` runs a real drive over three hung checkouts and
finds each asked once, by the pass, while its `capacity`, `claim` and `launch` children all
ran. With the sharing disabled, `claim` and `launch` each asked all three again. `capacity` takes the same list but needs no origin read in that test, so its
share is not proven there.

Not covered: a checkout that starts hanging after the pass read it still costs a child up
to its own wall; the identity of a checkout only left unread is still read, up to git's own
timeout; the drive's list of repositories reads origins outside the shared wall (ticket
`lush-toad`); the
stranded pass, event runs and ticket sessions keep their own wall.

Plan: `docs/plans/2026-12-29-pass-children-skip-unread-origins.md`.
