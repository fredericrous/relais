+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a before/after measure records `Before-count: <n> (<date>)` under `## Look at` when charted; `check` warns on a dated ticket reading `/tmp` without one

- **Skill text changed.** The dated-`task` paragraph of
  `claude-plugin/skills/programme/SKILL.md` now says a measure comparing a
  before window with an after window records the before-count in the ticket
  when it is charted, as a `Before-count: <n> (<date>)` line under
  `## Look at`, or names a source that outlives a reboot (a ledger, run
  events, `~/.local/state`); a path under `/tmp` alone is not enough.
- **The `check` warning is built and tested.** `relais programme check`
  warns, on the path's line, about an open dated ticket (afk or hitl) whose
  `## Look at` names `/tmp`, `/private/tmp`, a path under either, or
  `$TMPDIR` (fenced lines included), unless a prose line of the section
  holds a `Before-count:` whose value begins with a digit. The message names
  the due date without a tense, so it reads true on an overdue ticket. It
  never changes the exit code or the problem count. `docs/SPEC.md` and
  `features/work-programme-tickets.md` say the same.
- **Live check.** On greengate `docs/programmes/host-slot-admission`, the
  released relais and this build both exit 0. The build adds exactly one
  line: `t22-count-after-5-2-0-install.md:25: (origin/main) warning: dated ticket (due 2026-12-03) reads ...`.
  t08 and t34 also name the `/tmp` journal but have no `due`, so they get
  no warning. This repository's follow-ups map gets no warning.
- **Follow-up (greengate, for the driver).** host-slot-admission t08, t22
  and t34 still read `/tmp/greenharness-slots-<uid>/waits.jsonl`.
  greenharness-slots 6.13.0 moved the journal to
  `~/.local/state/greenharness-slots/waits.jsonl`. Their Look at needs the
  new path, and t22 (overdue) needs a before-count or another source.
