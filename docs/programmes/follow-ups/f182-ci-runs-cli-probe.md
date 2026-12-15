+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Run the `greenspotter cli-probe` check in CI

## Question

f157 found that `.github/workflows/ci.yaml` runs `greenspotter sync --check`
and `greenspotter check .` but never `greenspotter cli-probe`. So when the
local `pre-push greenspotter-cli-probe` gate times out (it is `warn` and
`heavy` in `greengate.conf`), nothing runs the probe anywhere else. Should CI
run `greenspotter cli-probe`, and if so, as a step placed after one that has
already built `target/debug/relais`, so that the probe does not start a second
cold build?

## Look at

- `.github/workflows/ci.yaml`: the existing greenspotter steps, and the steps
  that build the debug binary. greenspotter is installed only in the `lint`
  job, while the debug build comes from `cargo test` in the separate `test`
  job, which skips `cargo test` when the commit carries a valid signature; on
  such a run no `target/debug/relais` is built at all.
- The probe's own build is `cargo build -q --bin relais` (`build` in
  `greenspotter.toml`), with a 600 s `BUILD_DEADLINE` in `src/cli_probe.rs` of
  `~/Developer/Perso/greenspotter`.
- f157's Resolution in `f157-greenspotter-cli-probe-gate-times-out.md`: the
  five checks, and the 4 min 14 s measurement on a warm-ish checkout.
- f160's Resolution: the pack pattern that makes the gate run on docs-only
  pushes, filed in greenspotter as f09 (greenharness/greenspotter#98). A CI
  step must not reintroduce that cost on docs-only changes.

## Answer looks like

Either a `ci.yaml` step that runs `greenspotter cli-probe` after the debug
build, on a run where the step is green, with the job's step list read back;
or a written reason to keep the probe local-only, citing the cost of a
docs-only run.
