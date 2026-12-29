+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: test (windows-latest) since 512088582

## Question

Main has been red since 512088582 (5120885826af305f9fc914a2467d85d22c94f105,
merge of PR #1614). The red jobs on the failing CI run are `lint (fmt, clippy
-D warnings)`, `test (ubuntu-latest)` and `test (windows-latest)`. This ticket
owns `test (windows-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52532767583 (CI,
conclusion `failure`). The windows job is
https://github.com/greenharness/greenlift/actions/runs/52532767583/job/162530502020.
Why does `test (windows-latest)` fail at that commit, and what turns main green?

## Look at

- `gh run view 52532767583 --repo greenharness/greenlift --log-failed` for the
  `test (windows-latest)` job: the test name, the assertion or panic, and the
  file and line.
- The diff of 5120885826 (PR #1614) against its parent, for what first reached
  the Windows test.
- `lint` and `test (ubuntu-latest)` in the same run are separate failures. If
  they are still red on main, file their own tickets and do not fold them in
  here.

## Answer looks like

A PR that makes `test (windows-latest)` pass on main, with the cause named from
the failed-job log. The job `conclusion` is read from the run, not from
`--exit-status`. If the job is a flake, its own ticket is filed.

## Resolution

gist: duplicate of long-dome; the origins-line Windows failure since 512088582 is fixed by PR #1625.

Closed by the fold of long-dome (PR #1625, merge 550c36642a), whose session
found the same failure (`the_origins_line_names_both_groups_capped_and_reads_a_timed_out_one`,
`crates/greenlift/src/cli/programme/drive/reads.rs:274`) and fixed the test;
`test (windows-latest)` concluded `success` on push run 52553037981. The lint
and Ubuntu failures of that run are sunny-hazel and super-window.

## Resolution

gist: already fixed on main by 60c20364bc; Windows passes on af86cbdb35, no code change.

At 512088582 the Windows job failed one test,
`cli::programme::drive::reads::tests::the_origins_line_names_both_groups_capped_and_reads_a_timed_out_one`
(panic at `reads.rs:274`, the origins line path had the wrong separator on
Windows). 94756d2f63 and 60c20364bc ("pin the origins line path per OS",
PR #1625) fixed it. CI run 52556639241 on af86cbdb35: `test (windows-latest)`
completed with conclusion `success`, read from the run's jobs.
`lint (fmt, clippy -D warnings)` is still `failure` on that run; it has its own
repair ticket and is not folded in here. `test (ubuntu-latest)` passed.
