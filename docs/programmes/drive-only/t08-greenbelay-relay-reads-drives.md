+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t04-adr-drive-is-the-only-mode"]
repos = ["greenbelay"]
+++
# The clear-relay and the clear-boundary nudge speak drive

## Question

`plugin/clear-relay/hooks/register.ts` parses only `resume <repo> <programme> <ticket>:`, so a drive prompt is logged as unnamed, and `clear_boundary.rs` hardcodes the one-ticket resume prompt in its nudge text. Teach both the drive prompt shape, record the programme and the ticket ids in the relay log, and change the nudge text.

## Look at

- `plugin/clear-relay/hooks/register.ts` near the `NAMED` pattern and its tests.
- `crates/greenbelay-process/src/clear_boundary.rs` near the nudge text (about lines 2416 to 2530).
- `~/.local/state/greenbelay/clear-relay/*.jsonl` for the log shape.

## Answer looks like

A drive submit is logged with `programme` and `tickets`. The nudge asks for a drive resume line. Tests pin both. A greenbelay release carries it.

## Resolution
