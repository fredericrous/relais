+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# tidy the low review notes of the cutover logout probe

## Question

The third part of the `logout` scenario in `scripts/greenlift_cutover_scratch.py` (greenlift PR #1920, gamy-reef) left three low review findings unfixed. Fix each, or record why it stays:

- `settle_for` discards the exit status of its timing run.
- `coordinator_up` does not wait for a stopped coordinator to stop serving before it starts the next one.
- `probe` keeps a `settle=2` default that no caller uses.

The probe runs by hand on macOS; CI does not run this script. Filed from the leftovers of gamy-reef.

## Look at

- `scripts/greenlift_cutover_scratch.py`: `settle_for`, `coordinator_up`, `probe` and the `logout` scenario's third part.
- Plan: `docs/plans/2027-01-01-cutover-commands-do-not-trap.md`.

## Answer looks like

A PR that fixes the three findings (or states in the Resolution why one stays), with the `logout` scenario still passing when run by hand on macOS.
