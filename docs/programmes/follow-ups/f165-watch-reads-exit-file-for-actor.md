+++
type = "task"
mode = "afk"
status = "open"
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
