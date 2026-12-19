+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Page `main_red` and `main_red_stuck` through the notifier

## Question

Filed from the main-red guard plan (Non-goals). The guard appends
`main_red`, `main_green` and `main_red_stuck` to
`<state>/orchestrator/events.jsonl`, but the notifier pages none of them.
Should `main_red_stuck` (a red main held longer than 6 h) page the person,
and should `main_red` appear in the digest?

## Look at

- `crates/greenlift-programme/src/programme/notify.rs`: which event kinds
  page and which go to the digest.
- `crates/relais/src/cli/programme/drive/main_red.rs`: where the three event
  lines are written.

## Answer looks like

The notifier maps `main_red_stuck` to a page (once per red) and `main_red`
and `main_green` to digest lines, with a test on each. Or a Resolution that
says why the events file alone is enough.
