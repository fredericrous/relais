+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["lucid-rain-stop-the-0-129-0-processes-the-rolled-back-insta"]
repos = ["relais"]
+++
# build the one-shot job that switches this Mac to greenlift

## Question

Build the one-shot launchd job that switches this Mac from relais to greenlift, as
mild-goat's Resolution ("The one-shot job", steps 1 to 9) specifies. It is a script in
this repository, with its launchd plist written at arm time and removed when the job
ends. It does not arm the job: the person arms it with one command, and the arming
ticket supplies that command.

The job stages the release under `~/.local/state/greenlift-cutover/`, stops the
orchestrator, drains claims and runs for at most 12 hours, freezes the tick loop,
clears `~/.local/state/greenlift`, migrates from the staged binary, swaps the binary
and installs the plugin, verifies while still stopped, then starts the orchestrator
again. Each phase and the outcome go to `~/.local/state/greenlift-cutover/receipt.json`.
On a failure in steps 5 to 8 it reverts as the Resolution says. The script neither reads
nor edits `machine.toml`, and grants no trust.

## Look at

- mild-goat's Resolution, "What the job does, in order" and "On a failure in steps 5 to 8".
- raw-fabric's runbook, `docs/programmes/relais-modularise/raw-fabric-this-machine-switches-to-greenlift.md`,
  for the plugin and hooks install that step 7 follows.
- lucid-rain's Resolution (the 0.129.0 processes were already gone).
- `greenlift migrate --dry-run`, `greenlift migrate --revert` and `relais orchestrator stop`
  for the exact commands the steps call.

## Answer looks like

A merged script, plus a scratch-`HOME` run that shows:

- the switch end to end (migrate, swap, verify, start), with the receipt written at each phase;
- a revert from each of steps 5, 6, 7 and 8, each leaving 0.125.0 able to read its state
  and the stop lifted only if it was the job's own;
- the 12-hour drain wall, with `drain_timeout` and the holders recorded.

The job is done when those are in the PR. It must not arm itself and must not be loaded on
this Mac.

## Resolution

gist: `scripts/greenlift-cutover.py` is the one-shot job; the person arms it with `/usr/bin/python3 scripts/greenlift-cutover.py arm`, and `cancel` stops it before it changes anything.

The command, for the arming ticket, run from a terminal outside any Claude
session, in a relais checkout on an up-to-date `main`:

```bash
/usr/bin/python3 scripts/greenlift-cutover.py arm
```

It asks, downloads v0.129.0 with `gh`, checks it, and loads the launchd agent. It
refuses inside a Claude session, with a path override set, or on external
coordination. The record is `~/.local/state/greenlift-cutover/receipt.json`.

The scratch-`HOME` run is `python3 -I scripts/greenlift_cutover_scratch.py
--release <dir with the archive and SHA256SUMS>`; its 16 cases are in the plan,
`docs/plans/2026-12-30-greenlift-cutover-job.md`. Not tried: launchd itself,
which the harness replaces with a stand-in, and the real tick loop.

Two facts the arming should know. This Mac's `settings.json` is not in
greenlift's canonical form, so the install exits 13 and the hooks keep saying
`relais hook`, which greenlift serves, until `chezmoi apply`. The new
`/usr/local/bin/relais` and `greenlift` are regular files, to remove before
`brew install`.
