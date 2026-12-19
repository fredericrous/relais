+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A held ticket is read again when its blocker clears

## Question

Only an event run that ends `HELD wait:` is run again (fleet-orchestrator t45); every other `HELD` is final. On 2026-12-17/18, 17 follow-ups tickets stayed held with an open PR though the cause was mechanical and later went away: six on a Windows build break on main that was fixed, two on a duplicate ticket id on main, five on "behind main after 3 rebase rounds". Nothing read them again, and 52 PRs piled up until a person merged them by hand.

Should a hold record a machine-readable cause (`behind-main`, `red-on-main: <job>`, `duplicate-id`, `runner`) that a pass can test, so the ticket is relaunched when the cause no longer holds? Or should those causes be reported as `HELD wait:` by the ticket session and the fold brief?

f221 covers the verb that clears one held event by hand; this ticket is the automatic case.

## Look at

- `relais programme launches follow-ups` for the HELD texts of 2026-12-16 to 12-18.
- `crates/greenlift-programme/src/programme/drive.rs`: the `wait` and `person` classification and the re-run backoff.
- `docs/programmes/fleet-orchestrator/t45-transient-held-comes-back.md` and `f221-rearm-held-events.md`.

## Answer looks like

A test holds a ticket on a cause that then clears, and the next pass relaunches it; a `HELD person:` stays held. Or a Resolution that says why the session-side `HELD wait:` wording is enough, with the brief changed.
