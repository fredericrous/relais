+++
type = "task"
mode = "afk"
status = "open"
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
