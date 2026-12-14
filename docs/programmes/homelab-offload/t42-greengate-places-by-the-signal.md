+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: greengate PR #743 prints t40's place line under a queued record in `rehearse --status` for each waiting `x86_64-linux` gate; the `platform=any` half was already greengate ADR-0024.

- `platform=any`: already done before this ticket. greengate ADR-0024 (follow-ups f61/f63, #734; piloted by f64, #740) supersedes ADR-0016's executor order by t08's signal. Nothing was added for it here.
- `x86_64-linux`: greengate cannot call relais's `Placement::linux_gate_waiting` (no dependency either way; `harness.tool-boundaries`), so it prints the same text itself and pins it in its tests: `  <gate>: place cluster  reason cluster-unavailable: lane quota full, waiting`, or `place deferred  reason deferred-to-ci: x86_64-linux gate, lane quota full, CI runs it` when `onBusy` is `defer`. `linux_gate_waiting` therefore keeps no production caller in relais; the two copies change together.
- Limits, from the review: the line is inferred from the queued phase (no quota signal is read); the policy is read at status time, not queue time; `GREENGATE_ON_BUSY=now` reads as `wait`; both lines pass 80 columns (pinned to t40's text); no end-to-end `rehearse --status` run, the unit tests carry the claim.
- Release: PR greenharness/greengate#743, in the next greengate minor release (not yet cut when this closed).
- Follow-up: [f175](../follow-ups/f175-pin-linux-gate-waiting-to-greengate.md).
- Plan: greengate `docs/plans/2026-12-14-linux-gate-waiting-says-its-place.md`.
