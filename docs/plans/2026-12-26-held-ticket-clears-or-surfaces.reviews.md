# Full reviews: A held ticket clears or surfaces when its cause goes

All seats ran on sonnet; Codex on its own model at high effort.

## Round 1

- backend: approve-with-changes (74k, 86 s). Accepted: expired hold beats a branch; stranded pass reads `held_on`; `held_on` repositories awaited and kept from reclaim; hold date from hold-line commits; `unknown` branch read; `unix` in Code review. Rejected: `adds=contract` (only relais reads the keys; Rollback states the old-relais refusal); rollback duplicate of lang:rust#2.
- lang:rust: approve-with-changes (65k, 60 s). Accepted: stranded `held_on`; Rollback corrected (parser refuses unknown keys); hold-line date; test rows; `TicketRef`. Rejected: failed date read as an error (would blank every listing); person wording duplicate of tui#2.
- tui: approve-with-changes (39k, 27 s). Accepted: `held_on` lines never cut; stderr lines with person wording and the next action; `show` lists Review; page names the ticket file. Rejected: `unknown` duplicate of backend#6.
- unix: approve-with-changes (59k, 59 s). Accepted: fetch and clone back `held_on` repositories; failed date read said on stderr and stands Review; marker temp + rename, `--dry-run` writes nothing. Rejected: duplicates of tui#2 and backend#6.

## Round 2

- backend: approve-with-changes (82k, 35 s). #1 blocking (date regex narrower than the parser) applied; #2 (no `review_by` for an unreadable date) and #3 (duplicate Verification rows) carried into implementation.
- lang:rust: approve-with-changes (75k, 18 s). #1 high, same as backend#1, applied; #2 (`Option` review_by keyed `unreadable`) carried.
- tui: approve-with-changes (45k, 12 s). #6 (wording for an unreadable date) and #7 (`Held` carrying labels as data) carried.
- unix: approve-with-changes (76k, 29 s). #2 high, same as backend#1, applied; #1 (named drive fetches `held_on` repositories) and #3 (interrupted read appends no event) carried.

## Delta (the date pattern)

- backend approve-with-changes (no new blocker); lang:rust approve; tui approve; unix approve-with-changes, its two mediums (named-drive fetch, unreadable-date key) carried into implementation.

## Codex

- approve-with-changes. #2 high applied (page identity and event carry the map repository's key and `<repo>/<slug>` label). #1 high rejected: deriving the date by parsing each revision costs a parse per revision on every standings call, and the `-G` read only errs toward an earlier page (a multiline `held_on` edit) or a rare renewal (a fenced example). #3 medium carried: a paused map's holds still page.
- backend re-ran on the Codex edit: resolved, no new blocker.

## Carried into implementation

1. An unreadable hold date: `review_by` is `None`, keyed `unreadable`, worded `hold date unreadable (<why>)`.
2. `Held` carries free text and open labels as data.
3. Duplicate Verification rows removed.
4. A named drive fetches each `held_on` repository.
5. A read cut by a signal or a spent gate budget appends no event.
6. A two-repository identity row in Verification.
7. A paused map's expired holds still page (Codex #3): done if in reach, else a leftover.
