+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main test ubuntu-latest since 1bbb9fab1

## Question

Main has been red since 1bbb9fab12bbb70e0ebb557d93b9fd6a6eadfb41 (merge of PR
#1486). The red job is `test (ubuntu-latest)`. Failing run on main:
https://github.com/greenharness/greenlift/actions/runs/51987675408 (CI,
conclusion `failure`, head b314dc1d43a4bbb8fd2d57e5307dfb31c594fb1f); the failed
job is https://github.com/greenharness/greenlift/actions/runs/51987675408/job/160738589761.
The run on 1bbb9fab1 itself (run 51984856258) was `cancelled`, so the first
red result on this line is the later run. Why does `test (ubuntu-latest)` fail,
and what turns main green?

## Look at

- `gh run view 51987675408 --repo greenharness/greenlift --log-failed` for the
  failed job: the test name and the panic or assertion.
- The diff of 1bbb9fab1 (PR #1486) against its parent, and the later merges
  b460dc5d14 (PR #1484) and b314dc1d43 (PR #1487), for what first reached the
  Ubuntu test job, and whether it is a flake.

## Answer looks like

A PR that makes `test (ubuntu-latest)` pass on main, with the cause named from
the failed-job log. The job `conclusion` is read from the run, not from
`--exit-status`. If the failure is a flake, its own ticket is filed.

## Resolution

gist: the red run was the released-parked-ticket flake; PR #1508 fixed it and `test (ubuntu-latest)` passes on main

The failed job of run 51987675408 (job 160738589761) has one failing test,
`a_released_parked_ticket_starts_on_its_due_date_not_before`, at
`crates/greenlift/tests/programme_drive.rs:1641`:
`assertion failed: store_of(&state_dir)["released"]["t1"].is_i64()`.

It is a flake, not a change in this line of merges. The three merges named
above (#1486, #1484, #1487) change one Markdown file each. The flake already
had its own ticket,
[hushy-mural](hushy-mural-the-released-parked-ticket-due-test-is-flaky.md),
which records earlier failures from 2026-12-25 on.

The cause and the fix are in
[the release-second plan](../../plans/2026-12-26-release-second-keeps-release.md):
launches and releases are dated in whole seconds, so a release made in the
second the held launch started was dropped.
[PR #1508](https://github.com/greenharness/greenlift/pull/1508) keeps it, and
merged as 11aab830a4. This ticket adds no code.

Job conclusions read from the runs: `test (ubuntu-latest)` is `success` on
11aab830a (run 52029633213, job 160872859768) and on 29383a736a (run
52030301703, job 160875169770).
