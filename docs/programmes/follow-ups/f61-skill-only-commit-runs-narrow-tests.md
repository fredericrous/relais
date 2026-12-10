+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: no change; since ADR-0100 no test suite runs at commit or push here, so a skill-only commit runs none.

The cost this ticket measured (PR #675, a whole-workspace `cargo test` at
pre-commit for a SKILL.md paragraph) no longer exists. `greengate.conf`
carries `skip  cargo-test` since c9716e568 (2026-12-09, decisions ADR-0100,
`ci.test-gate-stage`): `greengate list --json` reports both
`pre-commit-cargo-test` and the built-in `pre-push-cargo-test` as
`status = "skipped"`, so a commit touching only `claude-plugin/skills/**`
runs no test gate at all, which is narrower than `cargo test -p relais --lib
install::`. Every other path runs none either; CI's full `cargo test` on the
pull request is the proof before merge.

A narrowed declaration would only matter to the one caller that still runs
the gate: a relais run's acceptance, `amont run --stamp
pre-commit-cargo-test` (ADR-0013), which names the full id and runs the whole
suite on any tree. Narrowing that by path would let a stamp cover less than
its name says, so it is not done here; a run that changes only a skill still
pays the full suite in its verification.

