+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t03-launch-an-independent-session"]
repos = ["relais"]
+++
# relais launches a ticket as an independent session

## Question

Build the launcher t03 found: one command the driver calls per claimed ticket, which starts the session on `prog/<slug>/<id>`, passes the ticket protocol brief and the driver's session id, and reports its end. A fake launcher stands in for tests.

## Look at

- t03's Resolution.
- `crates/relais/src/cli/programme.rs` for where the command goes.
- `crates/relais/tests/programme_session.rs` for how sessions are faked.

## Answer looks like

A command with tests that pass on a fake launcher, one real launch on a throwaway ticket, and a `CHANGELOG.md` entry. The claim exits 0 before it launches and the launcher refuses a ticket whose claim is not the driver's.

## Resolution

`relais programme launch <slug> <id> [--driver <id>] [--model <m>] [--permission-mode <mode>] [--json]` (plan `docs/plans/2026-12-01-relais-launches-a-ticket-session.md`).

- **Claim.** The driver claims as today (`relais programme claim`, exit 0). The launcher refuses (exit 3, nothing started) unless the ticket's live claim is the driver's `work` claim, then hands it to a fresh v4 session id through the `--steal` path and checks the previous holder was the driver (else gives it back, exit 3). The claim is the session's before `claude` starts, so a driver that clears leaves it held (t03).
- **Launch.** `claude -p <brief> --session-id <id> --output-format json --permission-mode bypassPermissions -n <slug>/<id>` in the map's repository, in its own session and process group, stdout to `<state dir>/launches/<id>.json` (0600). The driver's identity variables are dropped; `RELAIS_SESSION_ID` and `RELAIS_DRIVER_SESSION` are set. A `Launcher` trait holds the Claude Code launcher; `RELAIS_LAUNCHER` swaps in a fake for tests.
- **End.** The command blocks (the driver runs it as a background task; its exit is the end signal) and prints the last `DONE`/`HELD` line of the result: exit 0 with a report, 1 start failed, 3 not the driver's claim, 4 no report. A killed launcher leaves the session running, and its result still reaches the file.
- **Real launch, 2026-12-01** on a throwaway programme (haiku): exit 0, about 30 s, report parsed; inside the session `CLAUDE_CODE_SESSION_ID` and `RELAIS_SESSION_ID` were the launched id and `RELAIS_DRIVER_SESSION` the driver's; the session refreshed its claim with `relais programme claim`, and its SessionEnd hook released it at the end, so `-p` sessions fire SessionEnd (no `ended/` tombstone file remained). It reported `HELD no origin/main` rather than the asked `HELD throwaway`: it followed the brief's protocol over the ticket text, which needs an `origin/main` the scratch repository lacked.

Fog made precise: the pinned id is the child's `CLAUDE_CODE_SESSION_ID` (t03 left it unverified), and the SessionEnd hook fires for `claude -p`. Open: reading `launches/<id>.json` after a driver clears, and pruning those files, are t11's; `claude --bg` was not needed.
