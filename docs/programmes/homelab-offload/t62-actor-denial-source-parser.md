+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# relais reads an actor's denials from the gateway log, with the Unknown conditions

## Question

t51 settled the coverage rule for an actor's denials: verified for the
gateway's denial lines for the actor's SAN in the run window, suspected for
NXDOMAIN counts from the actor's own output, never Complete, Unknown when the
log cannot be read or does not reach back to the run's start. Nothing parses
the gateway log yet, so t10's `Coverage` has no actor source.

Build the actor denial source: parse the two JSON denial forms (a
`chain":"denied"` clienthello line, and a `status":403` line with
`upstream":null` and no `via_upstream` details), accept t46's
`[egress] code=403` form if a gateway build prints it, and return Unknown on
the conditions t51 lists.

## Look at

- t51's Resolution, "What a denial looks like in this log" and "Coverage rule".
- t10's Resolution and `Coverage` in the denial report.

## Answer looks like

A parser with a test over the three lines quoted in t51 (two verified, one
without an upstream), a test that `via_upstream` 403 lines are not counted,
and a test that a read failure or a log starting after the run's start gives
Unknown.

## Resolution

gist: `relais::actor_denials::read` parses the gateway log for one actor's SAN: verified for `chain":"denied"` and upstream-less 403 lines (and t46's `code=403` form), a suspected NXDOMAIN count from the actor's output, never Complete, Unknown when the read fails, the log starts after the run, or the SAN has no line despite an allowed call.

The module is pure (log text in, `ActorDenials` out), so the coordinator's later `kubectl logs` read (t51 follow-up 2, the Role) only has to feed it. Tests cover the three t51 lines, `via_upstream` 403s not counted, a read failure and a late log start giving Unknown, plus SAN and run-window filtering. It defines its own `Coverage` (Incomplete | Unknown) because the old sandbox's `Coverage` no longer exists in the tree; merging it with a future report type is for whoever builds the report.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t62-actor-denial-source-parser.md
