+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Name an owner in the feature map for the conformance build files

## Question

The review of f78 noted that `crates/relais/Cargo.toml`, `Makefile` and `.github/workflows/ci.yaml` have no owner in the feature map. The `conformance` build check (`cargo check -p relais --no-default-features --features conformance`) lives in those files, so a change to one of them can break the external client's build with no owner to notice. Should they get an owner entry in the feature map?

## Look at

- The feature map in the repository (the ownership table `work.*` rules refer to).
- f78's Resolution and the `make lint` line and CI `lint` job step that run the check.

## Answer looks like

Either an owner entry covering those three files, or a Resolution that says why they stay unowned.
