+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-16"
+++
# One session-liveness probe for relais and greenbelay

## Question

drive-only t20 made relais read Claude Code's session registry (`~/.claude/sessions/<pid>.json`) and run `pgrep -f <uuid>` for `relais programme watch`, beside greenbelay's own registry reader and t11's private `pgrep` probe: three readings of one fact, a deliberate deviation from ADR-0039 and ADR-0093 (plan `docs/plans/2026-12-02-programme-watch-says-who-is-alive.md`). Where does the one implementation live: `greenlift_core::procs` (relais's own crates), or a greenbelay query relais calls?

## Look at

- `crates/relais/src/programme/watch.rs` (`read_registry`, `probe_argv`), t11's `programme/launch/record.rs` (`session_in_argv`).
- greenbelay `crates/greenbelay-guard/src/host_session.rs`.
- ADR-0039, ADR-0088, ADR-0093.

## Answer looks like

The owner named, the two relais probes moved into it, and `watch`'s verdicts unchanged on its tests.

## Resolution

gist: `greenlift_core::procs` owns the one session-liveness probe; the registry reader and the `pgrep` probe moved into it and `watch`'s verdicts are unchanged.

The owner is `greenlift_core::procs` (`procs/session.rs`), not a greenbelay
query: relais never requires greenbelay (ADR-0013, ADR-0039), and
greenbelay's `host_session.rs` answers a different question (which session
owns a worktree, via a caller-process walk; ADR-0088) in a separate
repository. It keeps its own reader and shares the file format, not code.

Moved into it: `Registry`, `read_registry`, `registry_dir`, `RegistryAnswer`,
`Argv`, `probe_argv`, `is_uuid`, `PGREP_BUDGET`, and a new `pgrep_argv`, the
one budgeted `pgrep -f`. t11's `record::session_in_argv` now calls
`pgrep_argv` (a failure to ask still reads as running, and it gains the 2 s
kill budget). `programme/host.rs` re-exports the names, so `watch` and its
421 programme tests pass unchanged. Plan:
`docs/plans/2026-12-16-one-session-liveness-probe.md`.
