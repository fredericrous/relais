+++
type = "task"
mode = "afk"
status = "open"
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
