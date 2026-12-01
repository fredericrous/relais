+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t17-a-dead-driver-is-noticed"]
repos = ["greenbelay"]
+++
# A pattern or port kill spares other Claude sessions

## Question

On 2026-11-25 a subagent's `pkill -f` or `lsof -ti :<port> | xargs kill` is inferred to have killed five sessions (t15, t17). Should a greenbelay rule, `kill-matches-a-session`, find the pids a `pkill -f`, `killall` or `lsof … | xargs kill` would hit, and ask for confirmation when one of them is a `claude` or `relais` process the caller did not start? Start from the greenbelay journal: how often does such a kill occur at all?

## Look at

- t15 and t17's Resolutions; greenbelay's `pkill-option-after-pattern` rule (6.16.0) and its confirm step; relais #590.

## Answer looks like

The journal count, and the rule built at `warn` or `confirm` with tests, or ruled out with the count as the reason.
