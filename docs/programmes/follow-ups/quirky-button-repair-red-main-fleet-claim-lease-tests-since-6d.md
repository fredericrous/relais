+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: fleet_claim lease tests since 6d0abbf1e

## Question

On main since 6d0abbf1e (PR #1634, jade-grouse "a lapsed lease is taken over"),
four tests in `crates/greenlift/tests/fleet_claim.rs` fail on Ubuntu and
Windows on every main push run (52565304511, 52568643513, 52569564567); on
073723dcd and 63d7d3d99 the Ubuntu job did not fail. The tests:
`a_claim_on_a_row_another_node_ran_is_given_back_and_names_it` (line 366,
`named`), `a_give_back_of_a_lapsed_hold_is_not_held_and_changes_nothing`
(line 794), `a_hold_claimed_again_under_the_give_back_is_an_error` (line 833)
and `a_session_that_ended_unfolded_is_not_started_by_the_peer` (line 424).
What turns them green: the test or the product, per the logs?

## Look at

- `gh run view 52569564567 --repo greenharness/greenlift --log-failed`.
- PR #1634's change to the lease takeover and the four tests' setup.

## Answer looks like

A PR that makes `test (ubuntu-latest)` and `test (windows-latest)` pass on
main, the conclusion read from the push-to-main run, with the cause named.

Filed by the fold of super-window (PR #1638).

