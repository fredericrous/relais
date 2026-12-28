+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the stranded pass finishes one PR per repository at a time, under the shared merge line, and skips a PR another open PR contains.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/cedar-scroll-the-stranded-pass-stops-rebasing-green-prs-it-ne.md

Cause confirmed from `events.jsonl`: the pass sorted by oldest head and a rebase made the head newest, so it went round the PRs (homelab: 122 pushes for 5 merges).

Rule: `stranded.json` keeps the PR in flight per repository. It is judged first and stays in flight while `Behind`, `Ready`, `CancelledChecks` or (within 2 h) waiting for checks; every other `Behind` or `Ready` branch waits. A rebase takes the merge turn (`refs/merge-turn/<base>`, `merge_turn.py`, the line `greengate ship` uses), so no second line was built. `ship` exits 75 and 12 `behind` keep the PR in flight.

Why the others lost: "rebase nothing while another PR has a round" starves the pass, since sessions' PRs keep rounds going all day on homelab; "only skip contained PRs" removes one cause, not the rotation; ordering alone has no memory of a PR waiting in line.

A PR whose changes another open PR already contains (same target, not a draft, no `held:`, not a fork, no `merge-after:` cycle) is class `Contained(<n>)`: listed, step `Wait`, never rebased, rerun or sent to a model; once the other merges it reads `InBase`. The pass never closes it (ADR-0023).

Test: three green PRs behind a moving base give 3 merges and 3 rebases in at most 7 passes. Full workspace suite: all pass except five signal and timing tests (ctrl-c, SIGINT and interrupt tests in `it`, `programme_clear`, `programme_relaunch`) that failed under load and passed alone; `make plugin` 652 pass. After release, check homelab pushes per merge in `events.jsonl` (expected at most 2).
