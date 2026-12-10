+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# doctor names a dangling integration binary as not on PATH

## Question

t22 review (2026-11-27): `relais doctor` reports a dangling greentopo, or a dangling declared bin, as "not on PATH; install", while the run probe says "found at <path> but not runnable". Should doctor use the same `resolve_in` / `exists_in_any_form` check, so both say the same thing?

## Look at

- `crates/relais/src/doctor/mod.rs` around the integration probe (`default_bin`).
- `crates/greenlift-policy/src/tooling.rs`: `probe_integrations_in`, `exists_in_any_form`.

## Answer looks like

doctor prints the run probe's wording for a dangling binary, with a test that plants a dangling symlink.

## Resolution

gist: doctor and the run probe share one not-runnable check and sentence in greenlift-policy, so a dangling binary reads "found at `<path>` but it is not a runnable file" in both

Yes. `greenlift_policy::tooling` gains `not_runnable_in` / `not_runnable_on_path`
(the binary does not resolve as a file, but something of that name exists in
any form; a `bin` with a path is checked where it is) and
`not_runnable_detail`, the one sentence. The run probe uses them for every
required integration, a declared `bin` included (before, a dangling declared
bin read "not available on PATH"). `relais doctor`'s `integration_finding`
takes the check injected: required prints the run's sentence (✗), optional
prints a `!` warning that names the path and says to reinstall. The path and bin
are now in backticks. Tests plant a dangling symlink on both surfaces and
assert the same literal sentence. Plan:
[2026-12-10-doctor-dangling-bin-wording](../../plans/2026-12-10-doctor-dangling-bin-wording.md).
