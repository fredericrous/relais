+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A local `RELAIS_LAUNCHER` launch is marked as an actor

## Question

Filed from f71's Resolution (PR #820, "Found on the way"). `launch` sets a
launch record's `actor` to true for any `RELAIS_LAUNCHER` launch, even when
the detaching shell on this machine runs it. `actor` is meant for a session
that runs in a cluster actor: no registry entry, and a resume command that
continues it. `read_actors` (`crates/relais/src/programme/launch/record.rs`,
around line 369) collects every record with `actor` set, so a session that
the local shell runs can be read as a cluster actor. f71 worked around it in
`await_exit`, which keys on the exit file and ignores `actor`
(record.rs:188-191). Nothing else has been checked.

Should `actor` mean "cluster actor" only, and which callers of `read_actors`
and of the `actor` field depend on the current meaning?

## Look at

- `crates/relais/src/programme/launch/record.rs`: the `actor` field (around
  line 51), `read_actors`, and the comment in `await_exit` (around 188).
- The writer of `actor`: `crates/relais/src/cli/programme/launch.rs:273`
  (`args.actor`, the `--actor` flag, or a non-empty `RELAIS_LAUNCHER`).
- The reader that uses it to decide the session's registry:
  `crates/relais/src/cli/programme/watch.rs:98`.
- Other callers that branch on it, each of which changes behaviour for a
  local `RELAIS_LAUNCHER` launch: `crates/relais/src/cli/programme/launch.rs:288`
  (refuses a launch whose actor record is missing), `launch.rs:529` (skips the
  local viewer when `actor` is set), and `crates/relais/src/cli/programme/launches.rs:89,105,449`
  (liveness and heartbeat).
- `LAUNCHER_ENV` in `crates/relais/src/programme/launch.rs` (line 38).

## Answer looks like

Either a change that sets `actor` only for a cluster-run session, with a test
that a `RELAIS_LAUNCHER` launch run by the local shell has `actor = false` and
still gets its registry behaviour; or a Resolution that says why the current
meaning is right for every caller, with the callers listed.
