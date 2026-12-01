+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t04-adr-drive-is-the-only-mode", "t05-launcher-in-relais"]
repos = ["relais"]
+++
# The programme skill describes only the driver

## Question

Remove the single-ticket path from `claude-plugin/skills/programme/SKILL.md`: "Work a ticket, or resume a programme" steps 3 to 6 and the `next:` prompt of one ticket. The driver section uses the launcher of t05 instead of background subagents, and names the programme to drive in every resume line.

## Look at

- `claude-plugin/skills/programme/SKILL.md`, and the pins in `crates/relais/src/install/mod.rs` that hold its phrases.
- t04 and t05's Resolution.

## Answer looks like

The skill has no single-ticket steps. The install pin test asserts the removed phrases are absent and the driver phrases present. `cargo test -p relais --lib install::` passes. A relais release carries it.

## Resolution
