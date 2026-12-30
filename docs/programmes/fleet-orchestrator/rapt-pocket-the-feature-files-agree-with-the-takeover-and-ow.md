+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the feature files agree with the takeover and own the lease-fence paths

## Question

From jade-grouse (greenlift PR #1634): `features/share-state-between-nodes.md` Rule 5 and `work-programme-tickets` disagree with the new takeover and no-rebase behaviour. Bring them in line, and give an owning feature file to the new paths (`lease_fence.rs`, `lease-fence.ts`, `fx.ts`, `native.rs`, the README).

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.

## Resolution

gist: `share-state-between-nodes` owns the lease-fence paths and states the takeover and the fence; `work-programme-tickets` says a `prog/` branch is not rebased under a shared primary.

- **Rule 5** now bars another node's ticket unless its hold is open to takeover,
  and a released hold never is. New Rules give the 30-minute and 8-hour limits, the
  four fences, and what exits 0, 26, 27 and 28 of `greenlift native lease-fence` do.
- **Owner**: `lease_fence.rs` and `lease-fence.ts` whole; `native.rs`, `fx.ts` and
  the README by symbol, since many features use those files.
- **Check**: `crates/greenlift/tests/it/feature_map.rs` fails, one line per path, when
  an entry, its file or its symbol is gone. On main's feature files it names all
  five. A pull request runs no `cargo test` here, so main's run is what catches it.
- Plan: `docs/plans/2026-12-30-feature-files-own-lease-fence.md`.
- decided-by: agent (ADR-0080): the fence joins the shared-state feature instead of
  having a file of its own.
