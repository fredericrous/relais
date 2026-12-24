+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# verification profile scoped by crate

## Question

relais's `verification.profiles.default` runs the whole workspace's tests, so a run that touches only `greenlift-programme` and the `relais` CLI spent most of its 2.8 h budget queued for host slots (run-662f95bc99ec8-cd3e, budget_exhausted). Can the profile run only the crates a candidate touches, plus their dependants, and still catch what CI catches?

## Look at

`relais.toml` `[verification.profiles.default]`; run-662f95bc99ec8-cd3e journal

## Answer looks like

A profile that runs `cargo test -p <touched crates and dependants>`, measured on two past runs.
