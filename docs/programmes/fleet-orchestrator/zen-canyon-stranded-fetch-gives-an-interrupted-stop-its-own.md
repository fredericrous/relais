+++
type = "task"
mode = "afk"
status = "open"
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
