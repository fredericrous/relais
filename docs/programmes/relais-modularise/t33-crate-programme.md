+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Cut the `greenlift-programme` crate out of relais (t02 row 8)

## Question

Move `programme` out of `crates/relais` into a new workspace member
`greenlift-programme` (`crates/greenlift-programme`), depending on
`greenlift-core` only. The binary reaches it by the new path; nothing else
moves. epic-vocabulary's t01 closed on 2026-12-16 with no rename, so the
crate takes the word "programme" and nothing waits any longer.

## Look at

- t02's Resolution table (`t02-seams.md`), row 8: the module, its size, and
  that it depends only on `procs`, `fsutil`, `paths` and `git_command`.
  Count its ties again: the module has grown since 2026-11-27.
- t04 (`t04-names.md`): the crate is `greenlift-<name>`, named once here.
- `docs/programmes/epic-vocabulary/t01-vocabulary.md`, Resolution: the word
  stays.
- t17 (`t17-crate-report.md`), Resolution: the shape of the last cut, and
  its recorded deviation (one commit for the move and the repoint).

## Answer looks like

- The crate builds alone (`cargo build -p greenlift-programme`) and the workspace builds with `cargo check --all-targets`; `cargo fmt --check` is clean.
- No cycle: the new crate names none of the crates above it; `cargo tree -p greenlift-programme` shows only its listed dependencies.
- No production file the move created or kept exceeds 700 non-blank lines unless it already did; say which ones are over, and file their splits (`programme/`, `cli/programme.rs`) as tickets.
- The `child-cycles-*` gates and the manifest gate scan the new crate.
- The full test suite passes; the Resolution lists what moved and the PR.
