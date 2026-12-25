+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The reap owned_by selection has one owner

## Question

Filed from [t50](t50-reap-reports-skipped-launches-timeout.md)'s Resolution.
The `prog/<slug>/` selection (`owned_by`) lives in the library `reap.rs`, but
`give_back.rs` and `lossless.rs` copy it. Make `owned_by` in `reap.rs` the
single owner of that selection, and have the other two call it. Behaviour
does not change.

## Look at

- `crates/relais/src/programme/reap.rs`: `owned_by`, the one to keep.
- `crates/relais/src/programme/give_back.rs` and `lossless.rs`: the copies to
  replace with calls.
- Use LSP `findReferences` on `owned_by` before editing, then Grep for the
  copied literal `prog/` in those two files.

## Answer looks like

One definition of the `prog/<slug>/` selection, used by all three call sites.
`cargo test` for the three modules passes unchanged, and a Resolution names
the call sites that now share it.

## Resolution

Done, plan `docs/plans/2026-12-24-reap-owned-by-single-owner.md`.

- `owned_by(listed, slug)` in `crates/greenlift-programme/src/programme/reap.rs`
  is the one definition of the `prog/<slug>/` selection. It yields the ticket
  id, the branch name and the worktree, in listing order, without the primary
  checkout; each caller filters on the id.
- The call sites that share it: `reap` and `kept_unprobed` (`reap.rs`),
  `give_back`, `measure` and `worktree_of` (`reap/give_back.rs`), `select`
  (`reap/lossless.rs`).
- `give_back.rs` held three copies, not one; all are replaced
  (decided-by: agent, ADR-0080). `lossless.rs`'s `branch_of` lost its only
  caller and is deleted.
- Behaviour is unchanged: the existing reap tests pass unedited, and two tests
  are added (the selection itself; a listed worktree whose directory is gone).

gist: `owned_by` in `reap.rs` is the one `prog/<slug>/` worktree selection, shared by six call sites.
