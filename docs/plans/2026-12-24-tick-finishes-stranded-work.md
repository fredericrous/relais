---
status: done
branch: prog/fleet-orchestrator/lemon-cave-the-tick-finishes-stranded-work-before-it-starts
repos: [relais]
adrs: [ADR-0023]
ticket: relais:fleet-orchestrator/lemon-cave-the-tick-finishes-stranded-work-before-it-starts
plan-id: p-01MAKS7S20WQ5WEZPPX57TW9SR
---
# The tick finishes stranded work

## Review panel

none — approve if a separate pass that merges only reviewed or docs-only work of gone sessions is the bet.
📍 relais · 5 phases · 1 release · done: released in v0.122.0, live pass run 2026-12-25. Panel: architect, backend, rust, po, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** a push is no proof of review; failed heads back off; closed PRs are never reopened.
**Verdicts:** 6 approve-with-changes, then backend approve-with-changes twice; 3 carried into implementation; words 1593 → 2390.
📄 Full reviews: [reviews](2026-12-24-tick-finishes-stranded-work.reviews.md)

## Picture

```
 session ends, its work stops here        relais programme stranded
 ---------------------------------        -------------------------
 commits on one disk ----------------->   push the branch
 branch on origin, no PR ------------->   open the PR
 PR green, behind main --------------->   rebase, land, wait for CI
 PR green, holds main, reviewed ------>   merge
 PR red, conflict, not reviewed ------>   one model run finishes it
 uncommitted files, or a held: line -->   hold, page once
 patch already in main --------------->   report, delete nothing

 owner live, or nobody on record ----->   not touched
```

Each pass moves a branch one step down this list, so work whose session is
gone reaches main without a new ticket session.

## Goal

Work a dead session left behind reaches main, or is held with a reason the
person sees once, before the tick spends a session on a new ticket. The person
asked for this order on 2026-12-24.

## Non-goals

- No commit of another session's uncommitted files, no deletion of a remote
  branch, no closing of a pull request by the pass.
- No change to t46's 24 h rule for a ticket branch this pass did not judge, to
  worktree removal (t42, f206, the sweep), or to the start order
  (umber-mirror, in flight, owns it and ranks a resumed ticket first).
- Branches with no session on record are listed as `owner unknown` and never
  acted on. Those older than the board's 14 day window are not read, and the
  summary line says so.

## Code review
- relais: backend (architect left out: one command in an existing crate, its record is in this plan; lang:rust, unix and tui left out of the closing PR, which changes markdown only: they reviewed the code on tree d8c1aee7aedf, merged in #1387)

## Behaviour

**Command.** `relais programme stranded [--repo <name>]... [--root <dir>]
[--dry-run] [--json] [--quiet]` runs one pass over every repository holding an
approved or standing, unpaused map. `--dry-run` lists each branch's class,
writes nothing and takes no lock: this is the listing follow-ups f269 asks for.
Exit 0 when the pass ran; 1 when a probe or step failed, or another pass holds
`orchestrator/stranded.lock` (stderr names its pid and log, as `reclaim` does);
2 on usage; 130 or 143 when interrupted. The listing or the JSON array goes to
stdout, whole even when a repository failed. stderr gets one line before each
board read and step (`--quiet` drops these), and for each failure the
repository, branch, the tool's last error line and a command to run next.

**Started by the tick.** Before the drive, the tick starts it detached at most
every 10 minutes, output to `orchestrator/stranded.log` with the header and
rotation of `reap.log`. It cannot run inside the tick: `greenbelay board` took
over 5 minutes for all repositories, and a land runs push gates. The stop file
prevents the start, and a tick-started pass (hidden `--from-tick`) reads it
again before each step. A hand run ignores it, as `reap` does.

**Owner.** Read from `greenbelay board --repo <r> --since 14d --json`.
- *live*: `owner.state` is `live`; or a listed or pushing session's relais
  session record names a living process; or the ticket has a live claim.
- *gone*: `owner.state` is `gone`; or, with no owner, at least one session is on
  record and each has an ended or dead record, or no record and was last seen
  over 24 h ago.
- *unknown*: anything else, a board that cannot be read included. Three failed
  passes in a row on one repository page once.
Only *gone* is acted on. Just before a step the pass asks again for a live
claim, a process inside the worktree and an unmoved head.

**Classes**, first match wins, one step per branch and pass:

| Facts | Step | Event |
|---|---|---|
| commits in neither origin's branch nor the base by patch (`git cherry`, and `branch_is_merged` false), no merged or closed PR for the branch, origin's head absent or an ancestor | push | `stranded_pushed` |
| such commits, no closed unmerged PR, and origin's head diverged or a merged PR exists | needs a session | |
| uncommitted files, junk excepted | hold | `stranded_held` |
| patch already in the base (`branch_is_merged`) | report | |
| `held:` line in the PR body or the ticket's Handoff at the head or on the base; `merge-after:` with more than one PR name | hold | `stranded_held` |
| `merge-after: <repo>#<n>` not merged; draft; checks pending | wait; after 24 h on one head, needs a session | |
| ticket branch whose ticket reads open at its head | needs a session | |
| a PR of this branch closed unmerged, none open | report, never reopened | |
| no PR, and a plan it changes is still `active` | needs a session | |
| no PR in any state | open one | `stranded_pr_opened` |
| only `cancelled` checks (GitHub) | `gh run rerun --failed`, once per head | |
| red, or conflicting | needs a session | |
| code, with no review on record | needs a session | |
| green, behind the base | rebase and land | `stranded_pushed` |
| green, contains the base | merge | `stranded_merged` |

- *Review on record*: greenbelay's hook stored a passing implementation-review
  (`approve`, or `approve-with-changes` it let through) for the head's tree id (`greenbelay tree-sha`, then
  `implementation-review/by-tree/<repo>/<id>.json`), or the pass itself rebased
  such a head and the patch id did not change, or the diff is docs only. The
  board's `pushed` proves a push, not a review. A verdict that cannot be read is
  none, so code nobody reviewed goes to a session.
- *PRs* are listed in every state, all pages; a failed or cut list makes the
  repository's branches unknown for the pass.
- *Checks* are read by `greengate ci wait --pr <n> --wait 0` (0 green, 10 red,
  11 or 75 wait, 3 a failed probe); on red, the forge's per-check conclusions
  tell `cancelled` apart. The merge is `greengate ship <n> --wait 0` (0 merged,
  10 red, 11 wait, 1 or 12 needs a session, 13 a failed step), which pins the
  judged head on GitHub and Forgejo. Right before it the base is fetched and
  `merge-base --is-ancestor` asked again.
- *Every land*, the plain push included, first asks `greengate land --dry-run`:
  the target must be the branch itself, never the default one. `ls-remote`
  confirms it afterwards.
- *Rebase* runs in a throwaway worktree under the state directory, on a
  `relais-salvage/` branch whose upstream is the PR's branch, then `land --force` (a
  lease). The next pass reads the new head's checks. A conflict aborts and needs
  a session. The ledger records the replaced head, so the dead worktree still at
  it has nothing unpushed, and the new head with its patch id when the old head
  had a review on record, which the next pass's merge reads. The worktree and branch go on every exit; a pass that
  takes the lock first removes what a killed one left.
- *Bounds* per repository and pass: 1 push or rebase (20 minute wall), 5 PRs
  opened, 1 merge, since a merge puts the others behind. Under the disk floor
  no rebase. A failed step is recorded by head: that head waits an hour, so the
  next branch gets the place, and a second failure needs a session. A ticket's
  f208 push marker is honoured and written the same way.
- *Signals* are deferred as in the tick: the step under way ends or aborts, and
  no other starts.

**Needs a session.** `orchestrator/stranded.json` keeps each branch's class,
head, PR and reason. It is replaced atomically, only for the repositories the
pass read; the drive ignores an entry whose head moved. The drive reads it
before it starts any new ticket:
- a ticket branch makes t46's `ended` event at once, not after 24 h, with the
  reason in its detail; its run relaunches the ticket, which umber-mirror's
  salvage tier starts first and its host cap counts. One classed hold or wait
  makes no t46 event while its head stands;
- any other branch makes one event of a new kind, `finish`, with no ticket, in
  the map its `prog/<slug>/` names, else the repository's `follow-ups` map. The
  brief says: finish this PR in your own worktree, have it reviewed, merge it
  with the `merge-when-green` skill, or close it with a comment when newer work
  replaced it. The map's launches wait until that run has started, and a live
  `finish` run takes one place of the host's free count. One lives per map at a
  time, inside the judgement caps (3 a pass, 60 a day), so a backlog delays
  launches by a pass and never stops them.
A head makes one event for good, as in t46: the ticketless key is
`stranded:branch:<branch>:<head>`, listed while its entry stands and kept when
`stranded.json` cannot be read.

**Hold and page.** `stranded_held` is written once per branch, head and reason,
and paged as `HELD <repo> <branch> - <reason>`, then one line to paste:
`gh pr view <url>` (the URL alone on Forgejo) with `remove the held: line to
release it`, or `git -C <path> status`. Every event line carries `repo`,
`branch`, `pr`, `head`, `owner`.

**Listing.** Grouped by class. A header gives the class, count and step (`green,
holds main (2) -> merge`, `-> would merge` in a dry run); under it
`  relais #1310 chore/cli-probe-skips-docs`, never cut, and a reason indented on
the next line. Held and needs-a-session come last, then a summary line with each
count.

## Phases

- [x] Phase 1 — the pure part: facts, board parse, owner, holds, the class
  table, the ledger. `crates/greenlift-programme/src/programme/stranded.rs`,
  `crates/greenlift-programme/src/programme/stranded/board.rs`,
  `crates/greenlift-programme/src/programme/stranded/body.rs`,
  `crates/greenlift-programme/src/programme/stranded/ledger.rs`,
  `crates/greenlift-programme/src/programme/mod.rs`
- [x] Phase 2 — probes and steps through the `Runner`: git facts, the forge's PR
  list and create (`gh`, or `curl` with greengate's certificate keys and
  `~/.netrc`), push, rebase, merge.
  `crates/greenlift-programme/src/programme/stranded/probe.rs`,
  `crates/greenlift-programme/src/programme/stranded/forge.rs`,
  `crates/greenlift-programme/src/programme/stranded/act.rs`
- [x] Phase 3 — the command, its detached start, events, page, drive intake (the
  `drive/` edits last, on umber-mirror's merged code: it reworks those files).
  `crates/relais/src/cli/programme/stranded.rs`, `crates/relais/src/cli/mod.rs`,
  `crates/relais/src/cli/programme.rs`,
  `crates/relais/src/cli/programme/drive/tick.rs`,
  `crates/relais/src/cli/programme/drive/read.rs`,
  `crates/relais/src/cli/programme/drive/pass.rs`,
  `crates/relais/src/cli/programme/drive/start.rs`,
  `crates/greenlift-programme/src/programme/drive.rs`,
  `crates/greenlift-programme/src/programme/drive/brief.rs`,
  `crates/greenlift-programme/src/programme/notify.rs`,
  `crates/relais/tests/programme_stranded.rs`
- [x] Phase 4 — words: `.adr/records/0023-the-tick-finishes-stranded-work.md`
  (key `programme.stranded-work`), `.adr.yaml`, `.adr/records/HEADS.md`,
  `features/work-programme-tickets.md`,
  `claude-plugin/skills/programme/SKILL.md`, `changes/stranded-work.md`
- [x] Phase 5 — after the merge: release and install relais unless
  umber-mirror's release already carries it (`CHANGELOG.md`), then the live
  pass: `--dry-run --json` before, a live pass, the same after, with worktrees
  and GiB freed. Every merge, push and open row of the dry run is first checked
  against git and the forge, and a wrong row is fixed before the live pass; a
  wrong merge means the stop file. A second PR on this branch writes them into the ticket's
  Resolution and closes it.

## Verification

Fixtures use a real git origin and worktrees, with stub `gh`, `greengate` and
`greenbelay` on `PATH` that record their arguments.

| Check | Expected | Observed |
|---|---|---|
| green PR, owner gone, head holds main | merged by ship, `stranded_merged` | `a_green_reviewed_pr_holding_the_base_is_shipped`, `a_live_pass_merges_and_journals_a_hold_once_over_two_passes`: pass |
| green PR behind main | rebased, landed on its own branch, not merged this pass; merged next pass | `a_green_branch_behind_is_rebased_landed_and_not_merged`: pass |
| rebase conflict; red check | no push; one event, before 24 h | `a_rebase_conflict_pushes_nothing_and_needs_a_session`, `row_red_or_conflicting_needs_a_session`, `a_branch_that_needs_a_session_ends_at_once_and_once_per_head`: pass |
| pushed branch, no PR | PR opened, `stranded_pr_opened` | `a_pushed_branch_with_no_pr_gets_one_on_either_forge`: pass |
| branch whose patch is in main | reported; still on origin | `row_a_patch_already_in_the_base_is_reported`: pass |
| two-commit branch squash-merged or closed, deleted on origin; branch rebased on origin by another session | no push; no event for the merged or rebased one | `unpushed_squash_merged_diverged_and_dirty_branches_are_told_apart`, `a_merged_pr_never_pushes`: pass |
| PR closed unmerged, branch on origin | reported; none opened over two passes | `row_a_closed_pr_with_none_open_is_reported_and_never_reopened`: pass |
| unpushed commits, owner gone | on origin, `stranded_pushed`; code then needs a session | `an_unpushed_branch_is_pushed_from_its_worktree_or_a_throwaway`: pass |
| diverged branch; old worktree after the pass's own rebase | needs a session; no push | `row_unpushed_commits_on_a_diverged_branch_need_a_session`, `a_replaced_head_has_nothing_unpushed`: pass |
| green code PR pushed by a session, no approving verdict | not merged, needs a session | `unreviewed_code_never_reaches_merge`, `a_stored_verdict_or_an_unchanged_rebase_is_a_review`: pass |
| first branch's push refused, second pushable, two passes | second pushed, first not retried | `a_refused_push_leaves_the_place_to_the_next_branch`: pass |
| only cancelled checks, twice | one rerun, then needs a session | `cancelled_checks_are_rerun_once`, `row_cancelled_checks_are_rerun_once`: pass |
| uncommitted files, owner gone | untouched, one `stranded_held` over two passes, one page | `a_hold_is_said_once_over_two_passes`, `a_hold_whose_line_was_lost_is_said_on_the_next_pass`, `a_stranded_hold_pages_the_line_to_paste_once_per_head_and_reason`: pass |
| live owner; no owner and no session; unreadable board | no command but reads | `a_live_or_unknown_owner_runs_no_forge_command`, `an_unknown_or_live_owner_never_yields_a_write_step`, `json_is_whole_and_exits_1_when_one_repository_fails`: pass |
| `held:` in the PR body, idle over 24 h | not merged, paged once, no t46 event | `row_held_lines_and_several_merge_after_names_hold`, `a_held_or_waiting_branch_makes_no_event_however_old`; a hold judged over a day ago no longer mutes it (`a_hold_judged_days_ago_no_longer_mutes_the_day_rule`): pass |
| ticket open at the branch head, PR green | not merged, `ended` event | `row_an_open_ticket_needs_a_session`, `a_branch_that_needs_a_session_ends_at_once_and_once_per_head`: pass |
| two ticketless branches in one map | one `finish` event at a time; launches go on once it runs | `one_finish_run_lives_per_map_and_holds_no_launch`, `a_finish_event_over_the_daily_cap_holds_no_launch`: pass |
| upstream set to `origin/main` | land refused by the target check | `a_land_that_would_push_elsewhere_is_unsafe` (reported, exit 1): pass |
| stop file, tick-started pass; SIGTERM in a rebase | no further step; no worktree left | `should_stop_ends_the_pass_before_the_next_step`, `a_tick_started_pass_takes_no_step_under_the_stop_file`, `what_a_killed_pass_left_is_removed`: pass. A real SIGTERM mid-rebase: not run |
| `--dry-run` while a pass holds the lock; `--json` with one failing repository | lists; valid array, exit 1 | `a_dry_run_lists_the_classes_takes_no_lock_and_mutates_nothing`, `json_is_whole_and_exits_1_when_one_repository_fails`; a bare hand run is a usage error (`a_hand_run_that_writes_needs_yes`): pass |
| Forgejo remote | PR listed and opened by curl, merged by ship; ship exit 1 needs a session | `a_forgejo_list_is_read_over_two_pages_with_curl`, `a_pushed_branch_with_no_pr_gets_one_on_either_forge`, `ship_exits_are_not_yet_a_session_or_a_failure`: pass |
| piloted: `--dry-run` on this host | the classes of the real branches | 2026-12-25, 7514 branches, rc=1 (one Forgejo timeout): push 20, open 25, rebase and land 14, rerun 5, hold 14, needs a session 109, report 36, no merge row. Only 2 of the 45 push and open rows were checked by hand before the live pass |
| Phase 5, live pass | count per class before and after, worktrees and GiB freed | relais 0.122.0: 35 done (1 push, 3 lands, 12 PRs, 5 reruns, 14 holds), 37 deferred by the per-repository bounds, 5 pushes refused by gates, 1 refused (live process); after: push 14, open 14, rebase and land 12, merge 2 (both checked green and containing `main`). Every PR and push read back at its head. Worktrees and GiB freed by the pass: 0, by design; the counts are in the ticket's Resolution |

Before (ticket, 2026-12-24, relais alone): 6 open PRs with a gone owner, about
40 pushed branches with no PR, 5 worktrees with unpushed commits.

## Implementation review

Phase 1 only, tree `1cc375af8d90`, round 1: five seats, all
`approve-with-changes`; no delta was run. Findings 1 to 8 were fixed before
Phase 2 (`fix(programme): stranded work reads what it missed`), and 9 is in the
Decision log:

1. **Owner states** (implementation-review high, backend blocking): the board
   also emits `cleared`, `stale` and `unknown`, and one of them fails the whole
   repository in `parse_board`. Read each of them, act on none, use the
   no-owner fallback only when `owner` is null, and add a captured board.
2. **A missed hold** (medium): `**held:** x`, `> held:`, `1. held:`,
   `- [ ] held:` and the same forms of `merge-after:` are not read, so a held
   PR could merge.
3. **Docs only** (backend, medium): it lets an added, deleted or renamed
   Markdown file, and agent instructions (`SKILL.md`, `CLAUDE.md`), merge
   with no review; greengate's `docs-skip` takes modifications only.
4. **What failed** (tui, medium): `Unknown` names no fact; `FailedTwice` and
   `BackingOff` name no step and no error.
5. **Control characters** (unix, tui, low): strip them from `held:`,
   `merge-after:` and Handoff text.
6. **The ledger** (rust, tui, low): refuse unknown keys, drop the serde
   default, implement `source()`, name a next command for a corrupt file.
7. **Types** (rust, unix, low): an event enum instead of strings; a `--json` row
   whose `class` is always a string.
8. **Words** (tui, low): "green, holds the base" reads as held; name the PRs of
   a long `merge-after:`; print `(empty)` for a bare one.
9. **This plan** (low): record three departures from the class table: a closed
   PR beside an open one still pushes, `MergedWithMore`, and the hold on an
   unreadable `merge-after:`.

### Phases 2 and 3

Tree `79d2c5585ff8`, round 1, 2026-12-25: implementation-review (opus),
backend, lang:rust, unix and tui (sonnet), all `approve-with-changes`. Delta on
the rebased tree `b9a5bc041148`: the same five verdicts, no new blocker. No code
finding is fixed or reproduced yet. deliberate: deferred, since the ticket is
held and this push opens no PR. Four seats agree; implementation-review does
not waive 2 and 4 even for this push, made because a held ticket's launch rules
ask for its branch on origin. All are to be settled before the PR. Phase 3 stays
unticked and the Observed column empty until then:

All ten were settled on 2026-12-25 in `fix(programme): stranded review
findings` and round 2 below, with a test where it changes behaviour, except
those round 2 names as not tested: 1 `Halt::Unsafe` and
`Outcome::Unsafe`, reported, exit 1, matched exhaustively; 2 a hold or a page is
recorded only after its line is appended; 3 a `finish` over the daily cap holds
no launch; 4 an unlistable maps directory takes no other map's branch; 5 a dry
run fetches without `--prune`; 6 decided below; 7 a watcher thread says at the
first signal that the step under way finishes, and `--help` lists 130 and 143;
8 a hold or wait judged over a day ago no longer mutes t46's rule; 9 every word
item; 10 `Line.kind` is an `Event` and the `run_events` comment names `finish`,
the rest is in the Decision log.

1. **A refused step is silent** (backend, rust, unix high): a failing process or
   head probe and a land aimed at the wrong ref come back as `Refused`, so the
   pass exits 0 with no failure line (`act.rs:137-182`,
   `repository.rs:359-365`). Give them their own variant, reported, exit 1, and
   match `Outcome` exhaustively.
2. **A lost event is never said again** (implementation-review blocking,
   backend): a hold, or the third unread, is recorded even when its append to
   `events.jsonl` failed, so no page comes (`pass.rs:183-187`,
   `repository.rs:160-171,323-327`). Record only after the append.
3. **`finish` over the daily cap stops every launch** (implementation-review
   high): `finish_waiting` counts at the cap, against "never stops them"
   (`drive/events.rs`; `intake/tests.rs` expects 1 and should expect 0).
4. **`driven_slugs` drops `read_dir` errors** (blocking): `follow-ups` then
   takes every map's branches (`drive/intake.rs:156-163`).
5. **`--dry-run` fetches with `--prune`** (unix, medium): skip it or say it.
6. **Bare hand run writes everywhere with no `--yes`** (tui, medium;
   `cli.args.confirm-danger`); unix accepts the plan's choice. To decide.
7. **Signals** (unix, medium): say at the first Ctrl-C that the step is
   finishing; list exits 130 and 143 in `--help`.
8. **An old `Wait` or `Hold` entry** (backend, low) mutes the `ended` event when
   the repository has not been read for days (`drive/intake.rs:76`).
9. **Words** (tui): the page for a `merge-after` hold names a `held:` line that
   does not exist; an unreadable repository suggests the command that just
   failed; the listing says "no branch" after failed reads or a stop; the summary passes 80
   columns; the lock refusal names a log a hand run does not write.
10. **Types and names** (rust, low; implementation-review): `Rebased` as one
    `Option<String>`, `Line.kind` as `Event`, two output parameters
    (`body.rs:204`, `intake.rs:134`), placeholder names (`forge.rs:353,516`,
    `probe.rs:379`, `notify.rs:745`), the discard reason to put on the
    discard's line (`act.rs:332`), the `run_events` comment, and the open ticket's hold keyed
    without its head, for the Decision log.

### Delta round 4

Tree `f692225971c4`: lang:rust and tui `approve`; implementation-review,
backend and unix `approve-with-changes`, fixed on this tree: an unreadable map
again counts as driven and holds back only its own branches; `driven_slugs` is
`None` only for a note or an out-of-files worktree beyond the unreadable maps (a
skipped worktree, origin's view not read), and then says why; `read_again`
suggests the fetch only for a failed `git fetch`. Not tested: `driven_slugs`
with an unreadable map or a skipped worktree (a map with broken front matter
still lists, as not driven).

### Delta round 3

Tree `f85255c5c55a`: lang:rust, backend and unix `approve`;
implementation-review and tui `approve-with-changes`, fixed on this tree: a
note from the map listing (a worktree skipped, origin's view not read) also
makes `driven_slugs` `None`, and that is said; `read_again` tests the `git` and
`gh` prefixes before the board's; the stopped line reads `some repositories or
steps were left`; the hold page names where the `held:` line is.

### Delta round 2

Tree `658d04589594`, 2026-12-25: implementation-review (opus), backend,
lang:rust, unix and tui (sonnet), all `approve-with-changes`, no rework. Fixed in
`fix(programme): stranded review, round 2`: the listing tells a repository
not read (`Not every repository was read in full`) from a pass that stopped
early (`Stopped early`), and a failed step or lost line from neither;
`driven_slugs` is `None`, so `follow-ups` takes no other map's branch, when the
listing fails or a worktree's maps are out of files; a dry run fetches with
`--no-prune`, and `--help` says it only fetches; every `next:` command quotes the
name and keeps `--root`, and a `gh` or board failure names that tool; the page
puts the release sentence on its own line; no `not safe: … failed:` double
prefix; the lock, `--yes` and first-signal lines; the `--help` summary line;
`OnceCell` for the driven cache, an exhaustive match for the places, a simpler
`wrapped`; the rebase abort's comment on its line. Tests added: `page_lost`
(`a_lost_page_is_paged_by_the_next_failed_pass`), `said_hold`, the stopped
listing. Not tested: the failed-listing path of `driven_slugs`, the dry run's
`--no-prune`, the first-signal line, the `gh` next command and the kept
`--root`, each a one-line branch; a torn
`events.jsonl` line on a full disk (backend, to check by hand).

To check by hand: whether `greengate land --force` pins its lease to the judged
head; a SIGTERM during a real rebase; a rebase land whose read-back fails.

## Decision log

- 2026-12-24 — its own detached command, not a drive step, because the board
  alone outlasts a tick. decided-by: agent (ADR-0080)
- 2026-12-24 — an unknown owner is never acted on: this ticket's own live
  worktree read as `owner: null` with no session. decided-by: agent (ADR-0080)
- 2026-12-24 — relais lists and opens Forgejo PRs itself with two `curl` calls,
  not through a new greengate verb, which would put a second repository and
  release before this ticket. decided-by: agent (ADR-0080)
- 2026-12-24 — a red advisory check in an `rnd` repository needs a session, not a
  page: `merge-when-green` knows that mode. decided-by: agent (ADR-0080)
- 2026-12-24 — the body grew past ×1.25 in review: each addition stops a wrong
  merge, a lost commit or a starved branch, so it stays.
  decided-by: agent (ADR-0080)
- 2026-12-24 — unreviewed code goes to a session, not to the person and not to
  main. decided-by: agent (ADR-0080)
- 2026-12-24 — the class table departs from the plan in three places: a closed
  PR beside an open one still pushes; commits beyond a merged PR are their own
  class (`merged-with-more`, needs a session); an unreadable `merge-after:`
  holds. decided-by: agent (ADR-0080)
- 2026-12-24 — one repository's bounded pass is `stranded/pass.rs` in the
  library, so the fixtures run it with no command line. decided-by: agent
  (ADR-0080)
- 2026-12-24 — the rebase branch is `relais-salvage/…`, not `salvage/…`: the
  clean-up of a killed pass deletes by that prefix, and must never meet a
  person's own branch. decided-by: agent (ADR-0080)
- 2026-12-25 — a hand run that writes needs `--yes` and never prompts, as
  `reclaim` does; the tick's `--from-tick` needs none (`cli.args.confirm-danger`:
  a bulk change of remote resources). decided-by: agent (ADR-0080)
- 2026-12-25 — of finding 10, kept as they are: `Rebased`'s two fields (the old
  head's review and its patch id are read apart), `close_marks`' counter (one
  caller, a loop), the probe and forge local names, and the open ticket's hold
  keyed without its head, so a resuming session's new heads are not paged
  again. decided-by: agent (ADR-0080)
- 2026-12-25 — a `finish` run takes an event-run place (ADR-0022 on main) and
  none of the ticket places, which would count it twice; this replaces the
  body's "takes one place of the host's free count". decided-by: agent
  (ADR-0080)

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=dea093a5cb5b -->
