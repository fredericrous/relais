+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t20-programme-watch"]
repos = ["relais"]
+++
# The driver's refill reads watch

## Question

Does the driver's refill relaunch a dead ticket session and report a silent one without waiting 8 hours (t17)?

## Look at

- t17's Resolution; `claude-plugin/skills/programme/SKILL.md`, Drive a programme, steps 1 and 5.

## Answer looks like

SKILL.md steps 1 and 5 name `relais programme watch`, and the 8-hour resume wait applies only to a session `watch` reports alive.

## Resolution

decided-by: agent (ADR-0092). Plan `docs/plans/2026-12-03-skill-reads-watch.md`.

gist: at every refill the driver runs `relais programme watch --json --end-dead`, relaunches a ticket only on a `freed <session>` line, holds a `silent` or `unknown` session with its resume command, and waits out the 8-hour claim only for an `alive` one.

- **Step 1** runs `watch` before the frontier, stdout and stderr in a fresh `mktemp -d`. A `dead` row relaunches only on its `freed` stderr line with no `failed` line (`freed {session}: {n} claims`, `cli/programme/watch.rs:203`); `skipped … now holds no claim` relaunches nothing; its tickets are claimed and launched again even with a `prog/` branch. A `dead` row with a `failed` or `lock busy` line or none, and an `unknown` row, print `<ticket>: held: watch unknown (claude --resume <session>)`; `silent` prints `held: silent <n> min` and keeps its claim. A failed `watch` relaunches nothing.
- **Step 5** waits on another session's claim only while `watch` reports it `alive`. Step 0's `unrecorded` row points to step 1. The ticket protocol continues a relaunched ticket in its branch's existing worktree.
- **Pinned** in `the_programme_skill_drives_an_approved_map_to_its_end`; each new phrase is absent from the pre-edit text.

Fog made precise: the refill frees and relaunches by itself, so a dead ticket session costs one refill, not 8 hours; a dead driver still needs t22's watcher, since no refill runs without it.
