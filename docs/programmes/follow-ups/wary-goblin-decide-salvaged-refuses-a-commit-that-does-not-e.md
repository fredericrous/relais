+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# decide salvaged refuses a commit that does not exist

## Question

Filed from fleet-orchestrator's glad-cloud (2026-12-30). Its session answered
`run-663d4a4660fa1-8912` with `salvaged` and a `candidate` sha that does not
exist (`8bf6e9248983…`, note "placeholder"). relais recorded it: a commit it
cannot find is only `Containment::Unreachable`, said on stderr after the write.
The run now reads `accepted_by_person` for good, because a second answer is
refused.

Refuse the answer before the write when the run's repository is readable and
the sha names no commit in it. Keep recording `unknown` when the repository
or the patch is gone. Decide whether a wrong salvage can be corrected on
record, and correct that run's entry if so.

The `accepted_by_person` label of a salvage is
[nifty-window](nifty-window-salvaged-runs-are-labelled-accepted-by-person.md)'s.

## Look at

- `salvage_command` and `salvage_containment` in
  `crates/greenlift/src/cli/salvage.rs`; `containment_of_run` in
  `greenlift_routing::learn::salvage`.

## Answer looks like

`salvaged` with an unknown sha exits as invalid input, writes nothing and
leaves the decision open, with a test; a test keeps the `unknown` record for a
repository that is gone.
