+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greengate"]
+++
# greengate decides platform=any placement by the t08 signal and calls linux_gate_waiting

## Question

t08's Follow-ups and t40's Resolution both name greengate as the caller that is still missing. Greengate (amont's checkout) must decide a `platform=any` gate's place by t08's laptop-load signal, and must print a waiting `x86_64-linux` gate's place by calling `Placement::linux_gate_waiting` (relais, t40): `place cluster  reason cluster-unavailable: lane quota full, waiting`, or `place deferred  reason deferred-to-ci: ...` when the gate's `onBusy` is `defer`. Until it does, `linux_gate_waiting` has no production caller.

## Look at

- t08's Decision and its Follow-ups; t40's Resolution, "greengate calls `linux_gate_waiting`".
- greengate ADR-0016's executor order. ADR-0080 (t08) supersedes it for `platform=any` gates, but the superseding record in greengate is not yet written: t08 says "the change is a follow-up that writes that superseding record".
- t38 (greengate places and sizes `x86_64-linux` gates, closed) and t39 (land publishes the cluster block).

## Answer looks like

Greengate writes the superseding record for ADR-0016's executor order and applies the t08 order to `platform=any` gates in opted-in repositories. It prints the place through `linux_gate_waiting` for a waiting `x86_64-linux` gate, with a test on each. The Resolution names the greengate release.
