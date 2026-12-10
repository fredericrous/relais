+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Log a failed resume, and decide what a SIGTERM'd driver gets

## Question

Two gaps in the watcher (drive-only t22). A resume whose `.exit` file is non-zero is logged only as `resumed`; log it as `failed`. A driver closed with SIGTERM or SIGHUP (its terminal) runs SessionEnd, frees its claims and is never resumed: is that the wanted behaviour, or should such a driver be resumed too?

## Look at

- `relais programme watch --resume` in `crates/relais/src/` and t22's Resolution.
- `<state dir>/watch/resumed/` for the `.exit` files.

## Answer looks like

A merged change that logs a failed resume, and one line in the Resolution saying whether SIGTERM and SIGHUP drivers stay unresumed, with the reason.

## Resolution

gist: a resume that exits non-zero is now logged `failed <session>: its resume exited <code> (see <err>); resume it with: …` once, by the next `watch --all --resume` tick; SIGTERM and SIGHUP drivers stay unresumed. Plan `docs/plans/2026-12-10-watcher-failed-resume.md`.

- **Failed resume.** Each `--all --resume` tick reads the `<session>-<secs>.exit` files the detaching shell wrote under `<state>/watch/resumes/` and `<state>/watch/roots/resumes/`. A file holding a status is renamed `.exit.read`, and only the tick whose rename won logs it, so two concurrent ticks log it once. A non-zero status gives one line on stderr and in `actions.log` (slug `-`, `tickets=-`): `failed [root ]<session>: its resume exited <code>[ (likely signal <n>)] (see <stem>.err); resume it with: [cd <cwd> && ]claude --resume <session>`. The line is logged but does not make the tick exit 1. `prune` now also sweeps `roots/resumes`. Piped check with scratch `HOME`, `RELAIS_STATE_DIR` and `CLAUDE_CONFIG_DIR` and `RELAIS_LAUNCHER=/usr/bin/false`: statuses 2 and 143 planted, both lines logged once, a second run added nothing.
- **SIGTERM and SIGHUP drivers stay unresumed.** Such a signal is a close (the person closing the terminal, or `kill`), not a crash. Claude Code runs SessionEnd, which frees the claims and removes the registry file, so the session is no dead claim holder and the tick's drive (ADR-0092, `work.programme-map`) relaunches the freed tickets as fresh sessions. Resuming it would override the person's close, and no driver session is needed to finish a programme.
