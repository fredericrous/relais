+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
lane = "factory"
+++
# The stranded pass stops rebasing green PRs it never merges

## Question

How should the stranded pass finish several green PRs of one repository when
each merge puts the others behind their base? Today it rebases them in turn,
and on homelab almost none of those rebases leads to a merge.

`events.jsonl` counts it. In the 7 days to 2026-12-28 the pass pushed homelab
branches 115 times and merged 4. In the 13 hours from 2026-12-27T20:20Z to
2026-12-28T09:46Z it pushed 32 times and merged nothing: #2277 and #2520 seven
times each, #2524 and #2528 six, #2620 five, #2525 once. Each push starts a CI
round of about 48 checks, on a pool that runs 3 standard jobs at a time.

The likely cause, from reading the code: `pass.rs` sorts the branches by
`Reverse(head_age_secs)`, oldest head first, and allows one land a pass
(`MAX_LANDS`). A rebase makes a head the newest, so the pass takes another PR
next. By the time it is back at the first one, `main` has moved and that PR's
green round is worth nothing. Confirm this before changing it.

The pass also cannot see that a PR is superseded. #2520, #2524, #2528 and #2620
had all their changes in the open batch PR #2625 from the morning of 2026-12-28,
and the pass still rebased all four after that. On 2026-12-28 at 11:00 CET
the queued jobs of #2520 and #2524 stood ahead of #2635, a PR a live session
was waiting for.

Decide the rule and build it. Options to weigh:

- finish one PR of a repository at a time: keep the same PR from its rebase to
  its merge, and rebase no other one while it is in flight;
- rebase nothing while another PR of the repository has a round in progress;
- skip a PR whose changes are all contained in another open PR.

The rule must fit the answer of homelab's `nice-pearl` ticket (how a green PR
lands while `main` keeps moving), which is adding a merge turn to
`merge-when-green` and to `greengate ship`. Use that turn if it has landed, and
do not build a second one.

## Look at

- `crates/greenlift-programme/src/programme/stranded/pass.rs`: `MAX_LANDS`,
  `MAX_MERGES` and the `sort_by_key` on `head_age_secs`.
- `crates/greenlift-programme/src/programme/stranded.rs`: `Class::Behind` to
  `Step::RebaseAndLand`, `Class::Ready` to `Step::Merge`.
- `~/.local/state/relais/orchestrator/events.jsonl`, kinds `stranded_pushed`
  and `stranded_merged`.
- homelab `docs/programmes/follow-ups/nice-pearl-a-small-pr-starves-while-main-keeps-moving.md`
  and its plan.
- `sacred-flask` and `casual-mink` in this map: the same pass re-finishing work
  that already landed or was refiled. They are other cases, not this one.
- Before-count: 115 homelab `stranded_pushed` for 4 `stranded_merged` (7 days to 2026-12-28)

## Answer looks like

The rule chosen, `decided-by: agent`, with why the others lost, and a test with
three green PRs behind a base that moves after each merge: each PR gets merged,
and the number of rebases does not grow with every pass. The Resolution says
how the pass treats a PR that another open PR already contains.

## Handoff

2026-12-28, Phases 1 and 2 of the plan are committed; the relais run did not end accepted.

- **Plan:** `docs/plans/2026-12-28-stranded-pass-finishes-one-pr.md`, reviewed (body `18aa1f0c5755`).
- **Cause confirmed** from `events.jsonl`: homelab's pushes go round #2520, #2277, #2528, #2524
  (122 pushes for 5 merges), and #2277 merged only once it was the last one left.
- **Run** `run-663b51a3f4717-164e3` ended `budget_exhausted`. Attempt 1 failed one test,
  `closing_the_terminal_ends_the_viewer_within_a_second`
  (`crates/greenlift/tests/programme_graph_tty.rs`), a 1 s limit in code this change does not touch.
  Attempt 2 ran out of its 60 min in the last check, the plugin tests, with every earlier check passed.
- **On top of the candidate:** `containing` asks git about open PRs only (it asked about every PR
  ever made), and `turn` no longer depends on `act` (the child-cycles gate refused the cycle).
- **Observed:** 111 stranded tests of `greenlift-programme` pass, the three-PR one with 3 merges and
  3 rebases, and every pre-commit check but the test suite, which this mode skips. Not run on this
  tree: the full suite, the plugin tests, the plan's `--dry-run --json` by hand.
- **Next:** a `verify` run or the full suite on this tree; Phase 3 (the pass's line in
  `claude-plugin/skills/programme/SKILL.md`, a `changes/` fragment, the Resolution and
  `status = "closed"` here); the dry run; the implementation review with backend, lang:rust and unix;
  the pull request.
