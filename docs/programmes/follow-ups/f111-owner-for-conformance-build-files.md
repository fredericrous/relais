+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the conformance build files stay unowned in the feature map; CI and `make lint` own the check.

No owner entry. A feature is an ability (one actor, one moment, one verb), and
`crates/relais/Cargo.toml`, `Makefile` and `.github/workflows/ci.yaml` are not
one: they are build files every change passes through. Listing them under a
feature's `code:` would make that feature match nearly every pull request, which
fills the 8-feature cap of the `# Features for the changed paths` block and
trips `code-overlap` against the features that own the sources. A feature for
"build the conformance kit" would have only a Cargo feature line and two
commands as its Rules, which are design choices, not caller-visible outcomes
(`harness.feature-map`, ADR-0099).

The break the review feared is caught already. The `conformance` check runs in
`make lint` and in CI's `lint` job, so a change to any of the three files that
breaks the external client's build fails there before merge. The `[features]`
comment in `crates/relais/Cargo.toml` and the step name in `ci.yaml` and
`Makefile` each point at the other two. f78 added them for this.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f111-owner-for-conformance-build-files.md
