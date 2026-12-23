+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-23"
+++
# Count claims `--end-dead` freed that their session took back

## Question

`relais programme watch --end-dead` (drive-only t20) frees a `dead` session's claims. A false `dead` frees a live session, which then claims its ticket again. How many claims did it free, and how many did the same session re-take within 10 minutes? t22 runs `--end-dead` unattended only while that count is 0.

## Look at

- `<state dir>/claims/log.jsonl`: `release` lines from `--end-dead` and `create` or `refresh` lines of the same session and ticket after them.
- The `freed` and `skipped` stderr lines t22 keeps.

## Answer looks like

Freed count, re-taken count, and the verdict: keep unattended `--end-dead`, or roll it back (any re-take).

## Resolution

gist: 0 claims freed by `--end-dead`, 0 re-taken; t22's watcher is not installed on this host, so keep `--end-dead` unattended only while this stays 0 (re-count once it runs).

Counted 2026-12-23 from `~/.local/state/relais/watch/actions.log` (347 lines:
336 `herdr:`, 10 `failed root pass`, 1 `skipped`; no `freed`, `failed …; retry`
or `gave up` line) and `claims/log.jsonl` (the claim log records `release`
with no cause, and none of its 3 `end-dead` mentions is a release). No
relais launchd job is loaded, so the watcher t22 describes has never run
`--end-dead` here. Verdict: nothing to roll back; the count is 0 but carries
no evidence about false `dead` verdicts until the watcher runs. Re-run this
recount (`freed <session>` lines, then `create`/`refresh` of the same session
and ticket within 10 min) a week after `relais install --watcher --write`.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f66-end-dead-retaken-claims.md
