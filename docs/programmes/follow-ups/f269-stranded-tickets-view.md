+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# One command lists the held tickets that still have an open PR

## Question

On 2026-12-18 it took `relais programme launches`, `gh pr list` and `greenbelay board` read together to learn that 17 follow-ups tickets were held with an open PR, most of them green. No single command says which held tickets have work waiting and why.

Should `relais programme show` (or a `stranded` listing) print, for each held or ended ticket: its PR, whether the head contains main, the state of its checks, and the hold reason? Is this the same data f266 needs to test a cause?

## Look at

- `relais programme launches --json` and `show`.
- `docs/programmes/fleet-orchestrator/t47-stranded-backlog-drains.md`, which measures a backlog and has no view of it.

## Answer looks like

The listing, with `--json`, tested on a fixture with one held ticket behind main and one with a red check; or a Resolution that puts it in an existing verb.
