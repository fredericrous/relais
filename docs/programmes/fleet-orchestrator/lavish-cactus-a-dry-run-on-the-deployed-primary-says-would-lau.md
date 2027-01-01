+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a dry run on the deployed primary says would launch for an ended hold

## Question

Filed from the answer of [mighty-elder](mighty-elder-a-drive-dry-run-says-held-on-the-primary-for-a-t.md) (greenlift PR #1875, merged as
639ec7c574). Its test uses the in-memory primary; no real
`programme drive --dry-run` was run against the deployed one, because the
public binary has no primary client. Check that a dry run there says what the
real pass does for a ticket whose ended session still holds it.

## Look at

- mighty-elder's Resolution and `Pass::read_launches` in
  `crates/greenlift/src/cli/programme/drive/read.rs`.
- [sparse-daisy](sparse-daisy-a-takeover-whose-session-dies-at-once-on-the-pri.md)'s
  Resolution, for the private build and the probe rows on the deployed primary.

## Answer looks like

A Resolution that records one dry run on the deployed primary that prints
`salvage <ticket>` and `would launch <ticket>`, not `held on the primary`, with
the lease row unchanged afterwards, and the real pass then starting the ticket.
Use probe rows and prune them afterwards. Never pass `--steal`. If the primary
cannot be reached, say so and hold.
