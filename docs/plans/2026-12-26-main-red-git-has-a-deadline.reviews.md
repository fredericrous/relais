# Full reviews: the main-red check's git has a deadline

## Round 1 (body c03969e4509d), all approve-with-changes

- backend (56k, 61 s): 1 high, exit 128 or a failed `git show` still files a
  duplicate; 2 high, the warning rule contradicts the end-to-end check; 3 medium,
  late verdict reads spend the budget unnamed; 4 medium, four behaviours untested.
- lang:rust (69k, 125 s): 1 high, no test fails when a timeout maps to `None`;
  2 medium, `symbolic-ref` falls back to `main` on any failure; 3 medium, the
  warning rule; 4 low, the summary word is not always printed.
- tui (53k, 45 s): 1 high, "repair repair not filed"; 2 medium, the error names no
  command and may span lines; 3 medium, the warning rule.
- unix (47k, 37 s): 1 high, exit statuses; 2 medium, SIGKILL, not SIGTERM;
  3 medium, a signal during the guard is unspecified.

All accepted.

## Round 2 (body ad2770048bff)

unix approve (27k, 25 s); backend (53k, 55 s), lang:rust (44k, 44 s), tui (27k,
27 s) approve-with-changes. Carried into implementation:

- backend 1: a test where only `git show` fails, exit 128.
- backend 2: the interrupted test also asserts no event and no `main_ci_unread`.
- lang:rust 1: tests for no `origin` and for an unset `origin/HEAD`.
- lang:rust 2: a test that the error is one line naming the command.
- tui 1: a budget cut's error names the command too.

## Codex (high effort), approve-with-changes, carried

- 1 medium: test a plain timeout with budget left, then the reuse of an existing
  repair on the next pass.
- 2 low: `gh pr list`'s output drain can outlive its 10 s when a descendant keeps
  the pipe; recorded as a leftover with its failure read as "no open PR".
