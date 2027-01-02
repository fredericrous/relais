+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Main-red guard caches a run's jobs by run id, so a passing re-run stays red

## Question

The main-red guard keys a run's jobs cache by run id only
(`jobs_path` and `read_jobs` in `crates/greenlift-programme/src/programme/main_ci.rs`).
A re-run keeps its run id, so the first attempt's failure stays cached and a
passing re-run does not clear the red. Fix the cache so a re-run's result
replaces the first attempt's (key by run id and attempt, or re-read a run whose
attempt count changed), and add a regression test for it.

Also find why the guard reads `garage-operator` green for some minutes between
reds. The session saw it go green and red again six times from 2026-12-28 to
2027-01-01 on the same `d7163d110`, with `main_red_stuck` lines, and did not
find the cause.

Seen on `fredericrous/garage-operator`, run 45769517250, red on `Build and Push`
since `d7163d110`. Run 45769517250 passed on its second attempt (2026-12-21),
but the cached jobs file written 2026-12-20 still holds the first attempt's
failure.

Decided (`decided-by: agent (ADR-0080)`): keep the guard on and fix the cache.
Source: the fold of f292 (`docs/programmes/follow-ups/f292-main-red-guard-recount.md`).

## Look at

- `crates/greenlift-programme/src/programme/main_ci.rs`: `jobs_path`, `read_jobs`, and the cache refresh loop.
- `<state>/orchestrator/main-ci/jobs/` for the cached file of run 45769517250.
- `<state>/orchestrator/events.jsonl`: the `main_red` and `main_green` lines for `garage-operator` from 2026-12-28 to 2027-01-01.

## Answer looks like

- The cache is keyed so that a re-run's attempt replaces the first attempt's result; a test fails on the old key and passes on the new one.
- A passing re-run of run 45769517250 reads as green on the next refresh.
- A short note on why the guard went green between the six reds, or a clear statement that the cause is not yet found, with the lines that show it.
