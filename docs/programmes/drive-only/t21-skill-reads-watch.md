+++
type = "task"
mode = "afk"
status = "open"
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
