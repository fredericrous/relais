---
status: done
branch: prog/follow-ups/f73-goal-anchor-and-drift-line
repos: [relais]
adrs: [ADR-0098]
ticket: relais:follow-ups/f73-goal-anchor-and-drift-line
plan-id: p-01M9GGMQ60SSYFQ49941T6A2WP
---
# Goal anchor and serves check

## Review panel

👉 **Decide:** none — approve if an opt-in anchor (only maps that add one are checked) is the right first step.
📍 relais · 2 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-5), codex.
**Changed by review:** the anchor stays out of the required sections; messages name the anchor's real G ids; the ticket protocol carries `invariant` into plan and reviews.
**Verdicts:** round 1 4 approve-with-changes; round 2 and Codex delta 4 approve; 6 carried; words 898 → 1159 (×1.29); remove 1 rejected, merge 0.
📄 Full reviews: [2026-12-10-goal-anchor-serves-check.reviews.md](2026-12-10-goal-anchor-serves-check.reviews.md)

## Picture

```
 map.md                              t07-foo.md
 ## Destination                      +++
 ## Goal anchor   (optional)         serves = ["G1"]
 - G1: ephemeral agent pods  <-----  invariant = "no step needs the person"
 - N1: merge policy                  +++
 - S1: one real task in a pod
            |
            v
 relais programme check:  open ticket, anchor present, no serves  -> problem
                          serves names G9 (absent) or N1/S1       -> problem
                          serves but map has no anchor            -> problem
                          no anchor and no serves  -> unchanged
```

The map names its goals by id, each open ticket names the goal it serves,
and `check` refuses a ticket that serves none or a non-goal.

## Goal

Two programmes drifted from their Destination with no gate noticing
(homelab agents-many-nodes an-t51 to an-t76, blue-factory t14 to t38). The
ticket asks for a ruling on five points; this plan builds the first two in
relais (a map's `## Goal anchor`, a ticket's `serves` and `invariant`, and a
`relais programme check` that refuses a ticket serving no goal) and records
the rulings and the specs of points 3, 4 and 5 in the ticket's Resolution,
where the fold files them as tickets.

## Non-goals

- The drift line at each fold (point 3) and the tripwire (point 4): each is
  ruled and specified in the Resolution, built by its own ticket. Building
  them here would be the scope growth the ticket exists to stop.
- The backfill of the agents-many-nodes and blue-factory anchors (point 5):
  those maps live in homelab and blue-factory; the Resolution drafts the
  anchors for their follow-ups maps.
- The ADR text: `work.programme-map` heads at ADR-0098 in the vendored
  `decisions` pack (the ticket's ADR-0077 no longer resolves); the
  amendment is a decisions-repo ticket.
- No existing map changes: the anchor is opt-in, so every map without one
  checks as before.

## Code review

- relais: backend, lang:rust, unix (tui left out: check output keeps its existing file:line format)

## Behaviour

- **Map.** An optional `## Goal anchor` section may follow
  `## Destination` (before `## Notes`; out of order is a problem, as for
  the other sections; twice is a problem). `MAP_SECTIONS` stays the
  required list; the order check walks a separate list with `Goal anchor`
  second, so a map without it reports no missing section. Each item is one
  list line `- <id>: <text>` where the id is `G<n>` (a goal), `N<n>` (a
  non-goal) or `S<n>` (a stop condition), matching
  `^- ([GNS])([1-9][0-9]*): ` over `prose_lines` (fenced lines do not
  count); any other list item is an item without an id. Problems, each on its line in `map.md`: an item
  without an id, an id repeated, a section with no `G` id. Prose lines that
  are not list items are allowed (a lead sentence). `MapDoc.goal_anchor: Option<Vec<AnchorItem { id, line }>>` (`None` = no section) and `Ticket.serves_line` carry the lines; the no-`serves` problem sits on `status_line`.
- **Ticket.** Two new front-matter keys: `serves = ["G1", …]` (array of
  strings) and `invariant = "<text>"` (a string, for example "no step needs
  the person"). Wrong types are problems on their line, as for the other
  keys.
- **Check.** When the map has a Goal anchor:
  - an open ticket with no `serves`, or an empty one, is a problem:
    ``open ticket serves no goal: add serves = ["G1"] naming one of G1, G2 from `## Goal anchor` `` (the anchor's actual G ids), on the `status` line;
  - a `serves` entry the anchor does not hold:
    ``serves names `G9`, which is not in `## Goal anchor`: use one of G1, G2``;
  - a `serves` entry that is a non-goal or a stop condition:
    ``serves names `N1`, a non-goal: a ticket serves only G ids``.
  Closed and out-of-scope tickets are history: they need no `serves`, but
  an entry they carry is still checked. When the map has no Goal anchor, a
  ticket that carries `serves` is a problem (``serves needs a `## Goal anchor` in map.md: add the section or remove `serves` ``);
  nothing else changes.
- **Skill.** The map template in `claude-plugin/skills/programme/SKILL.md`
  shows the optional section and the ticket template shows `serves` and
  `invariant`, with one paragraph saying what `check` refuses. The
  code-change steps of `### The ticket protocol` add: the plan copies the
  ticket's `invariant` and the text of the goals it `serves`, and the plan
  and implementation reviews judge each step against them. The an-t51
  replay that proves a review rejects a violation is the homelab backfill's
  acceptance, not this branch's.

## Phases

- [x] Phase 1 — parse and check: `crates/relais/src/programme/model.rs`,
  `crates/relais/src/programme/parse.rs`,
  `crates/relais/src/programme/analysis.rs`, with unit tests in those files
  and the call sites of `Ticket`/`MapDoc` literals the compiler names
- [x] Phase 2 — skill and ticket: `claude-plugin/skills/programme/SKILL.md`,
  `crates/relais/tests/it/programme_skill.rs` (it pins the map template:
  the template's anchor uses literal ids `G1`/`N1`/`S1`, and the test
  asserts the parsed doc has a Goal anchor),
  `changes/goal-anchor-serves.md`,
  `docs/programmes/follow-ups/f73-goal-anchor-and-drift-line.md`
  (Resolution with the five rulings and the follow-up specs, closed; each backfill spec says it starts only once a relais release
  carrying this is installed where that programme is checked, since older
  binaries report `serves` as an unknown key; `blocked_by` names only
  tickets of its own map),
  `docs/SPEC.md` (the section and the two keys)

## Verification

| Check | Input | Expected |
|---|---|---|
| unit | map with `## Goal anchor` `- G1: x`, open ticket without `serves` | one problem on the ticket's file at its `status` line, the message above |
| unit | `serves = ["G9"]`, `serves = ["N1"]` | unknown-id and non-goal problems on the `serves` line |
| unit | map without anchor, ticket with `serves` | one problem; same map, no `serves`: none |
| unit | `serves = "G1"`, `serves = [1]`, `invariant = 1`; and `invariant = "x"` | a type problem on each key's line; the string invariant reads back as `Some("x")` |
| unit | anchor item without id, repeated id, no G, section out of order | each a problem on its line |
| pilot | `relais programme check --no-fetch` (built binary) on `<tmp git repo>/docs/programmes/scratch` with an anchor and a ticket missing `serves` | exit 2, stderr holds `t07-foo.md:<status line>: open ticket serves no goal: …`, stdout empty |
| pilot | old and new binary, `--no-fetch`, on every `docs/programmes/*` in relais and homelab | same exit code and problem count |
| suite | `cargo test -p relais programme` | 0 failed, the new unit tests listed |

## Decision log

- 2026-12-10 — `serves` is required only when the map has a Goal anchor,
  because requiring it everywhere fails every existing ticket in every map,
  the standing follow-ups map included; the backfill tickets opt the two
  drifted programmes in.
- 2026-12-10 — closed and out-of-scope tickets need no `serves`, because a
  backfilled anchor on a 76-ticket map would otherwise demand edits to
  history.
- 2026-12-10 — `serves` names only G ids, because serving a non-goal or a
  stop condition is the drift itself.
- 2026-12-10 — `invariant` is parsed and type-checked but `check` does not
  read it: its readers are the ticket's plan and implementation reviews and
  the an-t51 replay (carried from the panel, backend #7).
- 2026-12-10 — the anchor id is matched by hand like `id_prefix`, with no
  `regex` dependency, and the "naming one of" clause is dropped when the
  anchor has no G id (carried, lang:rust #6, #7). An item `- G1:` with no
  text fails the id grammar as an item without an id (carried, codex #3).

## Outcome

Observed before the push, on the rebuilt binary (tree 55e1ad70a9d8):

| Check | Actual |
|---|---|
| unit, no `serves` | `an_open_ticket_of_an_anchored_map_must_serve_a_goal`: one problem at the `status` line (4); `serves = []` on its own line |
| unit, unknown and non-goal ids | `serves_names_only_goals_the_anchor_holds`: G9, N1, S1 each on the `serves` line |
| unit, no anchor | `serves_without_an_anchor_is_a_problem_and_its_absence_changes_nothing`, `an_anchor_without_goals_drops_the_naming_clause` |
| unit, types | `serves_and_invariant_are_read_and_their_types_checked`: three type problems on line 5; `Some("no step needs the person")` |
| unit, anchor faults | `every_fault_of_a_goal_anchor_is_reported_on_its_line` (lines 6, 7, 8, 9, 4), `a_star_bullet_item_is_read_and_a_repeated_anchor_is_reported`, `a_goal_anchor_is_read_with_its_lines_and_is_optional`, `a_map_without_an_anchor_is_told_the_order_it_always_was` |
| skill | `the_map_template_opens_with_front_matter_that_parses` (G1, N1, S1), `the_ticket_protocol_carries_the_goals_and_the_invariant_into_the_reviews` |
| pilot, scratch | exit 2, stdout 0 bytes, stderr `docs/programmes/scratch/t07-foo.md:4: open ticket serves no goal: add serves = ["G1"] naming one of G1, G2 from `## Goal anchor``; `serves = ["N1"]` gives the non-goal line; `["G2"]` exits 0 |
| pilot, old vs new | installed 0.107.0 against the branch binary on 9 relais and 3 homelab maps: identical stdout+stderr and exit on all 12 (dispatch-and-ledger 2/2, the rest 0/0) |
| suite | `cargo test -p relais --lib programme::` 261 passed, 0 failed; `programme_skill` 4 passed; `make plugin` 623 pass, 0 fail; clippy `-D warnings` clean |

## Implementation review

- implementation-review (opus): approve-with-changes → Delta approve; fixed phases ticked, fragment renamed, tests named, old order message kept, feature Rules added; 74k+51k, 87+56 s.
- lang:rust (sonnet): approve-with-changes → approve; fixed `AnchorKind` enum, `* ` bullets, whole-list test assert; 50k+26k, 23+19 s.
- backend (sonnet): approve-with-changes → approve; fixed `* ` bullet, repeated-anchor test; 70k+25k, 56+13 s.
- unix (sonnet): approve, no findings; carried by the hook across the rebase; 44k, 21 s.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=46190d038a9c -->
