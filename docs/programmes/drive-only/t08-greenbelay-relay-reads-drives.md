+++
type = "task"
mode = "afk"
status = "closed"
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

decided-by: agent (ADR-0092). Shipped in greenbelay 6.22.0 (PR #373, release PR #374, tag v6.22.0; release run success, crates.io greenbelay-process 6.22.0).

gist: the clear-relay logs a drive line (`resume <repo> <slug> drive: <ids>`) as `named: {repo, programme, tickets}`, and the clear-at-boundary nudge asks a driver for that line.

- The relay's DRIVE pattern reads one `resume <repo> <slug> drive: <id>,<id>` line; any token that is not a ticket stem makes `named` null, and a one-ticket line still logs `ticket`.
- The nudge (advise note and deny Continue) adds the drive line; the size-boundary line is unchanged (ADR-0092 keeps it).
- Tests: 49 plugin cases read `named` back from the jsonl log; `clear_boundary` tests assert the drive line on one line in both nudges.
- Open for the first week after release: `submit` lines with a drive prompt and `named` null should be 0. Nothing outside the plugin reads `named`.

reopen: set status = "open" in docs/programmes/drive-only/t08-greenbelay-relay-reads-drives.md
