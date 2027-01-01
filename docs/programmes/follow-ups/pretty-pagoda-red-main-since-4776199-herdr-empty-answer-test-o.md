+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# red main since 4776199: herdr empty-answer test on macos-15-intel

## Question

greenlift main's test status has been red since 4776199 on `test-macos-15-intel`: `programme::herdr::tests::an_empty_answer_with_exit_zero_is_success` fails. Inbox line (filed by the fold of dusty-saddle, greenlift PR #1924, whose session saw it at merge time):

> 2027-01-01 e3c94a50 red main since 4776199: test-macos-15-intel:a994df80…e::programme::herdr::tests::an_empty_answer_with_exit_zero_is_success

## Look at
- The `test-macos-15-intel` job log on main at and after 4776199.
- greenlift `crates/greenlift/src/cli/programme/herdr` tests: `an_empty_answer_with_exit_zero_is_success`.

## Answer looks like
The cause is named (a flake with its reproduction, or a real failure), the test is fixed or made deterministic, and the job is green on main.
