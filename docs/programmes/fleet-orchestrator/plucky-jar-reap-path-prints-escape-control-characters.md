+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# reap path prints escape control characters

## Question

Filed from the leftovers of [chalky-lodge](chalky-lodge-headless-reap-and-stranded-prints-escape-control.md) (greenlift PR #1865, merged as eed99a6fd3).

chalky-lodge escaped the slug and repository names of the `reap` and `stranded` prints. Two prints still write a raw path, which a directory name can fill with a line break or an ESC: "could not clear the attempt on `<path>`" in `crates/greenlift-programme/src/programme/reap.rs` and "could not delete `<path>`" in `reap/give_back.rs`. Both were read from the code, not reproduced. Escape the path in both through the same escape. The closed-stderr problem of the second belongs to `bright-fiord`.

## Look at

- `crates/greenlift-programme/src/programme/reap.rs` and `reap/give_back.rs`.
- `holders::escaped`.

## Answer looks like

A test gives each print a path holding `\n`, `\r` and ESC and finds the line whole, with the control characters escaped.


## Handoff

2027-01-01: held, not closed. The change is committed on `prog/fleet-orchestrator/plucky-jar-reap-path-prints-escape-control-characters` ("fix(programme): escape paths in reap messages"). No pull request is open.

- relais run `run-663fffded5cc2-c80` ended `blocked` (`admission_wait_exhausted`). Its candidate failed `pre-commit-cargo-test` on `ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused` (the open ticket olive-reef), and the base-tree check then waited too long for a host slot.
- The candidate was applied by hand, with `shown_path` moved to `say.rs` because importing `load` from `reap` closed a module cycle.
- Observed: `pre-commit-clippy` and `module-cycles` pass; `cargo test -p greenlift-programme --lib -- programme::reap only_control_characters_are_escaped` passed 62 of 62 before the rebase onto 8717aec509.
- Next: the full suite, the implementation review with the `lang:rust` and `unix` profiles, the Resolution with `status = "closed"`, the pull request and the merge.
