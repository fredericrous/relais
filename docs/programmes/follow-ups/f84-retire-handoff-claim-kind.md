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
