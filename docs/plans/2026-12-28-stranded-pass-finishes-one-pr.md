---
status: done
branch: prog/follow-ups/cedar-scroll-the-stranded-pass-stops-rebasing-green-prs-it-ne
repos: [relais]
adrs: [ADR-0023]
ticket: relais:follow-ups/cedar-scroll-the-stranded-pass-stops-rebasing-green-prs-it-ne
plan-id: p-01MAYV2VRKT1ZD24SW23HCNX1A
---
# Stranded pass finishes one PR

## Review panel

👉 **Decide:** none — approve if one stranded PR at a time per repository, in the shared merge turn, is the bet.
📍 relais · 3 phases · 1 merge candidate · next: Phase 1: write turn.rs and the one-PR rule. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Changed by review:** the PR in flight is stored before its step; any lost or blocked PR frees the place; no deadlock with `merge-after:`.
**Verdicts:** 3 approve, lang:rust approve-with-changes (applied), codex too; 2 carried; words 1463 → 1905 (×1.30).
📄 Full reviews: [reviews](2026-12-28-stranded-pass-finishes-one-pr.reviews.md)

## Picture

```
 today: oldest head first       after: one PR from rebase to merge
 ------------------------       ----------------------------------
 pass 1  rebase A               pass 1  take the turn for A, rebase A
 pass 2  rebase B               pass 2  A's checks run: renew the turn
 pass 3  rebase C               pass 3  A is green: merge A, then take
 pass 4  A green but behind:            the turn for B, rebase B
         rebase A again         pass 4  B's checks run: renew the turn
 ...     nothing merges         ...     one rebase, one merge each
```

A rebase makes a head the newest, so sorting by age sends the pass to another PR
each time. The pass now remembers the PR it is finishing and stays with it.

## Goal

A repository with several green stranded PRs gets them merged one after the other,
with about one rebase each. Today the pass rebases them in rotation: on homelab, 122
pushes for 5 merges in `events.jsonl`. The rotation is visible there: from 2026-12-27T17:44
to 2026-12-28T10:57 the pushes go #2520, #2277, #2528, (#2620), #2524 and round again,
and #2277 merged only once it was the last one left.

## Non-goals

- A second merge line. `refs/merge-turn/<base>` and `merge_turn.py` (skills v0.41.0) are
  the line; `greengate ship` (6.28.0) already takes and leaves its turn there.
- `sacred-flask` and `casual-mink`: branches whose work already landed.
- Closing a PR that another one contains: the pass never closes a PR (ADR-0023).
- A cap on the rebases of the one PR in flight when mergers outside the line keep
  moving the base. Every known merger takes a turn now, and `pearly-buckle` in homelab
  recounts it on 2027-01-05.

## Code review

- relais: backend, lang:rust, unix (tui left out: one new listing word)

## Behaviour

**One PR in flight per repository.** `stranded.json` keeps, per repository, the number of the
PR the pass is finishing (`in_flight`, absent when none).

- The PR in flight is judged first. It stays in flight while its class is `Behind`, `Ready`,
  `CancelledChecks`, or, on a head first seen under 2 h ago (the line's own limit on holding a
  turn), `Waiting(Checks)` or `Unknown` (GitHub answers `UNKNOWN` for a while after a push).
- In any other class, when its step was refused or failed, or when no probed branch carries its
  number (merged, closed, branch gone, owner live), it stops being in flight: the pass
  leaves the line for it and goes on to the next PR in the same pass. A failed rebase has used the
  pass's one land, so then the next PR is rebased on the following pass.
- With no PR in flight, `Ready` branches come first (they need no rebase), then the oldest
  head. The first one whose rebase or merge is done, or is waiting for its turn, becomes the
  one in flight. A refused, unsafe or failed step does not, so the next PR gets its chance.
- `in_flight` is stored before `take` and the step, and cleared, with a `leave`, if that step is refused,
  unsafe, failed, wants a session (a rebase conflict, `ship` 1 or another 12) or is `NotYet` (`ship` 10 and 11).
  `merge`'s "behind the base" becomes `Halt::Queued`, so it keeps the PR. A pass killed during a land comes back to the same PR.
- While one PR is in flight, every other `Behind` or `Ready` branch waits, listed as "left for a
  later pass: finishing #<n>". Push, PR open and rerun of other branches go on as today.
- The row of the PR in flight says what a pass that did nothing waits for: the script's or `ship`'s
  own line, in the listing and in `--json`. This is a new `Halt::Queued` and `Outcome::Queued`, apart
  from the silent `NotYet`; it takes no place of the pass.
- After a merge nothing is in flight, so the next `Behind` PR is rebased in the same pass.
- A pass ended by the stop file or a signal keeps the PR in flight. A dry run reads
  `in_flight`, writes nothing and never calls the script.

**The turn.** New module `stranded/turn.rs`, the same contract as `ship`: the script is
`git config greengate.ship.merge-turn` (a path, or `off`), else
`~/.claude/skills/merge-when-green/merge_turn.py`; with no script, `off`, or no
`refs/merge-turn/<base>` on origin there is no line, and the pass never creates one.
It runs in the main checkout, where `ship` runs too, so both are the same owner:
`python3 <script> take|leave --repo <dir> --base <base> --pr <n>`, with `--wait 0` for `take`, under
a 90 s limit (the script's own is 60 s). Running past it or failing to start counts as a line that cannot be read.

| When | Call | Then |
|---|---|---|
| before a rebase | `take` | held or no line: rebase. Waiting (75): no rebase, the PR is in flight and asks again next pass. Another worktree's place (10): refused |
| after the rebase landed | `take` | renews the place: a land can last 20 min of its 30 |
| the PR in flight waits for checks | `take` | renews; a lost turn only means `ship` waits for it |
| merge | none: `ship` takes it and leaves it | exit 75: stays in flight |
| the PR stops being in flight | `leave` | best effort, a place expires within 30 min |

A line that cannot be read (any other exit) does not stop the pass: as `ship` does, it goes on
without the line, and reports `the merge line cannot be read: <why>` on stderr, with the
script's own `next:` command, else `git -C <dir> ls-remote origin refs/merge-turn/<base>`. As with a
failed sweep, the pass exits 1.
The one-PR rule holds without a line.

**`ship` exits.** 75 and 12 with status `behind` keep the PR in flight with no failure counted
(today 75 counts as a failure and `behind` asks for a session). 10 and 11 record nothing, as
today, and let the next PR go: a PR the forge blocks must not hold the others.

**A PR that another open PR contains** is class `Contained(<n>)`, listed as "all its changes are in
open PR #<n>", step `Wait`. It is contained when merging its head into the other head gives the
other head's own tree (`git merge-tree`, the test `in_base` uses). The other PR must be open, not a
draft, without a `held:` line or a `merge-after:` not known to be merged (it may name the contained
PR, and each would wait for the other), not from a fork, and target the default branch, so a PR stacked on this one does not count.
When two PRs contain each other, the lower number goes on. A head that git cannot read (a PR opened
since the fetch) contains nothing in that pass: the rule saves a CI round and guards nothing. The rule comes first among those of
an open PR with nothing to wait for, so a contained PR gets no rebase, rerun or model run. There is no time limit:
the containing PR is judged by the same pass. Once it merges, the contained PR reads `InBase` and is
reported; if it closes, the contained PR goes on.

**Compatibility.** An older binary cannot read a `stranded.json` that holds `in_flight` or `contained`
and prints its existing `mv` line; the new one reads the old file, and leaves the key out when nothing is in flight. Only a downgrade meets this.

### Why the other options lost

- *Rebase nothing while another PR has a round in progress*: sessions' PRs keep rounds going all
  day on homelab, so the pass would starve. The merge line orders the pass against them.
- *Only skip contained PRs*: it removes one cause in the count, not the rotation.
- *Order alone (newest rebase first)*: no memory of a PR waiting in line, and no place to renew.

## Phases

- [x] Phase 1 — the turn and the one-PR rule:
  `crates/greenlift-programme/src/programme/stranded/turn.rs`,
  `crates/greenlift-programme/src/programme/stranded/pass.rs`,
  `crates/greenlift-programme/src/programme/stranded/pass/tests.rs`,
  `crates/greenlift-programme/src/programme/stranded/act.rs`,
  `crates/greenlift-programme/src/programme/stranded/ledger.rs`,
  `crates/greenlift/src/cli/programme/stranded/repository.rs`,
  `crates/greenlift/src/cli/programme/stranded/listing.rs`
- [x] Phase 2 — the contained class:
  `crates/greenlift-programme/src/programme/stranded.rs`,
  `crates/greenlift-programme/src/programme/stranded/tests.rs`,
  `crates/greenlift-programme/src/programme/stranded/probe.rs`,
  `crates/greenlift-programme/src/programme/stranded/probe/tests.rs`,
  `crates/greenlift-programme/src/programme/stranded/forge.rs`,
  `crates/greenlift/src/cli/programme/stranded/listing.rs`
- [x] Phase 3 — words: `claude-plugin/skills/programme/SKILL.md`, `features/work-programme-tickets.md`,
  `changes/stranded-pass-finishes-one-pr.md`, and the Resolution in
  `docs/programmes/follow-ups/cedar-scroll-the-stranded-pass-stops-rebasing-green-prs-it-ne.md`

## Stock option

Used: the merge line (`merge_turn.py`) and `greengate ship`, both as they are. A forge merge
queue does not serve homelab (Forgejo has none), and `gh pr merge --auto` is refused here.

## Verification

Real git origin and clones; the forge, `greengate` and the turn script are stubs that record calls.

| Input | Expected |
|---|---|
| three green reviewed PRs behind the base; a stub `ship` really merges into `main`, and rebased heads turn green one pass later; passes until quiet | 3 merges, exactly 3 rebases, in at most 7 passes. On today's code the same test fails |
| the same, and `main` also moves once while the first is in flight | the first is rebased twice, the other two once |
| the PR in flight turns red, or no probed branch carries it any more | `leave` for it, and the next PR is rebased in the same pass |
| the PR in flight reads `Unknown` for one pass | nothing else is rebased |
| a first rebase whose land fails | `leave`, nothing in flight |
| a land in progress | the stored ledger already names the PR |
| the PR in flight waits for checks for over 2 h | it leaves, the next is taken |
| the PR in flight waits for checks, another is `Ready` | the other is `Deferred`, one `take` renews the place |
| `take` exits 75, then 0 on the next pass | no rebase, then one, of the same PR |
| `take` exits 10 | refused; the next PR is tried |
| `take` exits 1, or hangs past its limit | rebased without a turn; the report gives the reason and the next command |
| no ref on origin, `off`, no script | the script is never run |
| `ship` exits 75, and 12 `behind` | no failure recorded, still in flight, the row says why |
| `ship` exits 11 on a blocked PR | the next PR gets its chance in the same pass, and the ledger no longer names the blocked one |
| `ship` exits 1, or the rebase conflicts | `leave`, nothing left in flight for that PR |
| the base moves between the probe and the merge | still in flight, rebased on the next pass |
| a PR whose files another open PR to `main` also holds | `Contained`, no rebase; after that PR merges, `InBase` |
| the containing PR is a draft, held, a fork's, or stacked on this one's branch | not contained |
| the containing PR says `merge-after:` the contained one | not contained: it merges first |
| two PRs with the same patch | only the higher number is contained |
| a dry run with a PR in flight | no script call, no write |
| an old `stranded.json` | reads, nothing in flight |

By hand, before the push: `greenlift programme stranded --dry-run --json` built from this tree over the real
repositories lists every row and changes nothing. After the release: homelab's pushes per merge in
`events.jsonl`, expected at most 2 (122 for 5 today).

## Observed

2026-12-28, on the committed tree:

- `cargo test -p greenlift-programme stranded`: 116 passed. The three-PR test gives 3 merges and 3 rebases,
  and every row of the table above has a test. Command-line tests of the pass: 11 passed.
- `greenlift programme stranded --dry-run --json --root ~/Developer/Perso --repo homelab`: exit 0, no
  branch unread, and no green PR waiting today, so nothing `Behind`, `Ready` or `Contained` to show.
- The same over every repository: 14 min 40 s, exit 1 on one Forgejo timeout (`curl` 28 on the pull request
  list, which the installed pass also met on 2026-12-27). Sampled children were `git cherry`, one per branch.
- 2026-12-28, after the rebase on main: `cargo test --workspace --no-fail-fast` passed except five signal and timing tests (`programme_cli::a_ctrl_c_during_the_fetch…`, `programme_ids::a_signal_after_the_reservation…`, `programme_file_inbox::a_sigint_stops_a_hung_gh…`, `programme_relaunch::an_interrupt_during_the_wait…`, `programme_clear::a_signal_stops_the_waiting_only…`) that failed under load and passed alone; `make plugin`: 652 pass.

## Decision log

- 2026-12-28: a wait of 3 h for the turn or the merge counts as a failed step (`queued_since` in the ledger),
  because `ship` 75 no longer does and nothing else would end it (code review, backend).
- 2026-12-28: under the disk floor a `Behind` PR gives up being in flight, so a `Ready` one can merge.

## Implementation review

- Round 1: implementation-review, backend, lang:rust and unix all approve-with-changes (179k, 84k, 76k, 82k tokens).
- Fixed: the output parameter, the wildcard on `Class`, unbounded waits, the disk floor, a busy `leave`, the module doc, names, words.
- Delta: lang:rust and unix approve; the two others approve-with-changes. Fixed: another branch's step restarted the 3 h wait.
  Confirming delta (`b12cd185f19c`): the two others approve-with-changes, every earlier finding resolved.
- Fixed after round 2 (code reviews): tests for the `queued_since` reset and a foreign place on renewal; the turn call limit 90 s, over the script's 60 s; the `--help` exit text; the release note's JSON additions.
- **Carried** (low, filed as follow-ups): `in_flight` and `queued_since` as one `Option<InFlight>` (lang:rust, medium); `turn::leave` returning `Result`; narrower `turn` visibility; one `Branch::pr_number`; Ctrl-C between `take` and the rebase still starts the rebase (unix).
- deliberate: a pause of the passes counts in the 3 h (backend, low): one failed step backs off an hour, no more.
- deliberate: no event when a PR stops being in flight; its own row already says red, held or failed (backend #3).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=18aa1f0c5755 -->
