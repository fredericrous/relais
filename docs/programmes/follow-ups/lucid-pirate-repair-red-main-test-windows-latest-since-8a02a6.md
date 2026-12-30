+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main: test (windows-latest) since 8a02a6734

## Question

Main CI of relais has been red since 8a02a6734 (merge of PR #1688). The red job is
`test (windows-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52697158653

Since sha: `8a02a6734fbd86101457dd17931d20a7ce30361b`.

## Look at

- The failing run's `test (windows-latest)` job log (run 52697158653): the first failing test and its assertion.
- The diff of 8a02a6734 against its parent, for the code the failing test exercises.
- Whether the failure reproduces on Windows at origin/main; fix the cause, do not skip the test.

## Answer looks like

- Main is green again: `test (windows-latest)` passes on a main push after the fix lands.
- The fix is a PR that names this ticket, merged on green CI.

## Resolution

gist: three cache tests expected a unix path separator; #1690 had already fixed them.

The Windows failure in run 52697158653 was three tests of
`programme::stranded::pulls_cache`, added by #1688:
`a_corrupt_file_is_named_and_every_page_read`,
`a_count_the_server_does_not_hold_reads_every_page_and_replaces_the_file` and
`another_versions_file_is_named_and_every_page_read`. Their helper joined
`git.example.org/acme/widget.json` as one string, so the expected note kept `/`
where Windows prints `\`. The production code was right.

#1690 (9a69f89718) joins each part. It merged at 07:14:47Z on 2026-12-30, before
this ticket was worked, so this ticket changes no code.

`test (windows-latest)` reads `conclusion: success` on the main pushes since:

- d2de1ebd99 (the #1690 merge), run 52701302957, whose whole run is `success`;
- 79ce6b4ac0, run 52702607945;
- df238cb67d, run 52703076394.
