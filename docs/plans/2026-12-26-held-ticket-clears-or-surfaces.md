---
status: done
branch: prog/follow-ups/hollow-pillow-a-held-ticket-clears-or-surfaces-when-its-cause
repos: [relais]
adrs: []
ticket: relais:follow-ups/hollow-pillow-a-held-ticket-clears-or-surfaces-when-its-cause
plan-id: p-01MARBY3Z3E8ZGZJ4VBK2MKHE3
---
# A held ticket clears or surfaces when its cause goes

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** an expired hold beats a branch; the hold date reads hold lines only; pages carry the repository.
**Verdicts:** 4 approve-with-changes round 1; delta: 2 approve, 2 approve-with-changes; codex approve-with-changes; 9 carried; words 1137 → 1690 (×1.49, mostly blocking and high fixes).
📄 Full reviews: [reviews](2026-12-26-held-ticket-clears-or-surfaces.reviews.md)

## Picture

```
front matter                  each pass reads (ticket unedited)

held_on = ["gg:p/t1"]         t1 open on origin ..... Held
                              t1 closed ............. Frontier
                              t1 unreadable ......... Held

held: <text> or held_on       today <= review-by .... Held
held_until = "YYYY-MM-DD"     today >  review-by .... Review, 1 page
(default: hold date + 7d)     held: person: ... ..... Review at once
```

How each hold resolves to a standing on a pass, and when it pages.

## Goal

A hold under a ticket's `## Handoff` never rots in silence again. A hold
that names its cause (a ticket in any repository under the root) clears
itself on the drive pass after that ticket closes. Every hold, named or free
text, carries a review-by date; past it the ticket stands as needing a
decision, not ready and not silently released, and is paged once with its
reason and its branch's unmerged work.

## Non-goals

- docile-stork's `waits_on` (a GitHub release read from a cached forge
  answer). `held_on` reads git only, as a map's `pause.until` does.
- Making the frontier see a `prog/<slug>/<id>` branch in a repository other
  than the map's (see Stranded-work answer).
- Changing what the stranded pass does with a held branch, beyond reading a
  `held_on` entry as a hold (Behaviour 8).

## Code review

- relais: backend, lang:rust, tui, unix

## Decisions (decided-by: agent (ADR-0080))

1. `held_on` is a field of its own, not a `waits_on` condition kind:
   docile-stork's `waits_on` needs a forge read through a cache, and
   `held_on` needs only the git read `pause.until` already does. A later
   `waits_on` may accept `ticket:<repo>:<slug>/<id>` as the same check.
2. `held_on = ["<repo>:<slug>/<id>", ...]` in the ticket's front matter, each
   entry in the `pause.until` ticket syntax (the file stem). It holds while
   any named ticket does not read `status = "closed"` on its repository's
   origin; an unreadable one keeps the hold and says why.
3. The review-by date is `held_until = "YYYY-MM-DD"` in the front matter. Its
   default is 7 days after the hold's date, the committer date of the newest
   commit that added or changed a hold line (`held:`, `held_on`,
   `held_until`; `git log -1 -G`) at the rev the programme was read from (no
   commit yet: today). Other edits, a `repos` sweep among them, do not renew it.
4. The hold covers its review-by day; from the next day it stands
   `Review`. A free-text reason starting `person:` waits on the person and
   stands `Review` at once.
5. `check` refuses a malformed `held_on` entry (a day included), a malformed
   `held_until`, and `held_until` on a ticket with no hold. It does not
   refuse a past date: `check` is pure and cannot tell a new hold, and a past
   date pages at once, which is the safe side.

## Behaviour

1. `parse.rs` reads `held_on` (array of strings) and `held_until`; the
   problems above carry their lines. `model.rs` `Ticket` gains `held_on`
   (`Vec<TicketRef>`, a `{repo, slug, id}` struct that `Until::Ticket` now
   wraps, so a day cannot be represented) and `held_until`.
2. `pause.rs` splits its ticket read into `ticket_closed(gate, root, repo,
   slug, id) -> Result<bool, String>`; `held` uses it unchanged.
3. `analysis::standings` takes one more value, `holds: &HoldFacts` (per
   ticket: the `held_on` labels still open, each with its unreadable note,
   and the hold's date; plus `today`). It stays pure. An open, unblocked,
   unworked ticket with a free-text hold or an open `held_on` entry stands
   `Held(reason)` (the free text, else `on <label>, ...`, with each unreadable
   note), or
   `Review(HoldReview { reason, review_by, person })` per decision 4. A ticket
   whose `held_on` all closed and with no free text stands `Frontier`. An
   expired or `person:` hold with no live claim stands `Review` even when a
   branch works the ticket.
   A `held_on` hold does not go through `handoff_held_line` (it cuts at 50
   characters and says `(handoff)`): it prints `<id> held on:` and then one
   line per open label, never cut, each with its unreadable note.
4. `Programme::standings` resolves the facts: `ticket_closed` for each
   `held_on` entry of an open ticket (each named repository joins `awaited` in
   `eligible.rs` and the holds in `reclaim/repository/shared.rs`, as a pause
   ticket's does, so a drive fetches and clones it back), and one `git log -1 --format=%ct -i -G'^[[:space:]]*["]?(held:|held_on|held_until)' <rev> -- <ticket file>` (as loose as `parse.rs`: any case, indented, a quoted key; no match on a committed file falls back to the newest commit touching it, never to today) per
   held ticket for its date (the rev recorded by `load_at`, else `HEAD`).
   A failed date read is said on stderr and, with no `held_until`, stands
   `Review` with the date unreadable in its reason.
5. Every match on `Standing` takes `Review`: it is not ready, counts as held,
   is never claimed or bumped, and `frontier` prints on stderr (stdout rows
   are unchanged), reason never cut:
   `<id> needs a decision: hold past <date>: <reason>`, or for a `person:`
   hold `<id> needs a decision: waits on you: <reason>`; then an indented line
   `edit <ticket file path>: set held_until, remove the hold, or close; push to origin`
   (a `person:` hold omits `set held_until`).
   `show` lists `Review` tickets under `Needs a decision` with the same lines,
   and its JSON `held` entries gain `review_by` and `person`.
6. The drive pass appends one `hold_review` event per (ticket, review-by
   date) to `events.jsonl` (marker `own/hold_review`, as `scope_tripwire`
   keeps its own): `repo_key` (the map repository's stable claim key),
   `programme`, `programme_label` (`<repo>/<slug>`), `ticket`, `reason`,
   `review_by`, `person`,
   and `branch`, which names each `origin/prog/<slug>/<id>` in the map's
   repository and the ticket's `repos` with its count of commits not on the
   origin default branch (`none` when no such branch; `unknown (<why>)` for a
   repository that is absent or cannot be read). A ticket leaving
   `Review` drops its marker entry. The event is appended first, then the whole
   marker is rewritten by temp file and rename (an unreadable marker counts as
   unseen). `--dry-run` writes neither.
7. `notify.rs` pages `hold_review` once (`HOLD REVIEW <programme_label>/<ticket>`,
   the reason, the date (for `person:`, `waits on you`), the branch line, the
   ticket file path and the three choices, ending "push the edit to origin";
   the event carries that path), identity
   `hold_review <repo_key> <programme> <ticket> <review_by>`, and the digest
   lists it with the held tickets using `programme_label`. Test two map
   repositories sharing a slug, ticket id and review-by date: both page
   once, with distinct identities and repository-qualified labels.
8. An open `held_on` entry counts as a hold like `held:` in `drive/pass.rs`
   `parked_heads` and `parkable_ids`, and in `stranded/probe.rs`, so the
   stranded pass does not finish a branch its hold keeps.
9. Docs: SPEC §31 ticket format, the programme skill's ticket section and
   `features/work-programme-tickets.md` name `held_on`, `held_until` and
   `person:`; a changelog fragment.

## Stranded-work answer

The stranded pass probes every repository under the root that holds a
programme map, and reads a branch's ticket only in that branch's own
repository (`stranded/probe.rs` `Repo::ticket`). A `prog/<slug>/<id>`
branch in a repository whose map lives elsewhere finds no ticket file there
and is judged as a non-ticket branch; a repository with no map is not
probed at all. The frontier (`load/branches.rs` `branch_tips`) reads only
the map's repository. Not fixed here: which worktree a relaunch resumes and
which repository's branch wins are a design of their own, and the
`hold_review` page now names a cross-repository branch's unmerged work,
which is what made t02's rot invisible. A test pins the current reading
(a branch in another repository is not in `working`) so a fix changes it on
purpose; the fix is a leftover.

## Phases

- [x] Phase 1: parse, model, check, pause split, standings, render, drive
  page, notifier, docs, tests, the ticket's Resolution:
  `crates/greenlift-programme/src/programme/parse.rs`,
  `crates/greenlift-programme/src/programme/model.rs`,
  `crates/greenlift-programme/src/programme/analysis.rs`,
  `crates/greenlift-programme/src/programme/pause.rs`,
  `crates/greenlift-programme/src/programme/load.rs`,
  `crates/greenlift-programme/src/programme/notify.rs`,
  `crates/greenlift/src/cli/programme/render.rs`,
  `crates/greenlift/src/cli/programme/drive/pass.rs`,
  `crates/greenlift/src/cli/programme/drive/prepare.rs`,
  `crates/greenlift/src/cli/programme/drive/eligible.rs`,
  `crates/greenlift-programme/src/programme/reclaim/repository/shared.rs`,
  `crates/greenlift-programme/src/programme/stranded/probe.rs`,
  `crates/greenlift-programme/src/programme/frontier.rs`,
  `crates/greenlift/src/cli/programme/bump.rs`,
  `crates/greenlift/src/cli/programme/graph.rs`,
  `crates/greenlift/src/cli/programme/session.rs`,
  `docs/SPEC.md`, `claude-plugin/skills/programme/SKILL.md`,
  `features/work-programme-tickets.md`,
  `docs/programmes/follow-ups/hollow-pillow-a-held-ticket-clears-or-surfaces-when-its-cause.md`

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| unit: `held_on` on a ticket of another repo, open then closed on origin | Held, then Frontier, ticket file unchanged | `hold_review::a_ticket_held_on_another_repository_is_ready_once_that_ticket_closes`: Held, then Frontier after a commit on the other origin only; pilot `/tmp/hp-pilot`: `a` printed `held on: other:p/t1`, then `Ready` after `other:p/t1` closed on its origin |
| unit: `held_on` whose ticket never closes, past the default date | Review, not Frontier | `a_held_on_that_never_closes_is_reviewed_and_paged_with_its_branch` and `analysis::a_held_on_ticket_that_never_closes_is_reviewed_after_its_default_date`: Review |
| unit: free-text hold past `held_until`; `person:` hold | Review; Review at once | `a_free_text_hold_is_reviewed_past_held_until_and_a_person_hold_at_once`: Review, Review (`ReviewBy::Person`) |
| unit: `check` on bad `held_on`, bad `held_until`, `held_until` with no hold | three problems with lines | `held_on_and_held_until_are_read_and_their_faults_refused_on_their_lines`: three problems, each on its key's line |
| drive: two passes over a map with a Review ticket | one `hold_review` line in events.jsonl | `programme_drive::a_held_on_ticket_starts_once_its_cause_closes_and_a_due_hold_pages_once`: 1 line after pass 1, still 1 after pass 2 (`ticket` t2, `review_by` person) |
| drive: the ticket leaves Review | its marker entry is gone | unit `a_due_hold_is_paged_once_per_key_and_again_after_it_leaves`: marker emptied, the ticket paged again when it comes back (not observed through a drive pass) |
| unit: `held_on` naming a missing repository or ticket | Held, reason says why | `a_held_on_naming_a_missing_repository_holds_and_says_why`: Held, cause `cannot be read: …` |
| git repo with a set committer date: default review-by, then an edit not touching the hold | date + 7d, unchanged by the edit | `the_hold_date_is_the_last_hold_line_change_however_it_is_written`: hold 2026-12-01, `repos` edit 2026-12-15 → key 2026-12-08 |
| unit: `prog/<slug>/<id>` branch in another repository | not in `working` | `a_branch_in_another_repository_is_not_in_flight_but_its_page_names_it`: Held, not InFlight; page `prog/m/h (home: none; other: 1 unmerged commit)` |
| unit: `held_on` ticket with an unmerged branch | no stranded event | `probe::a_held_on_ticket_s_branch_is_held_like_a_held_line`: class Held while open, not Held once `cause_closed` reads closed; `drive::a_held_on_branch_is_judged_once_its_cause_closes`: parked only once released |
| notify: `hold_review` event | one page naming ticket, reason, branch work | `a_hold_review_pages_its_reason_branch_and_file_once_per_repository`: the page text, identity per repository, a 200+ character three-repository branch line kept whole |
| piloted: `relais programme frontier` on a temp map with each hold | the lines of Behaviour 5 | `/tmp/hp-pilot`, binary of this branch: `b needs a decision: hold past 2026-12-20: relaunch refused by tooling`, `  edit …/b.md: set held_until = "YYYY-MM-DD", remove the hold, or close; push to origin`, `c needs a decision: waits on you: person: run greengate trust`; `show --json` `needs_decision: true`, `review_error: null` |
| unit: expired hold on a ticket with an unmerged map-repository branch | Review, page names the branch | `a_held_on_that_never_closes_is_reviewed_and_paged_with_its_branch`: Review, `prog/m/h (home: 1 unmerged commit)` |
| unit: `held_on`-only ticket with a pushed branch | no stranded event | `probe::a_held_on_ticket_s_branch_is_held_like_a_held_line` and `drive::a_held_on_branch_is_judged_once_its_cause_closes`; a drive pass over a pushed branch not observed |
| unit: `held_on` repository removed from disk | awaited and cloned back, page branch line `unknown` | `a_held_on_naming_a_missing_repository_holds_and_says_why`: Held, cause `cannot be read: …`; the branch line `unknown` and the clone-back not observed (leftover) |
| unit: unrelated edit to a held ticket | review-by date unchanged | as the committer-date row: key 2026-12-08 after the 2026-12-15 edit |
| git repo: `Held: x`, an indented `held: x` and a quoted `"held_on"` key, committed 8 days ago | Review | `the_hold_date_is_the_last_hold_line_change_however_it_is_written`: an indented `Held:` and a quoted `"held_on"` both Review on 2026-12-16 |
| `cargo test -p greenlift-programme` and the relais programme tests | green | lib 875 passed; `greenlift` bin `programme` 318 passed; integration bump 5, claims 47, drive 71, graph 8, reclaim 3, repos 33, session 17, stranded 7 passed; clippy `-D warnings` exit 0 |

## Implementation review

- implementation-review (opus): rework → approve-with-changes → approve-with-changes; closed-cause branch, flag argument, wildcard, hidden effect, swallowed error fixed.
- backend (sonnet): fetch the held tickets' repos, uncut branch line, drive test through the fetch; fixed. lang:rust (sonnet): approve; `Released` newtype and stranded error text carried.
- tui (sonnet): approve; summary keeps causes, `held_until` format, `review_error`; long reason cut on the page carried. unix (sonnet): approve.

## Rollback

Revert the PR. The parser refuses unknown front matter keys (`parse.rs`), so
tickets carrying `held_on` or `held_until` then fail `check`, and `held_on` no
longer holds them. Before reverting, turn each into a `held:` line and remove
the keys. `held_on` and `held_until` join the parser's key list in Phase 1.

## Decision log

- 2026-12-26: implemented in this session, not by a relais run: the change
  crosses parse, analysis, drive and notify, and its decisions are the
  ticket's.
- 2026-12-26: closed. Carried as leftovers: an expired hold on a paused map
  does not page; `prog/` branches in repositories other than the map's are
  not read as in flight; the clone-back of a removed `held_on` repository, the
  `unknown` branch line of a removed `repos` checkout, and a drive pass over a released ticket's pushed branch are not observed; the
  page cuts a long reason before its causes.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=6354c489c554 -->
