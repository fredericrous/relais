# Full reviews: a restarted cutover job waits for the killed job's install

- Round 1 (sonnet): architect, backend, lang (as Python), po, tui, unix: all approve-with-changes. Main finding: `greenlift` runs `claude` in a group of its own, so only an inherited lock shows the install is running; pipes to an orphan give EPIPE. All accepted.
- Round 2: unix and tui approve; architect, backend, lang, po approve-with-changes, low and medium only, carried into implementation: end the session on an install exit other than 0 or 13; close the gate's stdin and reap it in a `finally`; `KilledInTheInstall` injects at `Mac.install`; the tui-left-out reason is stale.
- Codex: approve-with-changes, two findings applied: wait on the lock even when `settings_after` exists; signal the session only when a lock holder is in it.
- Backend delta on Codex's edits: approve-with-changes, carried: redraw the picture's kill line; `lsof` with the probe closed, never signal the job's own pid.
