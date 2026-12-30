---
status: done
branch: prog/fleet-orchestrator/lunar-desert-stranded-dry-run-over-every-repository-finishes
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/lunar-desert-stranded-dry-run-over-every-repository-finishes
plan-id: p-01MB2B1SBX9J2B32C26MGNCFXV
---
# The stranded pass reads every repository in time

## Review panel
👉 **Decide:** none — approve if a cache of closed pull requests is an acceptable price.
📍 relais · 5 phases · 4 merge candidates · 1602 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Changed by review:** `[]` boards; a server count guards the cache; `next:` repeats the failed read.
**Verdicts:** last round 3 approve-with-changes, 1 approve; 6 carried; words 969 → 1602 (×1.65).

## Picture
```
 per repository, today                      after
 fetch            1-2 s                     1-2 s
 board           35-85 s  own + 76 siblings 1-57 s  own rows only
 pull requests   243 s    homelab, 56 pages ~8 s    open + recent pages
                                             ▲
                       orchestrator/stranded-pulls/<repo>.json
                       (closed pull requests, kept between passes)
 launch records  every prog/ branch       once per programme (FleetHold)
```
The cuts drop reads whose answer the pass never uses or already has.

## Goal
`greenlift programme stranded --dry-run --quiet` over every repository ends
under 580 s on this host, and the tick's pass, which makes the same reads
every 10 minutes, costs as much less.

Measured on 2026-12-30 with 0.125.0, load 11 to 55, repositories read one
after another:
- all repositories: stopped at 590 s in the tenth of about 19;
- `greenbelay board --repo <name>`: 34 to 60 s for each small repository,
  `blue-factory` (no row at all) included. The same board without its scan
  of the other repositories under the plan root: `blue-factory` 1 s,
  `greentopo` 1 s, `greengate` 4 s, `decisions` 9 s, `relais` 21 s,
  `homelab` 57 s, with the same worktree rows;
- `--repo homelab`: 393 s, of which 243 s in `curl`: 2758 pull requests, 56
  pages of 50 (the server's maximum), about 4 s each. Eight pages at once
  took 18 to 24 s each, so asking in parallel gains nothing;
- `--repo relais`: 93 s, of which 49 s the board.

Expected after, from the above: `homelab` about 130 s (393 − 243 + 8 − about 28 of board) and `relais` about 65 s, which leaves about 385 s for the other 17, 22 s each. This margin is thin. If the second run misses 580 s, the per-repository times are recorded and the ticket stays open.

## Non-goals
- No change to a class, a step, or what a branch is judged by.
- No reading of repositories in parallel: the host is loaded and the forge
  answers no faster.
- No change in greenbelay. Its `--no-siblings` flag is ticket
  greenbelay:follow-ups/t104.
- `reclaim`'s own board call (`reclaim/host.rs`) is not changed.
- GitHub's list stays one `gh pr list` call (13 s for `relais`).

## Code review
- relais: backend, lang:rust, unix (tui left out: one stderr line added)

## Behaviour
**Board.** The scan of the siblings yields rows named `<repo>:<branch>`. A
git branch name holds no `:`, so the pass matches none of them. The stranded
pass and the drive's board read (`drive/in_process.rs`) both call one new
function, `stranded::board::run_board(dir, wall)`: it runs
`greenbelay board --since 14d --json` in the main checkout `dir` with
`GREENBELAY_PLAN_ROOT=<dir>` in that child's environment only. Without
`--repo`, greenbelay reads the repository of its working directory; under
that root it finds no sibling. Without `--repo`, greenbelay also leaves out a
repository with no entry and nothing landed, and prints `[]`: `run_board` reads
an exit-0 `[]` with an empty stderr as no rows. Any other document without the
checkout stays an error. The `next:` command printed after a failure is the
read that failed, `<dir>` shell-quoted:
`(cd <dir> && GREENBELAY_PLAN_ROOT=<dir> greenbelay board --since 14d --json)`.

**Pull requests on Forgejo.** `Forge::pull_requests` takes a cache directory,
`<state>/orchestrator/stranded-pulls`. The file
`<host>/<owner>/<name>.json` (mode 0600, directories 0700) holds a format
version, the closed and merged pull requests read so far, and the newest
`updated_at` the server gave. `updated_at` is parsed as a date, never
compared as text (offsets change with daylight saving).
1. No file, one that does not parse, or another version: every page of
   `state=all` in the server's default order, as today (no `sort`), one entry
   per number.
2. With a file: every page of `state=open`, then pages of
   `state=all&sort=recentupdate` until one holds an entry updated more than
   an hour before the kept `updated_at`. The hour covers an update committed
   after the page that should have shown it.
3. Merged by number, the later read winning: kept closed ones, then the open
   list, then the recent pages. An open pull request is never kept, so its
   head and `mergeable` are always read now.
4. The file is replaced atomically after a whole listing only, by a dry run
   too: it is a cache under the state directory. A failed page is an error as
   today and leaves the file as it was.
5. A listing with an entry whose `updated_at` is absent or unreadable is not
   kept. One met on a recent page ends the short way: every page is read as in
   1, and the file stays as it was.
6. A file that cannot be read, parsed (another version included) or written fails nothing: the listing goes on
   and one line on stderr names the file and the cause
   (`greenlift: stranded: <repo>: pull request cache <path>: <cause>`),
   whatever `--quiet` says. An absent file is silent. A file that does not
   parse is named the same way. The line ends with what follows: `; reading
   every page` after a failed load, `; the next pass reads every page again`
   after a failed write with no earlier file, `; the earlier file is kept`
   otherwise.

Before the listing, the pass says `greenlift: stranded: <repo>: reading pull requests` on stderr (silent under `--quiet`), since a first, uncached listing takes minutes.

A pull request deleted on the server would stay in the file and go on naming a
branch closed or merged. So the merged list has to hold as many pull requests
as the `X-Total-Count` header of the first recent page says (`curl -w
'\n%header{x-total-count}'`, the last line of the output). The same count catches
one that a page shift hid from the open list. One count more or less, or no
count to read, drops the kept entries: the listing is read again as
in 1 and the file replaced. A pull request opened during the reads is on that
first page and in its count, so it causes no second reading.

**Launch records.** Added after the first timed runs: the empty-cache run took
596 s, and a sample of the pass showed most of its own time in
`FleetHold::fenced_here`, which read the 1900 launch files again for each
`prog/` branch. `FleetHold` now keeps the records of each programme from the
first read, for that repository's pass. The probe asks about every branch in
one loop before any step, and that answer (fence marker included) was already
kept for the pass, so only a launch made and fenced during that loop can be
missed. A ticket launched since holds a live claim, which is read on every
call.

## Phases
### Phase 1: both reads, in one pull request
- [x] `crates/greenlift-programme/src/programme/reap.rs`: a run of
  `RealProbes` with one variable set for the child.
- [x] `crates/greenlift-programme/src/programme/stranded/board.rs`:
  `run_board`; used by `crates/greenlift/src/cli/programme/stranded/repository.rs`
  and `crates/greenlift/src/cli/programme/drive/in_process.rs`.
- [x] `crates/greenlift-programme/src/programme/stranded/pull_request.rs` (new: the
  shared types, so the two modules make no cycle) and
  `crates/greenlift-programme/src/programme/stranded/pulls_cache.rs`
  (new): the file, its load, merge and store.
- [x] `crates/greenlift-programme/src/programme/stranded/forge.rs` and
  `crates/greenlift-programme/src/programme/stranded/probe.rs`: the listing
  uses it; `Probed` carries the cache's note.
- [x] `crates/greenlift/src/cli/programme/stranded/repository.rs`: the launch
  records of a programme read once.
- [x] `features/work-programme-tickets.md`: its rules for the board's `next:`
  (PR #1677, landed meanwhile), the cache and its lines.
- [x] Tests in the same modules, `crates/greenlift/tests/programme_stranded.rs`
  and `crates/greenlift/tests/programme_drive.rs`; a fragment under `changes/`.

## Decision log
- 2026-12-30: the documented variable `GREENBELAY_PLAN_ROOT`, not a wait for
  t104: it works with the installed greenbelay. decided-by: agent (ADR-0080).
- 2026-12-30: a cache, not `pulls/{base}/{head}` per branch: that answers one
  pull request for one base, and a branch can have several.

## Verification
| input | expected |
|---|---|
| unit: a stub forge with a kept file | the open pages and one recent page asked, no other; the closed ones kept are listed |
| unit: an open one kept earlier, now merged | listed once, merged |
| unit: a recent page all newer than the limit | the next page is asked |
| unit: a corrupt file; a failed page | full listing and a note; an error and the file unchanged |
| unit: a cache path that cannot be written | the listing succeeds, with the note |
| unit: one entry with no `updated_at`, with and without a kept file | the whole listing; no file made, the kept one unchanged |
| unit: a kept closed pull request the server deleted | the count differs: the whole listing, without it, and the file replaced |
| unit: entries 59 and 61 minutes before the kept date, in another offset | only the second ends the reading |
| unit: a stored file (unix) | mode 0600, directory 0700 |
| test: a stub `greenbelay` printing `[]`, exit 0 | no board error and no row; with a line on stderr, a board error |
| test: the binary with a stub `greenbelay` | it sees no `--repo`, the checkout as working directory and as `GREENBELAY_PLAN_ROOT`, from the pass and from the drive |
| unit: a launch file added after the first read | that pass answers from the first read; the next one meets the file |
| unit: a claim taken after a branch was first judged free | the step is refused: `its ticket has a live claim` |
| the built binary, all repositories, `--dry-run --quiet`, twice | the first (empty cache) timed; the second under 580 s; both read every repository (no repository unread on stderr, captured apart from stdout) |
| real `greenbelay`, in `homelab` and `relais`: `board --repo <name> --since 14d --json` against `run_board`'s call | for every branch of the repository, equal `path`, `owner`, `sessions` ids and `pushed`, but for sessions active between the two |
| `--repo homelab --dry-run --json`, empty cache then kept cache | the same rows, but for branches that moved between the two |
| `homelab`, a full cache put back by a day (its last day's entries dropped, its date moved back): the incremental listing against the full one | the same numbers, states and branches, but for those updated during the two reads |

## Verification results
2026-12-30, debug builds, state of the live tick (`GREENLIFT_STATE_DIR`). "First
build" is the one before the import cycle split, the count on every page and the
review's fixes; "final build" is commit `a233c72ba8`, the last code commit.
| input | observed |
|---|---|
| a kept file; a closed one stored once, the date advanced | `a_kept_file_asks_the_open_pages_and_one_recent_page`, `a_short_listing_stores_a_newly_merged_one_once_and_advances_the_date`: pass |
| an open one kept earlier, now merged | `a_later_read_wins_over_a_kept_entry`: pass |
| a recent page all newer; 59 and 61 minutes | `a_recent_page_newer_than_the_limit_asks_the_next_one`, `only_an_entry_more_than_an_hour_before_the_kept_date_ends_the_reading`: pass |
| corrupt file, other version, failed page, unwritable path | `a_corrupt_file_is_named_and_every_page_read`, `another_versions_file_is_named_and_every_page_read`, `a_failed_page_is_an_error_and_leaves_the_file`, `a_cache_that_cannot_be_written_is_named_and_the_listing_stands`, `a_file_that_cannot_be_replaced_is_kept_and_named`: pass |
| undated entry; deleted pull request; one number on two pages | `an_undated_entry_reads_every_page_and_keeps_nothing`, `a_count_the_server_does_not_hold_reads_every_page_and_replaces_the_file`, `one_number_on_two_pages_of_a_full_listing_is_listed_once`: pass |
| file modes; stored fields | `the_stored_file_and_its_directories_are_private`, `version_1_stores_these_fields`: pass |
| the stub `greenbelay` | `the_board_is_read_in_the_checkout_under_its_own_plan_root`, `an_empty_board_is_no_row_unless_words_come_with_it`, and the drive's in `programme_drive.rs`: pass |
| launch records read once; unreadable ones | `a_branch_whose_latest_session_was_fenced_here_is_held_after_the_release` (a file added after the first read is met by the next pass only), `unreadable_launch_records_are_said_once_for_two_ticket_branches`: pass |
| a claim taken after the branch was judged free | `a_busy_claimed_or_moved_branch_is_refused` (there before): pass |
| all repositories, first build, launch records still read per branch | empty cache 596 s, kept cache 472 s and 555 s; loads 9 to 15 |
| all repositories, first build, all three fixes | empty cache 445 s, kept cache 459 s at loads 11 to 14; no repository unread, no count line. 0.125.0 had not ended at 590 s |
| all repositories, final build | kept cache 302 s at loads 7 to 11; exit 0, nothing on stderr |
| `homelab`, `curl` | 117 to 143 s with an empty cache, about 4 s with a kept one |
| `homelab`, kept cache, and cache put back a day (54 dropped) | the same 2305 rows as the empty cache; the 2729 kept entries equal the full listing's |
| `homelab`, 0.125.0 beside the first build | the same 2305 rows: class, pull request, head, owner, outcome |
| real `greenbelay`, both calls | `homelab` 78 and `relais` 47 rows, equal path, owner, sessions and push |
| one board, scan of the siblings on and off | `blue-factory` 52 s and 1 s, `greengate` 39 s and 4 s, `decisions` 60 s and 9 s |

## Implementation review
- implementation-review: approve on the confirming delta; two rounds approve-with-changes before it, all findings fixed but one (277k, 176 s).
- backend: approve (167k, 180 s); lang:rust: approve (132k, 101 s); unix: approve (149k, 81 s).
- deliberate: `every_page(keep: Option<&Path>)` keeps its optional argument; it is documented and has three call sites in one file.

## Full reviews (reference)
Each reviewer's text is in the session transcript and the plan-review ledger.
- Round 1 (sonnet): backend (5), lang:rust (3, one blocking: `[]` for a quiet
  repository), tui (3), unix (3): approve-with-changes, all accepted.
- Round 2: unix approve; backend (2 low), lang:rust (1 low), tui (1 low)
  approve-with-changes, carried.
- Codex: approve-with-changes, 2 applied (deleted pull requests; undated
  entries). The count check replaced the double read of the open list.
- Backend after Codex: approve-with-changes, 2 carried.
- Backend on the launch records paragraph: approve-with-changes, 3 low, applied.

Carried into implementation; the implementation review holds the code to them.
- backend Delta #1: the count fallback says one stderr line, whatever `--quiet`
  says: `greenlift: stranded: <repo>: pull request cache <path>: <held> held,
  <total> on the server; reading every page`; the second timed run has none.
- backend Delta #2: the file is replaced after every completed listing, short or
  full (rule 5 excepted), and a unit test shows a short one stores a newly
  closed pull request and advances the date.
- lang:rust: a unit test for one number on two pages of a full listing.
- tui: `probe::Inputs` carries a `say` callback, so the progress line and a
  load note come before the first page.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=5b9b806b2d15 -->
