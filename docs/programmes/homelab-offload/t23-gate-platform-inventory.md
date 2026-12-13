+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greengate", "relais", "homelab"]
+++
# Which gates in the fleet are platform-independent, and which repos are Linux-primary

## Question

For each repository that declares amont gates:

- Which gates are platform-independent? For relais: fmt, clippy and the cycle
  checks are candidates; `cargo-test` is likely macOS-sensitive under
  ADR-0041.
- Which repositories are Linux-primary? Candidates: homelab, services,
  trade-agents.
- What share of laptop check-seconds do the platform-independent gates
  account for, from the relais#367 per-check timings?

## Resolution

Explore research, 2026-11-01. The inventory and classification are below.
The share of laptop time is not known yet, and is left to t13.

- **Platform-independent by nature:** trade-agents `ruff-check`,
  `ruff-format` and `pyright`; duro `typecheck`, `lint`, `eslint` and
  `registry --check`; relais `module-cycles` and `child-cycles-*`; the fleet
  boilerplate `adr`, `traits` and `adr-lint-*`; the homelab `amont-homelab`
  yaml checks.
- **Platform-sensitive, stays on macOS:** *(withdrawn 2026-11-11, see the
  Correction below)* relais `cargo-test` (183 `cfg` target hits; clonefile
  in `fsclone.rs`, `procs.rs`, the coordinator) and amont `cargo-test` (269
  hits; `amont-slots`, `proctree`, `load`).
- **Unknown, to classify before declaring:** relais `plugin-test`, homelab
  `pytest-services` and `litellm-bootstrap`, stealth-fetch `pytest`,
  `run-tests-js` (application-landscape, kb-vision), `duro-doctor`, and the
  happier `yarn` gate.
- **Primary platform:** relais is macOS (AGENTS.md, ADR-0041). homelab,
  trade-agents and sre-agent run their CI on Linux, but none states a
  primary platform. No gate declares platform independence yet.
- **Share of load:** the relais#367 `check_timings` table holds one day (27
  rows on 2026-11-01). Of 3,100 gate-seconds that day, an unconfirmed happier
  `yarn` gate took about 65% and relais `cargo-test` (through amont) about
  27%. The labels are `<tool>@<hash>`, not gate names. Slot waits dominate
  (3,225 s for one yarn setup).
- **Candidate first slice:** the high-volume platform-independent gates,
  that is the JS/TS gates (happier and duro) if happier's gate is confirmed
  platform-independent, the trade-agents Python lint and types, and the
  relais cycle scripts. ~~Rust `cargo-test` stays local.~~ (withdrawn, see
  the Correction below)
- **Follow-ups, feeding t13 and t15:** add a gate name to `check_timings`;
  collect at least 7 days of it; confirm what happier's `yarn` gate runs.

## Correction 2026-11-11: the Rust rows were wrong

The "stays on macOS" rows counted `cfg` hits and read them as macOS-only.
Most of those hits are `cfg(unix)`, which Linux satisfies. What the code and
CI show:

- **CI proves Linux, macOS and Windows for both repos.**
  - relais `ci.yaml` runs `cargo test` on `ubuntu-latest`, `macos-latest`
    and `windows-latest`. All three legs passed on main at 9fc94a0f
    (2026-11-11), the Linux leg in 5 min against about 14.5 min on the
    other two.
  - amont `ci.yaml` signs an attestation per platform (`x86_64-linux`,
    `aarch64-macos`, `x86_64-windows`) and runs its hooks suite on
    ubuntu and macOS. On a pull request run (release 3.1.0, 2026-11-11)
    `hooks (ubuntu-latest)` and `hooks (macos-latest)` both passed. Its
    main runs skip those legs when a signature already covers the tree.
- **The platform-specific code is thin.** `target_os` appears in three
  relais files (`procs.rs`, `coordinator/mod.rs`, one test) and in five amont
  files (`proctree.rs`, `load.rs`, `snapshot_prep.rs`, `greenharness-slots`,
  one test). relais already clones files copy-on-write on both platforms
  (`clonefile` on macOS, `FICLONE` on Linux) and reads process start times
  from `/proc` or `sysctl`.
- **What Linux cannot prove** is the macOS branches themselves, and
  relais's Unix-only parts mean Windows is not a relais target.

So `cargo-test` and clippy are candidates for `platform=any` on the Linux
verdict, with a macOS attestation as an extra verdict owed before a release
(CI already signs one), not a reason to keep the gate local. Whether each
Rust gate qualifies, and which verdicts a commit, a push and a release owe,
is open again below.

**Findings from the 2026-11-11 code review of greengate, for the answer:**

- **The built-in Rust hooks cannot be `platform=any`.** `cargo-fmt`, `clippy`
  and `pre-push-cargo-test` are code in `hooks/rust_tools.rs`, with no marker.
  Only a declared `amont.conf` line can carry `platform=any`
  (`manifest.rs:1817-1825`), and it is refused beside `fix`, `files` or `index`.
  A repository would re-declare the gate as a line. Whether a declared
  `cargo-test` also double-runs beside the built-in is unverified.
- **fmt and clippy are the best candidates.** They are Linux-clean in CI
  (the `rust` job: fmt and clippy on ubuntu, about 1 minute) and need no
  `fix` or `files`.
- **`cargo-test` meets a policy conflict.** greengate's own rule limits the
  marker to lint, type and cycle checks, "never a test suite that executes
  the product" (`docs/custom-checks.md:201-203`). CI proof does not override
  it, so marking `cargo-test` `platform=any` needs a documented policy change,
  which is the person's decision.
- **CI's Linux leg is not the pod's verdict.** CI runs `make test` with ruff,
  uv, yamllint, hadolint, yq and the k8s tools installed, and fails if a
  tool-gated case was skipped. The declared gate is `cargo test --locked`
  (`amont.conf:42`) in a pod limited to 4Gi and 2 CPU.
- **The gate-runner image has no Rust toolchain** (debian, node 22, pnpm, uv,
  python3, git; no cargo, rustup or C compiler, which relais's bundled SQLite
  needs). A Rust gate needs a `clusterPrepare` toolchain step or a new image,
  and t31's cache.
- **The marker is a separate switch from CI's `platform: any`.** They are two
  declarations, not one.

## Answer, 2026-12-10

gist: no built-in Rust gate may declare `platform=any` today; fmt and clippy qualify once a repository re-declares them as a line, `cargo-test` does not (the marker is for lint, type and cycle checks) and goes to the cluster as an `x86_64-linux` gate through t32 to t34, with t31's cache needed first. (t32 to t34 are filed by f63's decision, which is not on main yet.)

decided-by: agent (research, 2026-12-10); the `cargo-test` row follows the person's choice (b) in f63, 2026-12-10, recorded in f63's Resolution on branch `docs/f63-decided-cluster-cargo-test` (commit 9740df030, no PR yet).

Sources: relais run 48636752199 (main, 2026-12-10), amont run 48550959007 (pull request) and 48567499120 (main); both repositories' `greengate.conf`; greengate `docs/custom-checks.md:201-215`; decisions `ci.test-gate-stage` (ADR-0100), `ci.platform-schedule` (ADR-0094), `ci.cluster-attestation-signer` (ADR-0073).

| Repository / gate | May declare `platform=any` | Owes: commit | Owes: push | Owes: release | Linux leg in CI |
|---|---|---|---|---|---|
| relais `cargo-fmt` | Yes, after a re-declared line (the built-in cannot carry the marker) | `x86_64-linux` suffices; the laptop's own pass otherwise | same | none beyond CI's `lint` | `lint` job (fmt and clippy together) 87 s |
| relais `clippy` | Yes, same condition | same | same | same | in the 87 s above |
| relais `cargo-test` | No: greengate limits the marker to lint, type and cycle checks, "never a test suite that executes the product". Platform-bound, so it needs t32's amendment | nothing: `skip cargo-test` (ADR-0100) runs no suite at commit; the declared `pre-commit cargo-test` line runs only for `run --stamp pre-commit-cargo-test` | nothing (same skip) | `ci-release-platforms.sh` requires every `test` leg on the exact sha, plus the signed `pre-push-cargo-test` when `ATTEST_CHECK=1`: `x86_64-linux`, `aarch64-macos`, `x86_64-windows` | `test (ubuntu-latest)` 6 m 45 s; macOS 15 m 45 s, Windows 16 m 22 s |
| amont `cargo-fmt`, `clippy` | Yes, same condition | same as relais | same | `ci-release-gates.sh` requires signed `ci-rust`, `ci-msrv` and `ci-deps` on `x86_64-linux` | `rust` job 90 s |
| amont `cargo-test` | No, same rule | nothing (`skip cargo-test`, `set mode maintenance`) | nothing | `ci-release-gates.sh` requires `ci-hooks-ubuntu` and `ci-load-ubuntu` (`x86_64-linux`), `ci-hooks-macos` and `ci-load-macos` (`aarch64-macos`), and `ci-windows-test` or `pre-push-cargo-test` (`x86_64-windows`) | `hooks (ubuntu-latest)` (`make test`, not `cargo test --locked`) 4 m 15 s; macOS 13 m 27 s; `windows` job 1 m 30 s |

Notes behind the rows:

- **The marker is a line, not a built-in.** Only a declared `greengate.conf`
  line carries `platform=any`, and it is refused beside `fix`, `files` or
  `index`. Neither repository declares fmt or clippy as a line, so each would
  add one. In relais both live in one CI job, so a split costs a second
  checkout and toolchain setup in the pod. Both repositories declare a
  `pre-commit cargo-test` line beside the built-in `pre-push-cargo-test`; the
  short name reaches both and `skip cargo-test` stands both down, while the
  full id `pre-commit-cargo-test` reaches the declaration alone. So the
  double-run worry of 2026-11-11 does not arise while the skip stands.
- **Neither repository sets `executor cluster`**, so no gate runs on the
  cluster today, and the detached lane takes only pre-push gates while
  relais's cycle and fmt-class gates are pre-commit. A first Rust slice would
  need the repository to opt in and the gate's stage to be a pre-push one.
- **A Linux pass does not cover the other two platforms.** It covers CI's
  `x86_64-linux` leg only (f63); macOS and Windows keep running `cargo
  test`. The laptop is x86_64 Mach-O, so it covers no test leg either.
- **`cargo-test` route:** the person chose to run it on the cluster as a
  platform-bound `x86_64-linux` gate signed by the in-cluster signer (f63;
  t32 amends ADR-0073, t34 runs it; those tickets are filed on the f63 branch). That is not `platform=any`, so it
  leaves this ticket's marker rule alone.
- **Unclassified gates stay unclassified:** relais `plugin-test`, homelab
  `pytest-services` and `litellm-bootstrap`, stealth-fetch `pytest`,
  `run-tests-js`, `duro-doctor` and happier `yarn` were not inspected this
  pass; the 2026-11-01 first-slice list (trade-agents ruff and pyright, duro
  JS checks, relais cycle scripts) stands, and no gate declares the marker
  yet.
- **Share of laptop time** stays with t13; its `check_timings` table still
  has no gate names.

**Does the first Rust slice need t31's cache?** Yes for `cargo-test`: the
gate-runner image has no Rust toolchain or C compiler and the Linux leg takes
6 m 45 s cold in CI; for fmt and clippy a toolchain `clusterPrepare` step is
enough, since they run in about 90 s.

## Look at

- `.github/workflows/ci.yaml` in relais and amont: the platform matrix and
  the attest steps.
- `crates/greengate-runtime/src/hooks/rust_tools.rs` in amont: the built-in
  `cargo-fmt`, `clippy` and `pre-push-cargo-test` argv.
- Each repository's `amont.conf`: the `cargo-test` gate and its scope.

## Answer looks like

One row per Rust gate (`cargo-fmt`, `clippy`, `cargo-test`, per repository):
may it declare `platform=any`; which attestation platforms a commit, a push
and a release each owe; and the wall time of its Linux leg in CI. Then one
line on whether t31's cache is needed for the first Rust slice.
