+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t04-adr-drive-is-the-only-mode"]
repos = ["relais"]
+++
# `programme next` and the session-start banner name a drive

## Question

`relais programme next --claim` reserves one ticket and prints a one-ticket resume line, and the SessionStart hook lists per-ticket "read a ticket from" lines. Both should name the programme to drive and its ready tickets instead.

## Look at

- `crates/relais/src/cli/programme.rs`, `programme/frontier.rs` and `claude-plugin/hooks/programme.ts`.
- `crates/relais/tests/it/programme_cli.rs` and `claude-plugin/tests/programme.test.ts`.

## Answer looks like

`next` prints `<repo> <slug> drive` plus the ready ids and reserves nothing a driver does not claim itself. The banner lists programmes with ready counts and the drive command. Tests pin both. Exit codes 22 and 1 keep their meaning.

## Resolution

decided-by: agent (ADR-0092). Plan `docs/plans/2026-12-02-next-names-a-drive.md`.

gist: `programme next` prints `<repo> <slug> drive` and the ready ids and reserves nothing, and the session-start banner lists a `drive:` line per programme with its ready count and the `resume <repo> <slug> drive: <ids>` handoff.

- **`next`.** Stdout is `<repo> <slug> drive`, a tab, then the ids of every unheld `afk` ticket due today or earlier of the `--from` programme (without `--from`, of the first programme with nothing held). `--json` gives `{repo, slug, drive: true, ready: [{id, name}], claimed: false}`. It writes no claim, takes no lock and asks the board nothing: the ready list is advisory and `claim` is the arbiter. `--claim` is still accepted, reserves nothing and says so on stderr (`next --claim is deprecated`), so t14 can find remaining callers. Exit 22 (parked, with `ready elsewhere:`) and exit 1 (a programme failed to load) are unchanged; a busy lock no longer exits 1 because none is taken.
- **Banner.** `read a ticket from:` is replaced by `drive:`, one line per shown programme with a startable ticket: `- <slug>: <n> ready: resume <repo> <slug> drive: <ids>; tickets in <locator>`. Held, `hitl` and future-due tickets are left out of the ids.
- **Left.** The reservation code (`Intent::Reserve`, `Reservations`) stays as library code and `adopt` still takes old handoff claims: t14. The skill and `worktree-task` still pass `--claim` and read the old third field until t06 and t09; `claim <slug> drive` is refused (`no open ticket`, exit 2), so the old Handoff step fails loudly. `claude-plugin/hooks/programme.ts` needed no change: it draws the session's programme and only matches the words `programme next` to re-read.
