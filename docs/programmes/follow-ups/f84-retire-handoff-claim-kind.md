+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Retire the `handoff` claim kind

## Question

Filed from the relais inbox (2026-12-04, session 28ab6c67) and from f43's
Resolution (#792). Nothing has written a `handoff` claim since drive-only t14
(2026-12-04): `relais programme adopt` and the shared-state `reserve_handoff`
are gone, and `launch` writes a `work` claim. `SlugLock::reserve_handoff` is
only a test-fixture writer. The readers and the takeover arm of
`claim::Kind::Handoff` can only meet an expired claim. Retire the kind, its
readers (`own_handoff`, `session --previous`, capacity, watch, the `release`
text), `SlugLock::reserve_handoff` and the hidden no-op `next --claim`
together. Retiring it removes the takeover arm, so f43's liveness check is
not needed.

## Look at

- `crates/relais/src/programme/claim/store.rs` and `cli/programme.rs`
  (`Kind::Handoff` matches), `cli/programme/launch.rs`.
- A `handoff` claim file already on disk must still read as expired, not
  as an error.

## Answer looks like

A merged change with no `Kind::Handoff` left, a test that an old `handoff`
file on disk is read as expired, and `cargo test` green. The decisions text
that still names handoff reservations (work.programme-map, ADR-0095) is a
separate inbox line, to be amended in the decisions corpus.

## Handoff

2026-12-13, held: relais run `run-6627bb0e49ced-5b4e` ended
`budget_exhausted`. No check failed. Its total time ran out in the host
admission queue (load 25–590, 9–15 jobs waiting), and verification never
got past `make toolchain`.

- Committed on `prog/follow-ups/f84-retire-handoff-claim-kind`: the
  reviewed plan, `docs/plans/2026-12-13-retire-handoff-claim-kind.md`
  (040c7155b; panel approve, codex approve), and this section.
- The candidate: 18 modified files and
  `changes/retire-handoff-claim-kind.md`, +293 −439. It is left
  uncommitted in the worktree `../relais-wt-f84` on the node that ran it,
  and also kept as
  `~/.local/state/relais/runs/run-6627bb0e49ced-5b4e/candidate-1.patch`.
  It is unverified.
- Next: run a relais `kind: "verify"` with `candidate: {run:
  "run-6627bb0e49ced-5b4e"}`, when the host is quieter, or run the
  default profile by hand on the worktree. Then commit the candidate,
  write the plan's Verification actuals, run F4b (implementation-review
  with backend, lang:rust and lang:typescript), `amont land` and
  merge-when-green.
- On another node: neither the candidate nor the patch is there. Run the
  plan again from its Approach.
