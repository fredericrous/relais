+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the dry run salvage test asserts the claim of t1

## Question

Filed from the answer of [mighty-elder](mighty-elder-a-drive-dry-run-says-held-on-the-primary-for-a-t.md) (greenlift PR #1875, merged as
639ec7c574), a low review finding.
`a_dry_run_starts_a_salvaged_ticket_whose_ended_session_holds_it` checks that
the claim file of `s1` remains with `assert!(!claims.is_empty())`, which any
ticket's claim would satisfy. Make it name `t1`.

## Look at

- The end of that test in
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`.

## Answer looks like

The test asserts that the claims hold `t1` (`claims.contains_key("t1")` or the
equivalent), and passes.

## Resolution

gist: the dry-run salvage test now asserts `claims.contains_key("t1")`, so only t1's claim satisfies it.

The test passes (`cargo test -p greenlift --bins a_dry_run_starts_a_salvaged_ticket`). Leftovers: none.
