`relais programme launch <slug> <id>` starts a ticket a programme driver
claimed as an independent headless Claude Code session (programme
drive-only t05). The ticket's live claim must be the driver's `work` claim
(`--driver`, else the environment's session id); otherwise it exits 3 and
starts nothing. The claim is handed to a fresh session id before the start,
so a driver that clears or ends leaves the ticket held. It then runs `claude
-p <brief> --session-id <id> --output-format json -n <slug>/<id>` in the
map's repository, in its own session and process group, with
`--permission-mode bypassPermissions` unless `--permission-mode` says
otherwise and `--model` passed through. The child keeps auth and provider
variables but not the driver's identity variables (`CLAUDECODE`,
`CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_CHILD_*`, `CLAUDE_CODE_MESSAGING_*`,
…), and gets `RELAIS_SESSION_ID=<id>` and `RELAIS_DRIVER_SESSION=<driver>`.
The session's result goes to `<state dir>/launches/<id>.json` (mode 0600;
nothing prunes it yet), so a launcher that is killed loses nothing. The
command waits, says `still running` every 5 minutes, then prints the
session's last `DONE <PR>` or `HELD <reason>` line (`--json`: one object),
escape sequences removed. Exit 0 with a report, 1 when the start failed
(the claim is released), 3 when the claim is not the driver's, 4 when the
session ended without a report (it prints the last lines and `claude
--resume <id>`). A claim the session still holds after it ends is released.
The work claim lasts 8 h: a session's own `relais programme claim`, a resume
or a compact refreshes it, and its `prog/<slug>/<id>` branch holds the ticket
regardless. `RELAIS_LAUNCHER` names a program to run instead of `claude`; it
is the test seam the tests use, read from the environment only.
