# Full reviews: the notional budget follows the subscription windows

Plan: [2026-12-09-budget-follows-subscription-windows.md](2026-12-09-budget-follows-subscription-windows.md).
Seats on sonnet; Codex at high effort.

## Round 1 (body a087db07b7b9)

- **backend**, approve-with-changes (21k, 30 s). 1 high Verification has no
  input → expected cases: accepted. 2 medium atomic write and `start`
  re-read: accepted. 3 medium rollback drops `days`, 8 days: accepted.
  4 low sizing on all sessions: rejected, the 5-hour size was re-derived
  from the 429 onsets. 5 low print the last page time: rejected, tui 5
  covers it.
- **lang:rust**, approve-with-changes (25k, 31 s). 1 high window bound
  wrong across midnight: accepted. 2 high `now` into `measure` and named
  tests: accepted. 3 medium persist the lift's share: rejected, `lift.json`
  already holds it. 4 medium `day_step` ratchets from its own part:
  accepted. 5 medium unparsable `at` → downshift: accepted. 6 low atomic
  write, prune by key: accepted.
- **tui**, approve-with-changes (17k, 20 s). 1 high 130-column week line:
  accepted. 2 high a fall writes no event: accepted (`budget_lift`).
  3 medium messages without figures or step names: accepted. 4 medium
  ignored-variable wording: accepted. 5 medium header cause and lift time:
  accepted. 6 low 80-column test: accepted.
- **unix**, approve-with-changes (18k, 19 s). 1 medium zero budgets:
  accepted. 2 medium precedence: accepted. 3 medium fall logged only on a
  change: accepted. 4 low torn `days`: rejected, unreadable reads as
  downshift. 5 low machine format: rejected, out of scope. 6 low exit on
  a failed measure: rejected, unchanged.

The 5-hour default moved from USD 233 to 102 after the 429 onsets were
measured (a correction, not a finding).

## Round 2 (body f8db7ec2608b), all carried into implementation

- **backend**, approve-with-changes (32k, 16 s): Phase 2 wording on the
  resumed window bound; `budget_lift` absent from the Picture; spent-week
  expected step.
- **lang:rust**, approve-with-changes (34k, 12 s): check event `kind`
  readers tolerate `budget_lift` (done: `notify.rs` pages named kinds only,
  the digest counts others); 88% is in the downshift band.
- **tui**, approve-with-changes (27k, 14 s): wording of the zero-value, the
  ceiling-variable and the flag-hold messages; `holds until 00:00Z` for the
  week pace.
- **unix**, approve-with-changes (25k, 12 s): dedupe `budget_lift` within
  5 hours.

## Codex (final, body f8db7ec2608b)

approve-with-changes. 1 high weekly accounting loses spend imported after
its day ends: rejected, the tick imports every 60 s, so at most one tick is
lost, and downtime counting 0 is in the Decision log. 2 high `start` reads
an hours-old `spend.json`: accepted (reuse under 10 minutes only). 3 medium
the lift time cannot come from an aggregate sum: accepted (`lifts by HH:MMZ
at the latest`).

## Re-run on the final body (ac7421d5b1bd), carried

- **backend** approve-with-changes (34k, 12 s): the freshness stamp
  (`Spend.at`), a missing stamp is stale.
- **lang:rust** approve-with-changes (36k, 10 s): an old `spend.json`
  without `window_micros` is stale; age against an injected `now`.
- **tui** approve-with-changes (28k, 9 s): flag-hold line says `at the
  latest`; `start --ceiling-micros` always measures; show the measure's age.
- **unix** approve-with-changes (27k, 10 s): age from the recorded stamp,
  a future stamp measures; dedupe `budget_lift`.
