---
status: done
branch: prog/follow-ups/beige-pear-file-inbox-lines-as-tickets
repos: [relais]
ticket: relais:follow-ups/beige-pear-file-inbox-lines-as-tickets
plan-id: p-01MAJPF0ACMZ7XM5NGS0D9V0AN
---
# `relais programme file-inbox`: file inbox lines as tickets

## Review panel

none — approve if one verb, claim-then-commit-then-drop, is enough to drain 147 queued lines safely.
📍 relais · next: the module and its fake-port tests. Panel: architect, backend, lang:rust, po, tui, unix (sonnet); ⚠ codex: usage limit.
**Changed by review:** a reservation alone never drops a line; dedupe by whole text; idempotent publish incl. Forgejo.
**Verdicts:** 6 approve-with-changes; 9 carried; words 1306 → 1983 (×1.52, kept: decided-by: agent (ADR-0080), mostly blocking fixes); remove 0, merge 0.

## Picture

```
 today                               after this plan
 -----                               ---------------
 inbox.md --by hand--> new-ticket    inbox.md --rename--> inbox.claimed.md
   (147 lines wait)                        |  one line at a time
                                           v
                                     filed? --yes--> drop the line
                                           | no
                                     ids::reserve --23--> keep the line
                                           | ok
                                     commit in worktree --> drop the line
                                           v
                                     push + one PR; kept lines appended back
```

An inbox line used to wait for a session to file it by hand; after this plan
`file-inbox` carries each line to a committed ticket and one PR, and keeps the
lines the forge could not take.

## Goal

A session that queued inbox lines while the allocator was unreleased (147
lines over 15 repositories) files them with one command per repository:
`relais programme file-inbox` reads `<git-common-dir>/greenharness/inbox.md`,
files each line as a ticket through the allocator's public `ids::reserve`, in a
worktree from `origin/<default>`, commits each ticket, pushes one branch and
opens one PR, and removes a line only after its commit exists. Exit 23 from the
forge keeps the line. The verb is idempotent, claims the inbox so two sessions
sharing one common dir cannot file a line twice, resumes a claim a killed run
left, and is a minor (additive) change.

The ticket's `blocked_by salty-eagle, or names the public function it calls`:
this plan names it. The verb calls `greenlift_programme::programme::ids::reserve`
with an `ids::Request` (and `read_reservations`, `stems_on_default_branch`,
`branch_holding`, `id_state`, `fetch_reservations`, `fetch_branches` for the
dedupe key); it calls nothing of `new_ticket.rs` that reserves. It reuses the
pure helpers `name_slug`, `ticket_text`, `repository_name`, `remote_name` and
`rev_parse_path`, which are formatting and path lookups, not the reservation. They move, with `inbox_command`, out of `new_ticket.rs` into a neutral `cli/programme/ticket.rs` and `inbox.rs` (the one owner of the inbox path and line format, writer and reader); both verbs import from there. This is a move with no behaviour change.

## Phases

1. **Module** `crates/relais/src/cli/programme/file_inbox.rs` (with
   `file_inbox/` children if it passes ~600 lines: `line.rs` pure parsing,
   `port.rs` the git port and its process adapter, `tests.rs`).

2. **Pure line reading** (`line.rs`). One inbox line is
   `[- ]<YYYY-MM-DD> <session8> [due=YYYY-MM-DD] <text>` (the inbox format of
   `work.programme-map`); a line that does not read so is kept with reason
   `unreadable`. Blank lines are dropped. A `due=` token becomes the ticket's
   `due` and its type `task`. As the boundary rule says, a run files its own
   session's lines and the orphans (dated two or more days ago); another
   session's line under two days old is kept, reason `another session's line`,
   unless `--all` is given. From `<text>`:
   - `new-ticket <slug>: <name>` (what `new_ticket::inbox_command` writes)
     gives the slug and the name;
   - `file in <slug> …` gives the slug when `docs/programmes/<slug>/map.md` is
     on the default branch; the name follows the rule below;
   - else the slug is `--slug` (default `follow-ups`).
   The name is the first `"…"` quoted segment when there is one, else the text
   up to the first `. `, `; ` or ` (`, cut on a word boundary at 72 chars. The
   ticket body's `## Question` holds the whole text and a line
   `Filed from the inbox line of <date> by session <session8>.`
   decided-by: agent (ADR-0080) — the name and target rules; the whole line
   always rides in the body, so a weak name loses nothing.

3. **The git port** (`port.rs`): a trait `InboxPort` the verb receives,
   constructed only by `file_inbox_command` (the composition root):
   `refresh()` (fetch branches and the slug's reservations; skipped by
   `--dry-run`), `map_state(slug)` (open / closed with status / missing, read
   from `<remote>/<default>:docs/programmes/<slug>/map.md`; a closed or
   missing map keeps the line, reason `no open map <slug>`, and reserves
   nothing),
   `filed(slug, name_slug) -> Option<String>` (the dedupe key below, with the
   stem it found), `reserve(request) -> Result<Reserved, Failure>` (calls
   `ids::reserve`), `commit_ticket(slug, stem, text)` (writes the file in the
   inbox worktree, `git add` that path, `git commit`), and `publish()` (push
   the branch, open the PR, return its URL). The adapter `GitInboxPort` runs
   git and `gh`; tests drive a fake. Every child has a null stdin, captured
   stdout, its own process group (`procs::own_process_group`, so Ctrl-C does
   not kill a commit), `GIT_TERMINAL_PROMPT=0` and `GH_PROMPT_DISABLED=1`; `gh pr create`
   gets title, body, base and head as flags. A signal also stops before
   `publish`.

4. **Dedupe key** (`file_inbox.rs`, `file_inbox/port.rs`): a line is filed when a stem `<pair>-<name_slug>` of its
   slug is on the default branch (`stems_on_default_branch`), on a remote
   branch (`branch_holding`), or committed on the local inbox branch, and
   that ticket's body holds the line's whole text (a `new-ticket <slug>:
   <name>` line needs only the name); a pre-allocator stem
   (`f205-<name_slug>`) on the default branch counts the same way. A stem
   whose body holds other text does not count: the line is filed as new.
   `file-inbox` reserves with `Request.session` = `file-inbox:<session8>`. An
   open reservation (`id_state` `Reserved`) that this verb made (its recorded
   session starts with `file-inbox:`), whose recorded name is the line's name
   and whose stem no commit holds never removes the line: the run writes and
   commits the ticket under that pair, reserving nothing new (a test fails
   the commit after `reserve` and reruns). Any other open reservation of the
   same name, such as another session's uncommitted `new-ticket`, is never
   taken over: the line gets a fresh pair (a test covers it). Two lines of one
   run are `duplicate` only when slug and whole text are equal.

5. **Claim** (atomic, `file_inbox.rs`): under a try-lock on
   `<common>/greenharness/inbox.lock` (`LockFile::try_acquire_private`; a
   held lock exits 3, `another file-inbox holds <lock>`), a run resumes
   `<common>/greenharness/inbox.claimed.md` when it exists (stderr:
   `resuming <path>`; `inbox.md` waits for the next run, and when it holds
   lines the run ends with `<n> lines still in inbox.md; run: relais
   programme file-inbox` and exits 25), else renames
   `inbox.md` to it. Appenders that opened `inbox.md` before the rename write
   into the claimed file, after it into a fresh `inbox.md`.
   As each line is filed (its commit exists) or found filed, the claimed file
   is re-read and rewritten without that one line (`write_atomic`), never
   from an in-memory copy; it is re-read again before removal and every line
   left goes to `inbox.md`. A write landing between a re-read and its rename
   can still be lost (a very short window, accepted). Each line's result is
   printed and flushed as soon as it is decided; stderr shows `filing <i>/<n>`
   before each reservation and `publishing <branch>` before the push. At the end, kept lines are
   appended to `inbox.md` (a line already present there is not appended
   twice), then the claimed file is removed. A kill at any point leaves the
   claimed file holding every line not yet committed.

6. **The worktree** (`file_inbox/port.rs`): created only when a line needs filing, at
   `<main checkout's parent>/<repo>-wt-file-inbox`, branch
   `chore/file-inbox-<date>-<session8>`, from `<remote>/<default>`. A worktree
   already there is reused with whatever branch it has checked out (a killed run's commits are kept and published). When the new branch name already exists, the run appends `-2`, `-3`, and so on.
   After `publish` succeeds the worktree is removed with `git worktree remove`
   (never `--force`); the branch and PR remain. Every run that finds a leftover
   inbox worktree with commits not on the default branch publishes it, pushed
   or not: push, then create the PR only when none is open for that branch.
   On a remote `gh` does not serve, stderr names the pushed branch for a PR
   opened by hand, `pr` is `null`, and the run succeeds; an already open
   PR for the branch counts as published. A failed push or PR exits 1 and names the worktree and branch; the
   lines stay removed because their commits exist, and a rerun publishes.
   The error states the cause and ends with the rerun command on its own line.

7. **Output** (`file_inbox.rs`): stdout one line per filed ticket, `<pair>\t<path>` (as
   `new-ticket`, but `<path>` is repo-relative,
   `docs/programmes/<slug>/<stem>.md`, because the worktree is removed),
   written with `print_stdout` once its commit exists; stderr `pr: <url>`,
   `kept: <reason>: <line>` per kept line and
   `file-inbox filed=<n> already=<n> kept=<n>`. The reasons are a fixed set,
   each with its next step where there is one (`another session's line
   (--all files it)`, `unreadable (expected <date> <session8> <text>)`,
   `forge unreachable`, `no open map <slug> (--slug names another)`). A line
   with a control character or an empty name slug is kept as `unreadable`,
   and echoed lines have control characters escaped. `--json` prints one
   object per line on stdout:
   `{"line","outcome":"filed|already_filed|duplicate|kept|would_file","slug","name","pair","path","reason"}`
   and a final `{"pr": <url|null>}`. `-n/--dry-run` takes no lock, renames
   nothing, fetches nothing, reserves nothing, prints `would_file` lines, and
   never prompts. It reads the file a real run would (the claimed file when one
   exists, naming it on stderr), says `dry-run: not fetched; refs may be stale`,
   and exits 0 unless the file cannot be read. No path prompts, on a terminal or off one.

8. **Exit codes** (`refresh()` runs before the claim, and its failure exits 23
   with nothing renamed; the first `Unreachable` or `Refused` reservation stops
   further reserving and keeps the remaining lines): 0 every line filed or already filed (or an empty inbox);
   23 nothing filed and every kept line was the forge unreachable; 25 a partly
   filed inbox (any other kept line) — a new `CliOutcome::PartlyFiled`, in the
   exit table, the module header of `outcome.rs` and README's table; 3 (`Blocked`) a held
   lock; 2 usage; when several apply, a signal wins, then 1, 25, 23;
   `--dry-run` reads the claimed file if one exists, else the inbox, and exits 0; 1 a push/PR or local failure; 130/143 a signal, which stops before the
   next line and before `publish`, and names the claimed file (stderr:
   `relais: interrupted; unfiled lines are in <claimed>`, then on its own
   line `resume: relais programme file-inbox`, repeating the flags given).

9. **CLI**: `ProgrammeCommand::FileInbox` in `cli/mod.rs` with `--dir`,
   `--slug`, `--remote`, `--all`, `-n/--dry-run`, `--json`; `programme --help` lists it;
   the skill's inbox text gains one line naming the verb
   (`claude-plugin/skills/programme/SKILL.md`); `CHANGELOG.md` gains a
   minor entry.

10. **Tests**:
    - unit (`line.rs`): every line shape above, names, unreadable lines;
    - unit with the fake port: idempotent second run files nothing; a kill
      after a line's commit and before its removal (the fake's commit records it, then panics under
      `catch_unwind`; the signal stop is tested separately through an injected cancel check, never a real signal in unit tests) leaves the claimed file holding the line, and the
      rerun counts it filed and removes it; exit 23 keeps the line and exits
      23; mixed outcome exits 25 and appends kept lines back without
      overwriting a line appended meanwhile; dry-run changes no file;
    - integration (`tests/it/programme_file_inbox.rs`) against a bare origin
      as `programme_ids.rs` does, with `gh` replaced by a fake in `PATH`: two
      lines filed, one PR command issued, inbox emptied, second run files
      nothing; a resumed claimed file; a held lock exits 3.

## Verification

`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
`cargo test -p relais file_inbox`, `cargo test -p relais --test it programme_file_inbox`,
`cargo test -p relais --test it programme_ids` (unchanged neighbour), and the
repository's gates through `amont run`.

Observable checks against a bare origin, each reporting expected and actual:
- two lines in: two ticket files on the pushed branch holding both texts, one
  `gh pr create` call, empty inbox; a second run adds no reservation ref;
- unreachable origin: exit 23, `inbox.md` byte-identical;
- `gh` fails once: exit 1; the rerun opens the PR with no new commit;
- `--dry-run`: inbox bytes and refs unchanged.

Then `file-inbox --dry-run --all --json` over the real relais, homelab and
duro-app inboxes: every line shows a target and a name a person accepts, or a
kept reason.

### Results

| Check | Expected | Actual |
|---|---|---|
| fmt, clippy `-D warnings` on `relais` | clean | clean |
| unit tests `file_inbox` | pass | passed |
| `--test it programme_file_inbox` | pass | 9 passed |
| the repository's pre-commit gates (`greengate`, run by the commit) | pass | passed: fmt, clippy, the cycle checks, the whole test suite |
| SIGINT while `gh pr create` hangs | exit 130 at once; the rerun opens the pull request and reserves nothing | as expected (integration test, a real signal) |
| `--test it programme_ids`, unmodified | pass | passed, in a run of 33 with the 9 above |
| two lines, bare origin | two tickets on the pushed branch, one `gh pr create`, empty inbox; a second run reserves nothing | as expected (integration test) |
| unreachable origin | exit 23, inbox unchanged | as expected (integration test) |
| `gh` fails once | exit 1; the rerun opens the pull request with no new commit | as expected (integration test) |
| `--dry-run --all --json` on the real relais, homelab and duro-app inboxes | exit 0; inbox and refs unchanged; an acceptable name per line | 5, 9 and 5 lines `would_file`, inbox and ref digests unchanged. Three duro-app names were a word quoted in the prose ("Email"): fixed, then acceptable |

## Decision log

- 2026-12-25: only a `file in <slug>` line takes its name from the quoted
  segment; any other line takes its first clause. The dry run over duro-app
  showed quoted prose becoming the name. decided-by: agent (ADR-0080).
- 2026-12-25: `GitInboxPort::branch_holding` replaces `ids::branch_holding`
  here, because the latter reads a git failure as "no branch", which would file
  a ticket twice. `ids.rs` stays unchanged, as the Non-goals say.

## After release

One PR per repository filing its inbox: run `relais programme file-inbox` in
each repository holding an inbox once a relais carrying the verb is released.
This needs the release, so this ticket files it as a leftover.

## Non-goals

- No behaviour change to `new-ticket` and no change to the allocator (`ids.rs`); salty-eagle's
  refactor stays its own.
- No judging of a line's condition ("file once t182 is done"): the text rides
  in the ticket body.

## Code review

- relais: backend, lang:rust, unix, tui, architect

## Implementation review

- implementation-review: approve-with-changes at round 1, the Delta and the confirming Delta; every finding fixed.
- backend, lang:rust, unix, tui: approve on the confirming Delta; every finding fixed.
- architect: approve-with-changes; deliberate: the checked `branch_holding` copy stays, since `ids.rs` is a Non-goal; unifying the two is a leftover.
- Delta about 568k tokens, 27 to 88 s per seat; confirming Delta about 293k tokens, 14 to 52 s per seat.

## Full reviews (reference)

Round 1 (sonnet): all six approve-with-changes. Blocking, shared by backend,
architect, rust, po, unix: an open reservation counted as filed drops a line
with no ticket. Backend, architect, rust, po: name-slug dedupe drops different
text. Backend, rust, tui: publish not idempotent, Forgejo not served by `gh`.
Backend, rust, unix: claimed-file rewrite from memory loses late appends. Unix:
children in own group, lock exit 3, repo-relative paths. Tui: resume message,
progress, dry-run file, reason set. Architect: move shared helpers to
`ticket.rs`/`inbox.rs`. PO: file all as hitl (rejected: ADR-0120 files them as
task tickets the standing drive runs).

Round 2: all resolved; new blocker (backend, with architect, rust, po): taking
over another session's open `new-ticket` reservation; fixed with the
`file-inbox:` session marker; backend re-ran on the final body, no blocker.
Carried into implementation: port lookup returns an enum (architect, rust);
`refresh()` learns slugs from the file before fetching (backend); ssh
BatchMode, connect timeout and a deadline on push and `gh` (unix, rust);
`forge refused: <reason>` in the reason set (tui); `inbox.md` line 69 names
`inbox::inbox_command` (architect); the dry-run clause spliced into phase 8's
exit list (backend); every filed ticket is `type = "task"`, `mode = "afk"`
(po); picture lacks the takeover path (backend, low); a second clone may take
over an unpushed pair, which surfaces as a merge conflict (backend, low).

Codex: not run, usage limit until 2026-12-26.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=139afa3f562b -->
