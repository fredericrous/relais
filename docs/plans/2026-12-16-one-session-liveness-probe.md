---
status: done
branch: prog/follow-ups/f65-one-session-liveness-probe
repos: [relais]
ticket: relais:follow-ups/f65-one-session-liveness-probe
---
# One session-liveness probe: `greenlift_core::procs` owns it

## Context

Three readings of "is this Claude session alive" exist: relais's registry
reader and `pgrep` probe in `programme/host.rs` (t20, for `programme watch`),
t11's private `pgrep` in `launch/record.rs::session_in_argv`, and greenbelay's
`host_session.rs`. The ticket asks where the one implementation lives.

## Decision

`greenlift_core::procs` (relais's own crates). Reasons: relais never requires
greenbelay (ADR-0013's adapter rule, ADR-0039); greenbelay's reader answers a
different question (which session owns a worktree, via a caller-process walk,
`harness.cross-tool-reads` / ADR-0088) and is a separate repository relais
cannot call when it is absent; `procs` already owns `alive(pid)` and the
process vocabulary both probes build on. greenbelay keeps its own reader for
its own question; the two share the registry's file format, not code.

## Change

- New `crates/greenlift-core/src/procs/session.rs`, re-exported from `procs`:
  `Registry`, `HostEntry` (now `pub`), `read_registry`, `registry_dir`, `RegistryAnswer`, `Argv`,
  `probe_argv` (uuid gate), `pgrep_argv` (the one budgeted `pgrep -f`),
  `is_uuid`, `PGREP_BUDGET`, and the registry's own unit tests.
- `programme/host.rs` re-exports them, so `watch`'s callers are unchanged.
- `record::session_in_argv` becomes `pgrep_argv(session)` read as
  "not `NoMatch`": a failure to ask still reads as running, and it now gets
  the 2 s kill budget it lacked. Its `is_session_id` gate is kept.

## Verification

`cargo test -p greenlift-core -p relais` (watch and host tests unchanged in
assertions); `cargo clippy`; the project's `amont` gates on push.

## Non-goals

No change to `watch` verdicts, no greenbelay change, no new ADR.

## Outcome

`cargo test -p greenlift-core --lib procs`: 28 passed. `cargo test -p relais
--lib programme` on the final tree: 422 passed, the added `session_in_argv`
test asserting (a `sh -c "sleep 30; :" <id>` child is found, then gone once
reaped); the diff changes no line of `watch.rs` or `crates/relais/tests`.
`cargo clippy --all-targets`: clean.
