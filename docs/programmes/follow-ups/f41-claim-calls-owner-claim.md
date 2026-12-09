+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# programme claim records a greenbelay owner claim

## Question

Filed from the relais inbox (2026-11-24, session a8957506). `relais programme claim` should call `greenbelay owner claim --ticket <repo>/<prog>/<id>` (greenbelay 6.13.0, record v=1), so greenbelay can delete its interim PostToolUse observer of `relais programme claim` (the holds-until in greenbelay `src/hook.rs`).

## Look at

- relais `programme claim`.
- greenbelay `src/hook.rs` holds-until, and `greenbelay owner claim --help`.

## Answer looks like

claim writes the owner record when greenbelay is present (and does nothing when it is absent: every Green Harness part is optional), with a test.

## Resolution

gist: `relais programme claim` runs `greenbelay owner claim --ticket <repo>/<slug>/<id>` itself after a claim of the calling session's own; silent without greenbelay, one warning on a refusal, exit unchanged.

- Plan: [2026-12-09-claim-records-owner-claim](../../plans/2026-12-09-claim-records-owner-claim.md); module `crates/relais/src/programme/owner_record.rs`.
- Only when `CLAUDE_CODE_SESSION_ID` is non-empty and names the claimed session: greenbelay finds the session from the parent processes, so a claim made for another session is skipped. It runs in the caller's directory with no programme lock held. stdin, stdout and stderr go to null (greenbelay's refusal carries a `--steal` command). The run is bounded at 5 s.
- Absent greenbelay and its exit 0 and exit 2 print nothing. Exit 3 prints `… held by another session (exit 3); the relais claim stands`. Any other failure prints one warning with the exit, the signal or the deadline. The cost of the null stderr is that an `exit 1` warning carries no reason.
- Piloted from a Claude Code session on a scratch repository: `greenbelay owner show --ticket f41pilot/p/t1` named the session, also with the command's words non-literal (`programme $C`), which greenbelay's observer does not parse. The observer in greenbelay `src/hook.rs` can now be deleted (greenbelay's change).
- Follow-ups:
  - `launch` hands relais's claim to the ticket session, but greenbelay's record still names the live driver, so each of the ticket session's claims warns exit 3. `launch` should run `greenbelay owner release --ticket` for the driver when it hands the claim over.
  - `relais programme release` could release greenbelay's record too.
  - greenbelay could add a ticket-only `owner claim` (no worktree). Today a driver claiming from the main checkout takes that checkout in greenbelay's store.
