# Full reviews: CPU load dies with its command

Plan: [2026-12-25-load-dies-with-its-command.md](2026-12-25-load-dies-with-its-command.md)

## Round 1 (all approve-with-changes, all findings accepted)

- **backend** (28k tokens, 64 s): `exec` keeps children, so double-fork; the
  mutation run leaks burners; `pgrep yes` proves nothing; the module is
  unix-only; merge the two phases.
- **lang:rust** (25k, 61 s): process group killed on drop; a zombie counts as
  alive, so reap then poll; test the parent pid, the pipe and bad usage.
- **tui** (16k, 41 s): find burners by the script's name; "not permitted" is
  not "gone"; say on stderr that the load started.
- **unix** (17k, 25 s): drop guard; a marker in the arguments; poll with a
  deadline; document the zombie case.

## Round 2

- **backend** approve-with-changes (18k, 31 s): all resolved. Carried: the pipe
  case reads on a thread under the deadline.
- **lang:rust** approve-with-changes (21k, 44 s): all resolved. Carried: the
  command announces itself before burners are counted; macOS `sh` answers 126
  for a missing path.

## Codex

Exit 1: usage limit until 2026-12-26 23:38. Not relaunched: the limit holds.
