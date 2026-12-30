+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = ["salty-harbor-build-the-one-shot-job-that-switches-this-mac-to"]
repos = ["relais"]
+++
# arm the job that switches this Mac to greenlift

## Question

Arm the one-shot job built by salty-harbor, which switches this Mac from relais to
greenlift. This is held for the person: the job's plugin install records the
session-routing and learning envelopes, which the relais guard keeps for the person
(mild-goat's Resolution, "Why the person arms it").

The exact command is the one salty-harbor's merged script prints, at its arm step,
with the staged release it checks against `SHA256SUMS`. Run that command from a
terminal outside any drive session, with the orchestrator running. The job stops the
orchestrator itself, drains for at most 12 hours and then starts it again.

Before arming, check that this Mac's coordination is not `external`: arming refuses
when it is.

Once the job has ended, release fluent-ferry's hold: it then only reads
`~/.local/state/greenlift-cutover/receipt.json` and `relais --version`.
