+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greengate"]
+++
# `greengate land` publishes the cluster's `x86_64-linux` block for a gate the laptop skips

## Question

t34 held on PR #841. relais's `cargo-test-linux` gate (`platform=x86_64-linux`)
ran on the cluster lane and passed, and the in-cluster signer signed the final
tree as `cluster-signer@x86_64-linux`. That block lives only in the local
`refs/notes/greensummit-local/greensummit`. `greengate land` published only the
macOS block to `refs/notes/greensummit`, because the laptop skips a linux gate,
so CI's Linux leg found no signature and ran the suite. A hand push of the note
was refused by the push hook, and rightly so. Make `land` publish the collected
cluster block for the landed tree, or give it one sanctioned path to do so.

## Look at

- t34's session report and PR #841 (relais). The gate is `pre-push
  cargo-test-linux platform=x86_64-linux cpu=4 memory=8Gi tini -s -- cargo
  test`, with `set executor cluster`. ci.yaml skips the Linux leg on a
  signature for `pre-push-cargo-test` or `pre-push-cargo-test-linux`. The
  release guard accepts the `-linux` id on `x86_64-linux` only. #841 named
  the gate `cargo-test-linux` because the pre-commit declaration already
  holds `cargo-test`, which departs from t38's "one id, one declaration".
  Say whether accepting both ids stays.
- greengate `land` and its note publishing, `cluster collect`, and how a
  `platform=any` cluster token reaches `refs/notes/greensummit` today (t38's
  two predicates: `rides_cluster` and `is_platform_any`). A linux block must
  never satisfy the laptop's own gate (ADR-0015); it must be published for CI.
- ADR-0104 (the signer signs `x86_64-linux` gates; the block covers only CI's
  `x86_64-linux` leg) and the push hook that refused the hand push.
- The block must match the pushed tree. If the collect is still running at
  land, wait for it, or say what CI sees instead.

## Answer looks like

A merged and released greengate change, installed on this Mac. After a
`greengate land` of a tree whose cluster block was collected,
`git ls-remote`/`git notes` on origin shows the `cluster-signer@x86_64-linux`
block on `refs/notes/greensummit`. t34 then reruns PR #841 for the skip.

## Resolution

gist: greengate 6.15.1 publishes the filed cluster block on a push even when no gate passed on the laptop; t34 can rerun #841.

- **Cause.** `attest_push_per_tip` published a signer block a collect had filed only for a gate the cluster proved in the same process, and `pre_push` called it only when a gate had passed there. A `platform=x86_64-linux` gate the laptop skips left both empty, so the `cluster-signer@x86_64-linux` block stayed in `refs/notes/greensummit-local/greensummit`.
- **Change.** greengate#680 (merged), released as v6.15.1 (release PR #681; GitHub release with 14 assets, crates.io and the Homebrew tap published; installed on this Mac, `greengate --version` 6.15.1). With `greengate.cluster.signer in-cluster`, every pushed tip publishes each block filed on its tree that still verifies (principal bound to `x86_64-linux`, tree matching), under the tree and the commit, through the existing `publish` loop. A push that attests nothing returns before the key check. The block says `platform x86_64-linux`, so it never satisfies the laptop's gate (ADR-0015, ADR-0104). `land` does not wait for a collect still running: it publishes what `collect_if_declared` filed at the push, and CI runs the suite for a tree with no block yet.
- **Ids.** Accepting both `pre-push-cargo-test` and `pre-push-cargo-test-linux` stays: the `-linux` name keeps pre-commit's `cargo-test` declaration distinct, a departure from t38's "one id, one declaration" that costs nothing. Renaming is relais's call.
- **Verified.** Two unit tests (published byte for byte under tree and commit; not published without `in-cluster`), `attest` unit tests 37 passed, `detached_cluster` integration 49 passed. The `dispatch.rs` call site has no test of its own (no fixture makes a linux-bound gate pass nothing; a `holds-until` note says so). Not yet observed on origin: t34's tree `e14f6ebd` has its block filed locally (`gates pre-push-cargo-test-linux`, `platform x86_64-linux`), so t34's next `greengate land` is the live check: `git notes --ref greensummit show e14f6ebd...` on origin.
- **Gap.** The v6.15.1 npm publish failed (Sigstore already logs the tarballs after the first attempt hit a transparency-log 500; no re-run can publish them). The GitHub release, crates.io and Homebrew are out. The npm packages need the next patch version; follow-up filed in the follow-ups programme.
