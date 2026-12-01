+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A skill-only commit runs only the tests that read it

## Question

The pre-commit `cargo-test` gate ran the whole workspace suite (about 10 minutes, load 37) for a one-paragraph `claude-plugin/skills/relais/SKILL.md` edit (PR #675). Only `install::tests` reads that file. A commit touching only `claude-plugin/skills/**` should run `cargo test -p relais --lib install::`, not the workspace. The `@docs-exempt` rule (ADR-0087) does not cover it, since a test reads the file.

## Look at

- The relais `.amont`/greengate gate config that defines `cargo-test` and how it scopes by changed paths.
- `crates/relais/src/install` tests that read `claude-plugin/skills/**`.
- ADR-0087.

## Answer looks like

A commit touching only `claude-plugin/skills/**` runs the narrowed test command at pre-commit, shown by one gate receipt, and any other path still runs the full suite.
