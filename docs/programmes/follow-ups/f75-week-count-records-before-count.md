+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A dated count ticket records its before-count when it is charted

## Question

relais-modularise t07 was charted to compare a week of `waits.jsonl` rows
before and after a release. By its due date the before window was gone:
greenharness-slots 6.13.0 had moved the journal from `/tmp` to
`~/.local/state`, and a reboot on 2026-12-07 wiped the old `/tmp` copy. The
session recovered by recounting from relais's run events. Should the
programme skill (`claude-plugin/skills/programme/SKILL.md`, the dated `task`
ticket section) say that a measure comparing a before window with an after
window records the before-count in the ticket when it is charted, or names a
source that outlives a reboot? Should `relais programme check` warn when a
dated ticket's `## Look at` names a path under `/tmp`?

## Look at

- `docs/programmes/relais-modularise/t07-slot-wait-week-count.md`, its
  Resolution.
- `claude-plugin/skills/programme/SKILL.md`, the paragraph on a `task`
  ticket with a `due` date.
- Open dated tickets elsewhere that still read
  `/tmp/greenharness-slots-<uid>/waits.jsonl`: greengate
  `docs/programmes/host-slot-admission/` t08, t22 and t34.

## Answer looks like

- The skill text changed, or a recorded reason not to change it.
- A ruling on the `check` warning: built and tested, or ruled out with the
  reason.
