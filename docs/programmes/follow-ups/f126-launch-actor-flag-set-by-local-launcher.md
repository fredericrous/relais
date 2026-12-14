+++
type = "task"
mode = "afk"
status = "closed"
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
(record.rs:189-193). Nothing else has been checked.

Should `actor` mean "cluster actor" only, and which callers of `read_actors`
and of the `actor` field depend on the current meaning?

## Look at

- `crates/relais/src/programme/launch/record.rs`: the `actor` field (around
  line 51), `read_actors`, and the comment in `await_exit` (around 189).
- The writer of `actor`: `crates/relais/src/cli/programme/launch.rs` (the
  `--actor` flag, or a non-empty `RELAIS_LAUNCHER`).
- The reader that uses it to decide the session's registry:
  `crates/relais/src/cli/programme/watch.rs`.
- Other callers that branch on it, each of which changes behaviour for a
  local `RELAIS_LAUNCHER` launch: `crates/relais/src/cli/programme/launch.rs`
  (refuses a launch whose actor record is missing, and skips the local viewer
  when `actor` is set), and `crates/relais/src/cli/programme/launches.rs`
  (liveness and heartbeat).
- `LAUNCHER_ENV` in `crates/relais/src/programme/launch.rs`.

## Answer looks like

Either a change that sets `actor` only for a cluster-run session, with a test
that a `RELAIS_LAUNCHER` launch run by the local shell has `actor = false` and
still gets its registry behaviour; or a Resolution that says why the current
meaning is right for every caller, with the callers listed.

## Resolution

gist: No change: `actor` means "the launcher is not the `claude` this host can see", and `RELAIS_LAUNCHER` is that declaration; every caller is right for a local `RELAIS_LAUNCHER` launch.

`launch` cannot tell a local `RELAIS_LAUNCHER` program from a cluster wrapper.
Both run through the same local detaching shell, with an `.exit` file beside
the record, and a wrapper that starts an actor and returns looks the same as a
fake that runs here. The variable is the person's declaration, documented as
"a wrapper that runs the session in a cluster actor" (the doc comment on
`LAUNCHER_ENV`) and
used by the cluster path and `RELAIS_LAUNCHER_RESUME`. The CHANGELOG
(an-t49) says a `RELAIS_LAUNCHER` launch "is recorded as a cluster actor"; it
also calls the variable the test seam the tests use, so the local use is known
and was accepted with it. Setting `actor` only
from `--actor` would make a real wrapper judged `dead` and relaunched, which
is the bug an-t49 fixed. A local fake that is read as an actor loses only what
`actor` costs, listed per caller:

- `launch.rs` record guard (refuses a launch whose record is missing): right
  for any launcher; the record is written either way.
- `launch.rs` local viewer (`Detach && !actor`): a custom launcher has no
  transcript for the viewer to follow, so skipping it is correct.
- `launches.rs` heartbeat (live transcript vs the record's): a custom launcher
  has no `claude` transcript under this host's projects directory, so the
  record's heartbeat is the only one there is.
- `watch.rs` / `read_actors`: a session with no process here reads `unknown`,
  never `dead`: the safe reading for a launcher whose process this host cannot
  identify. The cost: a local `RELAIS_LAUNCHER` session that dies with no
  tombstone stays `unknown`, `--end-dead` does not free its claim, and the
  claim holds until it expires (8 h). `watch` does not read the `.exit` file.
  Accepted: the declared users are tests and cluster wrappers; a follow-up may
  let `watch` read the exit file for an actor that has one.
- `actor_resume` (`launch.rs`): a resume command is recorded only for an
  actor; for a local launcher with `RELAIS_LAUNCHER_RESUME` unset it is `None`.
  Right as is.
- The `unknown <session>: runs in a cluster actor` stderr line (`watch.rs`):
  wording is wrong for a local fake but only advisory.
- `await_exit` keys on the exit file, not `actor`, for exactly this reason.

Nothing depends on `actor` meaning "cluster" beyond "not visible to `pgrep`".
No code change. The `record.rs` doc comment on `actor` says "cluster actor";
the `await_exit` comment says any `RELAIS_LAUNCHER` sets it, local or not.
