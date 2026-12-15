+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `watch` reads the `.exit` file of an actor session that has one

## Question

Filed from f126's Resolution. A session launched through `RELAIS_LAUNCHER` on
this machine has an `.exit` file beside its launch record, but `watch` does not
read it: with no process visible to `pgrep` and no tombstone it reads
`unknown`. If that session dies, `relais programme watch --end-dead` never
frees its claim, and the claim holds until it expires (8 h). f126 accepted the
cost because the variable's only local users are tests.

Should `watch` read the `.exit` file for an actor record that has one, and
report such a session `dead` once the file shows it exited, so `--end-dead`
frees the claim?

## Look at

- `crates/relais/src/cli/programme/watch.rs` and `read_actors` in
  `crates/relais/src/programme/launch/record.rs`: where an actor reads
  `unknown`.
- `await_exit` in `record.rs` (around line 189): already keys on the exit file
  and ignores `actor`.
- f126's Resolution for the callers of `actor` and why a wrapper that starts a
  cluster actor and returns must still not read as `dead`.

## Answer looks like

A decision with a test: either `watch` reads the exit file for an actor that
has one, with the case of a wrapper that returns at once covered, or a
Resolution that says why the 8 h expiry is enough.

## Resolution

gist: No change: the `.exit` file cannot tell a wrapper that returned from a session that died, so `watch` keeps an actor `unknown` and the 8 h expiry stands.

The `.exit` file is written by the detaching shell when the *launcher
program* exits (`await_exit`, `record.rs`). For a cluster wrapper that starts
an actor and returns, that is moments after the launch, status 0, while the
actor works for hours. A local `RELAIS_LAUNCHER` fake that ran to the end
writes the same file with the same status. So for an exit status of 0 the
file says nothing about the session, and reading it as `dead` would free the
claim of a live actor and get it relaunched: the bug an-t49 fixed and f126
kept guarded.

A non-zero status is no safer a rule. A wrapper may report a failed hand-off
or a transient error after the actor started, and the launcher is the
person's declared program with no contract on its status. Freeing on it
trades a bounded cost (a dead local fake holds its claim until the 8 h expiry,
and `--end-dead` leaves it `unknown` with a stderr line naming it) for an
unbounded one (two sessions on one ticket).

The cost stays what f126 listed: only a local `RELAIS_LAUNCHER` session that
dies with no tombstone is affected, and its declared users are tests. A
cluster-side exit signal (the actor's own tombstone or heartbeat, as
`launches.rs` reads for the record's heartbeat) is the sound way to show an
actor gone; it needs the wrapper's contract and is a design of its own, not a
`watch` change. Reopen with `status = "open"` if a real local launcher
appears.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f165-watch-reads-exit-file-for-actor.md
