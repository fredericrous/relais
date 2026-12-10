+++
type = "task"
mode = "hitl"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The attested CI skip never covers `cargo test` from this Mac

## Question

Every CI workflow of relais, greenbelay, greengate and greenrack carries the
greensummit step that skips a test job on a verified attestation
(decisions ADR-0041, ADR-0087, `docs/principles/ci-attested.md`). For
`pre-push-cargo-test` it has never fired. Relais CI since 2026-11-10: 0 of
about 140 test legs skipped (macOS 56, Linux 41, Windows 41 ran `cargo
test`; the "skipped, a signature covers this tree" step was skipped on
every one, pull requests and pushes alike). greenbelay since 11-24: 8 of 8
on every leg.

Two causes, both structural:

1. **Platform.** The Mac is x86_64 (greengate 6.2.0 is an x86_64 Mach-O);
   CI's macOS leg asks greensummit for `aarch64-macos`. The note on main's
   tree says `platform x86_64-macos`. Under `ci.platform-bound-checks-stay-strict`
   that is right: an Intel run does not prove arm64. So this laptop can cover
   no test leg at all — not macOS, and never Linux or Windows.
2. **Gates in the note.** The published note on main's tree
   (`3b2d8cb0…`, PR #689) lists only `pre-push-branch-protect
   pre-push-branch-pattern pre-push-secrets pre-push-pull-rebase`; `greengate
   stamps` on the same tree says `pre-push-cargo-test: absent`. The push
   gate's test verdict is not reaching the note. The local
   `refs/notes/greengate-gate` records hold 277 `deferred cargo-test` lines:
   on the loaded host the gate is deferred, and a deferred gate leaves no
   verdict to publish (relais.toml sets `GREENGATE_ON_BUSY=wait` for its own
   runs; the push hook evidently does not).

CI's own `sign attestations` job does publish per-platform notes on main, so
a later run of an identical tree (a docs-only change under ADR-0087) does
skip; that is the only skip that fires today.

## Look at

- `.github/workflows/ci.yaml` `test` and `sign` jobs; `scripts/ci-platform-plan.sh`.
- `git notes --ref=greensummit show <tree>` for recent main trees; `greengate
  stamps --json`; the `refs/notes/greengate-gate` records for
  `pre-push-cargo-test`.
- decisions `ci.cluster-attestation-signer` (ADR-0073): the in-cluster signer
  signs `x86_64-linux` blocks for `platform=any` gates only; `ci.platform-schedule`
  (ADR-0053) keeps `cargo test` per platform.
- homelab-offload t31 (the Rust build cache for the gate-runner image), the
  prerequisite for running `cargo test` on the cluster at all.

## Answer looks like

First, why `pre-push-cargo-test` is missing from the published note on a
tree whose push gate ran, with one fixed cause or a greengate ticket.
Then a decision for the person, with the measured cost of each: (a) accept
that the laptop covers no CI test leg and stop expecting the skip; (b) run
`cargo test` on the cluster (x86_64-linux) and let the signer sign it as a
platform-bound gate, which amends ADR-0073's `platform=any` rule and needs
t31; (c) move the primary platform declaration or the Mac. The CI minutes
saved per option, against the laptop minutes, which CI never costs.

## Resolution

gist: the person chose (b): `cargo test` runs on the cluster as an
`x86_64-linux` gate, signed by the in-cluster signer, so CI's Linux leg
skips; filed as homelab-offload t32 to t34.

decided-by: person, 2026-12-10.

- Why the push gate's verdict never reached the note: until #807 the gate
  was deferred on the loaded host (277 `deferred cargo-test` records), and
  a deferred gate leaves no verdict. Since #807 (ADR-0100,
  `ci.test-gate-stage`) relais's `greengate.conf` has `skip cargo-test`, so
  the laptop runs no `cargo test` at all. No fix is owed here: the cluster
  run of (b) becomes the only local-side source of a signature.
- (b) covers CI's `x86_64-linux` leg only (about 41 of ~140 test legs
  since 2026-11-10). macOS and Windows keep running `cargo test` under
  `ci.platform-bound-checks-stay-strict`.
- Filed in `docs/programmes/homelab-offload/`:
  [t32](../homelab-offload/t32-cluster-signer-platform-bound-gates.md)
  amends ADR-0073's `ci.cluster-attestation-signer`;
  [t33](../homelab-offload/t33-rust-cache-measured-build.md) measures the
  cache t31 picks; [t34](../homelab-offload/t34-cargo-test-cluster-gate.md)
  runs the gate and checks the skip. The chain: t23, t31, t33, with t32 in
  parallel, then t34.
