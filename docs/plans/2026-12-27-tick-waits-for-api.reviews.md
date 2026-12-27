# Full reviews: the tick waits for the API

| Reviewer | Round 1 | Round 2 | Tokens / s (round 1) |
|---|---|---|---|
| backend | approve-with-changes, 1 blocking | approve-with-changes, then approve | 54k / 82 |
| lang:rust | approve-with-changes, 1 blocking | approve-with-changes | 48k / 72 |
| unix | approve-with-changes | approve-with-changes, 1 high | 44k / 32 |
| tui | approve-with-changes | approve-with-changes, 1 high | 35k / 47 |
| codex | approve-with-changes, 1 high | — | — |

Round 1 findings were all accepted: old records re-tripping the gate; the
state file's lock and atomic write; a double event for a parked head; the gate
asked after every map prepared; tests off the real API; a DNS wall; count once
per session; the launchd environment; an actionable line, stdout summary, dry
run, retry and recovery lines.

Round 2 and Codex: proxy URLs would have been copied into the plist (fixed);
the gate had to be resolved before reservations (fixed). The rest is in the
plan's "Carried into implementation".
