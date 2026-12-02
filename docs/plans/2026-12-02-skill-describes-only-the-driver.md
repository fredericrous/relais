---
status: active
branch: prog/drive-only/t06-skill-drive-only
repos: [relais]
adrs: [ADR-0092]
ticket: relais:drive-only/t06-skill-drive-only
plan-id: p-01M8TJF9GDPDEX3J2PM2PN0J3J
---
# The programme skill describes only the driver

## Review panel

👉 **Decide:** none — approve if dropping the subagent path now, and leaving the wave boundary to t11, is right.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (all sonnet); codex: not run (ticket agent).
**Changed by review:** launcher exit list with `lost sight of session`; started and status lines; Resume leaves a running session alone.
**Verdicts:** round 2: 3 approve, 1 approve-with-changes; 6 carried; words 405 → 541 (x1.34); remove 0, merge 0.
📄 Full reviews: [2026-12-02-skill-describes-only-the-driver.reviews.md](2026-12-02-skill-describes-only-the-driver.reviews.md)

## Picture

```
 before                              after
 ------                              -----
 SKILL.md: single-ticket steps 0-6   SKILL.md: Resume -> driver loop
           + driver loop                        |
 driver --Agent--> subagent          `-- relais programme launch
                                              `--> claude -p
```

The skill drops its one-ticket path, and the driver launches sessions rather than subagents.

## Goal

`claude-plugin/skills/programme/SKILL.md` describes one way to run a
programme: a driver (ADR-0092). The single-ticket steps and the one-ticket
`next:` prompt go. The driver's loop launches each claimed ticket with
`relais programme launch` (t05) instead of a background subagent.

## Non-goals

- Hooks, `programme next`, the clear-relay and the worktree-task Handoff
  (t07, t08, t09), and the clear's bound and adoption of running sessions
  (t11): the wave boundary rule and the 200k rule stay as they are.
- t19's "Who writes the map" text: this plan leaves it for t19 and rebases
  onto it.

## Code review

- relais: backend, lang:rust (unix and tui left out: a skill text and a pin test, no command or screen change)

## Behaviour

- "Work a ticket, or resume a programme" (steps 0 to 6 and the closing
  paragraph) is replaced by "Resume a programme": find the map, read it,
  run the driver loop; every resume line is `resume <repo> <slug> drive:
  <ticket ids>`.
- Loop step 2 says to start every ready ticket the capacity allows, never
  held for the next wave, a release-note conflict or a lower cap in a
  Handoff (t15). Step 3 launches one session per claim with `relais
  programme launch <slug> <id> --dir <dir>` in background Bash calls and
  reads its exit as the launcher defines it (0 report; 1 claim again and
  launch once more, but not after `lost sight of session`; 2 usage; 3 do not
  retry; 4 check the branch and PR first). The driver prints a started line
  and one status line per ticket (the exit 4 line carries `claude --resume
  <id>`), and never kills a launch call. The subagent path is dropped: the
  launcher covers it, so ADR-0092's until-clause lapses. Resume relaunches
  only a ticket no live claim holds, and leaves a running session alone
  (adoption is t11's).
- The ticket protocol is written for a session. Research, grilling and
  prototype sessions land their own Resolution, because the launcher
  returns only the last line.
- The install pin test asserts the removed phrases absent and the driver
  phrases present.

## Phases

- [x] Phase 1 — skill and pins: `claude-plugin/skills/programme/SKILL.md`, `crates/relais/src/install/mod.rs`, `changes/skill-drive-only.md`, `docs/programmes/drive-only/t06-skill-drive-only.md`, `docs/programmes/drive-only/map.md`

## Decision log

- 2026-12-02 — The 200k rule and "nothing in flight" boundary stay: adoption of running sessions is t11, so a driver clearing with sessions running would orphan them.

## Verification

- Phase 1, the removed phrases and the `Agent` launch in SKILL.md → observed 0 hits for `general-purpose`, `Work a ticket`; `relais programme launch` 2 hits.
- Phase 1, the pin test on the pre-edit text (`git show HEAD:claude-plugin/skills/programme/SKILL.md`) → observed: `the_programme_skill_describes_only_the_driver` and `the_programme_skill_drives_an_approved_map_to_its_end` fail on the old text.
- Phase 1, `cargo fmt --check -p relais` → observed exit 0; `cargo test -p relais --lib install::` → observed pass (the install suite, 2475 filtered out of the full lib run; both pins green).
- Phase 1, `relais programme check docs/programmes/drive-only` → observed exit 0.
- Phase 1, after the t19 rebase (t19 merged as #694 before this landed) → observed: `git diff origin/main` on SKILL.md keeps t19's `gist:` protocol and "Who writes the map" text untouched; the research bullet gained `gist:` wording; `cargo test -p relais --lib install::` passes on the rebased tree; `relais programme check` exits 0 with the repo's own build.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=316c45aedcfa -->
