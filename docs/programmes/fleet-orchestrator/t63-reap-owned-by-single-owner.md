+++
type = "task"
mode = "afk"
status = "open"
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
