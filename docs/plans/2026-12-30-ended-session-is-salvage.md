---
status: active
branch: prog/follow-ups/svelte-dingo-a-ticket-whose-session-ended-without-merging-is
repos: [relais]
adrs: [ADR-0026]
ticket: relais:follow-ups/svelte-dingo-a-ticket-whose-session-ended-without-merging-is
plan-id: p-01MB2ZNWQWWMHY569N0K5AWQ9S
---
# An ended session's ticket is salvage

## Review panel

👉 **Decide:** none; a ticket agent runs it (programme approval). Codex: 1 high, applied. 📄 Full reviews: [sidecar](2026-12-30-ended-session-is-salvage.reviews.md)
**Changed by review:** decided again each pass instead of a stored release; person needles read on their own; tests for every judged case.
📍 relais · 3 phases · 1 merge candidate · 1121 words · next: Phase 1. Panel: backend (sonnet-5-6).
**Verdicts:** 1 approve-with-changes; 2 carried; words 844 → 1121 (×1.33).

## Picture

```
newest launch over, ticket open, no DONE
   |
   +- no unmerged prog/ branch, or blocked/held ticket ---+
   +- HELD that names the person, a wait, rework, preview +--> judgement run
   +- size handoff, cluster actor, 2nd counted hold ------+    (as today)
   |
   +- anything else (HELD, crash, no report)
         |
         v
      ready again, tier `salvage` --> next free place
```

Only the bottom path is new: it skips the judgement run, not the hold count.
The resumed session's brief names the earlier answer, so its leftovers survive.

## Goal

A ticket whose session ended without merging, and left work on its `prog/`
branch, starts again at the next pass with a free place, ahead of the factory
lane, with no model run first. Today a judgement run comes first: wooden-sled
(HELD 03:56Z on 2026-12-27) was judged for 65 s, refused a place, and was
ready only at the 04:04Z pass.

## Non-goals

- The worktree budget. It is what kept wooden-sled out at 04:11Z (`relais
  allows 0 more`), while two tickets of other repositories started: a resumed
  ticket is charged a whole new footprint though its worktree is on disk. That
  is a separate follow-up, listed in the ticket's report.
- `HELD budget` (starts again on a later UTC day) and connection errors
  (loyal-gem): both keep their own path.
- A ticket with no branch, or with a merged one: a run judges it, as today.
- Typed `HELD` reasons.

## Code review

- relais: backend, lang:rust, unix (tui left out: one new report line, in the pass's existing style)

## Behaviour

A pass that reads the end of a ticket's newest launch makes the ticket ready
again on its branch, as a budget relaunch is, instead of making an event, when
all hold:

1. the launch is a Mac one, read as held or ended with no report, not cut off
   by the network and not held on the budget, and it has no event yet;
2. the ticket is open and has an unmerged `prog/<slug>/<id>` head, and the map
   does not keep it back (a blocker, a wait, a `held:` line, a `held_on`). The
   parked heads do not filter blockers, so this is checked here. A pass that
   cannot list the branches judges the ticket, as today;
3. its report does not need judgement. It does when it is `HELD wait…`, a bare
   `HELD`, contains `person`, `preview`, or has the reason class sudo, secret,
   physical or rework (each class's needles read on their own, since
   `ReasonClass::of` stops at the first: `budget_exhausted; needs sudo` is
   judged); or when the last answer is a size handoff;
4. this launch's hold counts and is the ticket's only counted one, read from
   the store. The second goes to a judgement run and the
   third bounces the ticket, as today; `rearm` restarts the count.

Each pass decides again from the launch, and nothing but the hold is stored. So
a full host or a full worktree budget only delays the ticket, and a branch that
merged meanwhile, a new blocker or a new `held:` line sends it to judgement.

The hold is still recorded and counted. The pass that records it says
`salvage <id>: starts from its branch when a place is free; held: <reason>`,
the reason being the recorded, scrubbed one, and appends one `ticket_salvaged`
line (programme, ticket, session, reason, class) to `events.jsonl`. No event, no
model run and no page. `drive --dry-run` says the same and writes nothing.

A judgement run also sorted the held report's leftovers. So a
launch's brief names the result file of the ticket's newest earlier launch that
holds a final answer: read it, and carry each leftover it lists that is still
open into the new report. The launch just recorded is left out, and with no such
file on this host the brief says nothing.

Answers to the ticket: a crash and a spent run budget are salvage like a HELD.
Out stay a HELD that names the person, a `held:` line, and the cases above
that a second session cannot settle. A session ended by a signal restarts too,
the person's included: a `held:` line keeps its ticket stopped.

The programme skill's sentence that a held ticket stays out until released is
rewritten to say which start again by themselves.

## Phases

- [ ] Phase 1 — the rule and the restart:
  `crates/greenlift-programme/src/programme/drive/holds.rs` (pure: does a
  report need judgement), `crates/greenlift/src/cli/programme/drive/holds.rs`,
  `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/tests/programme_drive.rs`
- [ ] Phase 2 — the brief names the previous session's answer:
  `crates/greenlift-programme/src/programme/launch.rs`,
  `crates/greenlift/src/cli/programme/launch.rs`
- [ ] Phase 3 — the record, the feature Rule, the skill and the note:
  `.adr/records/0026-an-ended-session-is-salvage.md`,
  `.adr/records/HEADS.md`, `features/work-programme-tickets.md`,
  `claude-plugin/skills/programme/SKILL.md`,
  `changes/ended-session-is-salvage.md`, the ticket file

## Decision log

- 2026-12-30 — once, then judged, because a ticket session costs far more than
  a judgement run: a hold no session can settle must not spend three. `decided-by:
  agent (ADR-0080)`.
- 2026-12-30 — decide again each pass through the pass's own relaunch list, not
  through a stored `released` entry, because a release would outlive a merge or a
  blocker that comes after it (Codex, high).
- 2026-12-30 — a size handoff and a `HELD wait` stay judged, because neither
  counts as a hold, so nothing would bound their restarts.
- 2026-12-30 — the hold record carries `salvaged`, because a pass that recorded
  the hold but could not salvage would leave a later restart unsaid (review).

## Verification

- Phase 1, `programme_drive.rs` with the real binary and fake sessions: t3
  ends `HELD run x budget_exhausted` with `prog/p/t3` pushed; a factory ticket
  is ready; one free place → the next pass launches t3 with tier `salvage`,
  the factory ticket waits, no model run for t3.
- Same world, `HELD person: a secret` → t3 not started, one `held` event run.
- t3 with one earlier counted hold → a `held` event run, no release.
- t3 with a `held:` Handoff on main, with an open blocker, with no branch, with
  a merged one → a `held` event run and no start.
- t2 crashes with no report, branch pushed → started, one
  `ticket_salvaged` line.
- A unit table for the pure rule: `HELD wait: x`, bare `HELD`, `person`,
  `preview`, sudo, secret, physical, rework, `budget_exhausted; needs sudo` →
  judged; `run x budget_exhausted`, `CI is red`, no report → not.
- A `--dry-run` pass prints the `salvage t3:` line and leaves `events.json`
  unchanged.
- A full host → nothing starts, a second full pass says no second `salvage t3`
  line, and a later pass starts t3; with the branch merged in between, a `held`
  event run instead.
- Phase 2: the restarted t3's brief names the first session's result file; a
  first launch's brief, and one after a crash with an empty file, name none.
- Before the change, the first test fails (a `held` event run, t3 not started).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=a9ccb1086314 -->
