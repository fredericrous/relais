+++
type = "task"
mode = "afk"
status = "closed"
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

`claude-plugin/skills/programme/SKILL.md` describes only the driver (plan `docs/plans/2026-12-02-skill-describes-only-the-driver.md`).

gist: the one-ticket steps are gone, the driver launches each ticket with `relais programme launch` and starts every ready ticket within capacity; the subagent path is dropped, the wave boundary and 200k rule wait for t11.

- **Removed.** "Work a ticket, or resume a programme" (steps 0 to 6, the one-ticket `next:` prompt and the closing paragraph) is replaced by "Resume a programme": find the map, read it, run the driver loop. Every resume line names the programme: `resume <repo> <slug> drive: <ticket ids>`, also the stop line for work left to the person.
- **Driver loop.** Step 2 carries t15: start every ready ticket the capacity allows, never hold one for the next wave, a release-note conflict or a Handoff cap lower than the rule. Step 3 runs `relais programme launch <slug> <id> --dir <dir>` per claim as background Bash calls and reads the launcher's exits (0 report, 1 claim again and launch once more except after `lost sight of session`, 2 usage, 3 no retry, 4 check the branch and PR first); the driver never kills a launch call. Capacity counts ticket sessions. Resume relaunches only a ticket no live claim holds.
- **Subagent path dropped.** The launcher covers it, so ADR-0092's until-clause for t05 and t06 lapses and the skill no longer mentions `general-purpose` agents or forks. A session's report is one line, so research, grilling and prototype sessions land their own Resolution; the driver no longer closes them.
- **Kept, by design.** The wave boundary ("nothing in flight") and the 200k rule stay: adopting running sessions is t11, so a driver clearing with sessions running would orphan them. "Who writes the map" is t19's.
- **Pins.** `the_programme_skill_describes_only_the_driver` asserts the removed phrases absent and the driver phrases present; the drive pin names the launcher and drops `never a fork`.

Fog: nothing in the skill checks the launcher's exit list against the code; a drift is only caught by a reader. t19 ("Who writes the map") had not merged when this landed, so the rebase is still owed.
