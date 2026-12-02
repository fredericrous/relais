+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A command that says how many tickets may start

## Question

Step 2 of the driver in `claude-plugin/skills/programme/SKILL.md` says capacity is "3 minus this driver's unfinished ticket sessions, capped by the free slots in `greengate slots --json`". The 3 copies a cap the host already publishes, and a held slot is not a session. Build `relais programme capacity [--dir <dir>] [--json]` as t12 specified, with the laptop pool only, and make step 2 read it.

## Look at

- t12's Resolution: the output shape and the laptop pool rule (`cap - held_by_driver - held_by_others`, holders told apart by `session`).
- The `greenharness-slots` read that `relais doctor` already uses, and the Launcher trait and `launches/<id>.json` files from t05.
- The skill's step 2 and the `programme` tests that pin its wording.

## Answer looks like

The command, exit 0 with `free` on stdout and `pools` in `--json`; a test for each of: no holders, a holder of another session, a holder of the driver's own session (not counted twice), `greengate` absent; step 2 of the skill using it with no constant 3; a measured run on this host.

## Resolution
