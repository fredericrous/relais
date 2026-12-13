# Full reviews: The fold writes a drift line

## Round 1 (sonnet)

- backend: approve-with-changes (17k, 22 s). high: pause lands only on the fold PR's merge; medium: fail-open on a missing line (drift_missing), append/flag order; low: verification rows, code-review reasons (rejected: every proposed profile is listed), read cost.
- lang:rust: approve-with-changes (24k, 31 s). high: 8th `brief` parameter trips clippy (Said struct); high: pause written by the model is never checked (hold); medium: read_drift placement and write order; medium: parser table; low: split phases.
- unix: approve-with-changes (16k, 19 s). high: event needs `at` for `page_of`; medium: write order; medium: model text sanitised to one line; low: case-insensitive parser, stderr line, pause gap.
- tui: approve-with-changes (16k, 18 s). high: page text with `until` and resume; medium: digest apart from held; medium: truncation; low: identity and stale tests.

## Round 2 (sonnet)

- backend: approve-with-changes, then approve on the final body (hold release applied; merge-phases rejected: one PR already). Carried: a Verification row for settle and dry run.
- lang:rust: approve-with-changes, then approve. Carried: a test that removing the pause leaves the map running; same-day page identity absorbs the null-`until` variant.
- unix: approve-with-changes, then approve. Carried: none.
- tui: approve-with-changes, then approve. Carried into implementation: page line cut at 160 with `...`; digest line carries ` - <line>` cut at 80; hold stderr wording names the release steps; `drift_missing` in its own digest section; dry run says the drift check was skipped.
