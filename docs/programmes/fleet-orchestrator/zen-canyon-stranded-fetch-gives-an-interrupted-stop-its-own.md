+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# stranded fetch gives an interrupted stop its own CommandEnd variant

## Question


Filed from the answer of [keen-silo](keen-silo-programme-load-and-stranded-git-calls-sigkilled.md) (greenlift PR #1858, merged as e4ba9769b5): a low lang:rust code-review finding, left unfixed. In `stranded/repository.rs` an interrupted board fetch ends as the string `"interrupted"`; give it its own `CommandEnd::Interrupted` variant.

## Look at

- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`, `fn output`.

## Answer looks like

An interrupted fetch ends as `CommandEnd::Interrupted`, no string compare remains, and the stranded tests for SIGINT and SIGTERM still pass.

## Resolution

gist: an interrupted board fetch ends as `CommandEnd::Interrupted`, and the ref-lock sweep still runs for it

`impl From<ReadFailure> for CommandEnd` maps the two failures, and the line
printed (`git: interrupted`) is unchanged. `fetch_board`, landed by spicy-jar
(#1887), matches the new variant beside `NotRun`. The SIGINT and SIGTERM
stranded tests pass. Plan:
`docs/plans/2027-01-01-stranded-fetch-interrupted-variant.md`.
