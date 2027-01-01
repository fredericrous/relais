+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the refusal, claim and waits error prints send raw text to the terminal

## Question

Filed from the leftovers of [upbeat-yarn](../fleet-orchestrator/upbeat-yarn-an-error-that-ends-a-command-escapes-control-cha.md) (greenlift PR #1917, merged as 2f63ed09b2). That fix escapes the ending error in `cli/mod.rs` and leaves the `<command>: <message>` refusal print as it is. Three prints still send their text raw to the terminal: the refusal print (`cli/decision_record.rs`, `print_refusal_with`), and `greenlift: {error}` in `cli/programme/claim_cli.rs` line 73 and `cli/programme/waits.rs` line 353. The two `greenlift: {error}` lines were spotted by the unix review and not checked against [plucky-jar](../fleet-orchestrator/plucky-jar-reap-path-prints-escape-control-characters.md) or [stern-stork](stern-stork-origin-exit-failure-message-escapes-control-char.md). Read from the code, not reproduced.

## Look at

- `crates/greenlift/src/cli/decision_record.rs`, `print_refusal_with`.
- `crates/greenlift/src/cli/programme/claim_cli.rs` line 73 and `crates/greenlift/src/cli/programme/waits.rs` line 353.
- `crates/greenlift/src/cli/mod.rs` and `ctx::ending_error`, the escape rule the upbeat-yarn fix uses.
- Plucky-jar's and stern-stork's Resolutions, to see whether either already covers one of these prints.

## Answer looks like

Each print escapes control characters the way `ctx::ending_error` does, keeping tabs and line breaks, with a test that puts an ESC in the error text and finds no raw ESC on stderr. Or a Resolution that names a print staying raw and why, checked against plucky-jar and stern-stork.
