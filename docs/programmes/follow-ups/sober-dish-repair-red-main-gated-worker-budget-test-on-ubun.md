+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# repair red main: gated worker budget test on ubuntu

## Question

Filed by the fold of relais-modularise
[direct-ibis](../relais-modularise/direct-ibis-dotfiles-settings-template-picks-relais-or-green.md)
from its leftovers, together with its inbox line:

> 2026-12-29 f00c8d1f red main since 7c497ec: test-ubuntu-latest:4cb4ba8b…:tests::budgets::a_work_stop_counts_a_gated_workers_time_under_workers

`main`'s CI has failed since 7c497ec (the merge of #1590) on the ubuntu test job,
in `tests::budgets::a_work_stop_counts_a_gated_workers_time_under_workers`.
Find whether it fails every time or is timing-flaky (compare
[f263](f263-flaky-base-setup-total-cut.md), a flaky budgets test of the same
runner), and repair it with a regression loop that goes red first.

## Look at

- The failing CI run for 7c497ec on `greenharness/greenlift`, and the run for
  2bad192 (#1591), the next merge.
- The runner's `tests::budgets` module.

## Answer looks like

- The test passes on ubuntu on repeated runs, and `main` is green.
