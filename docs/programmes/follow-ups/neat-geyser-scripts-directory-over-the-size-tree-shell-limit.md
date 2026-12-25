+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# scripts directory over the size-tree shell limit

## Question



Filed from the t45 finish run (PR #1236), 2026-12-25. On the push of #1236 (base `6a54fc9b23`), `pre-push-greenspotter-size-tree` warned `shell directory scripts: 866 lines (>= 800)`, with the remedy "raise shell_dir_lines in greenspotter.toml, or split". #1236 did not touch `scripts/`, so main already carries the warning. The gate only warns.

## Look at

- `scripts/` (which shell scripts make up the 866 lines) and `shell_dir_lines` in `greenspotter.toml`.

## Answer looks like

`scripts/` is under 800 lines, through a split into subdirectories along what the scripts serve, or by moving a script's logic into the crate. Or `shell_dir_lines` is raised with a stated reason, if no split reads better.
