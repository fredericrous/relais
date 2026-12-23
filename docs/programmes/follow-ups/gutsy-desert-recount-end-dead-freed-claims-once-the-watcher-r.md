+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2027-01-02"
+++
# Recount --end-dead freed claims once the watcher runs

## Question

f66's Resolution counted 0 claims freed by `relais programme watch --end-dead`
and 0 re-taken on 2026-12-23, but `--end-dead` had never run unattended on this
host: no relais launchd job was loaded. Once `relais install --watcher --write`
has run, has the watcher freed any claim, and did the same session re-take that
ticket within 10 minutes? A non-zero re-take is the rollback verdict for t22's
unattended `--end-dead`.

## Look at

- `~/.local/state/relais/claims/log.jsonl`: `release` lines from `--end-dead`,
  then `create` or `refresh` lines of the same session and ticket after them.
- `~/.local/state/relais/watch/actions.log`: the `freed` and `skipped` lines.
- Whether a relais launchd job is loaded (`launchctl list | grep relais`).

## Answer looks like

- If no watcher job is loaded: say so and stop. Report HELD wait; no verdict.
- Otherwise: freed count, re-taken count, and the verdict: keep unattended
  `--end-dead`, or roll it back (any re-take).

