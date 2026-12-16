+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "greengate"]
+++
# relais pins `linux_gate_waiting` against greengate's copy of the text

## Question

Filed from t42's Resolution. greengate prints t40's waiting-gate place lines from hand-copied string literals (greengate `cluster/detached/collect.rs` `linux_place_line`), and relais's `Placement::linux_gate_waiting` has no production caller. Nothing fails if either copy drifts. Should greengate expose the two strings as a public function that a relais test pins `linux_gate_waiting` against (or the reverse), or move the strings to a crate both depend on?

## Look at

- relais `crates/greenlift-ledger/src/placement.rs` `linux_gate_waiting` and its tests.
- greengate `crates/greengate-runtime/src/cluster/detached/collect.rs` `linux_place_line`.
- `harness.tool-boundaries`: relais takes greengate's crates, not the reverse.

## Answer looks like

A decision and the smallest change that makes a drift in either copy fail a test, or a reason to leave it.

## Resolution

gist: the two copies stay as they are; each repository pins the same literal text in its own test, and no shared crate or cross-repo test is added.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f176-pin-linux-gate-waiting-to-greengate.md

Checked against both sources. relais's `placement.rs` test asserts `linux_gate_waiting(false/true).line()` against two literal lines, and greengate's `a_queued_linux_gate_says_its_place_under_both_policies` asserts the same two lines, so a change to either string fails its own repository's test, and greengate's doc comment names the relais function. A test that reads the other repository's function would need relais to depend on a greengate runtime crate (relais links only std-only `greenharness-slots`, per `harness.tool-boundaries`) or a new shared crate and a greengate release: a cost out of proportion to two display strings. `Placement::linux_gate_waiting` has no production caller in relais, so a drift cannot reach a person through relais. Reopen if relais starts printing these lines itself.
