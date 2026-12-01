---
status: done
branch: prog/drive-only/t05-launcher-in-relais
repos: [relais]
adrs: [ADR-0080]
ticket: relais:drive-only/t05-launcher-in-relais
plan-id: p-01M8RBGTJWZY41B2SDBRV4ESVT
---
# relais launches a ticket session

## Review panel

👉 **Decide:** none — approve if a claim handed from driver to a fresh session id before `claude -p` is the right seam for t06 and t11.
📍 relais · 1 phase · 1 release · next: Phase 1. Panel: architect, backend, lang:rust, po, tui, unix (all sonnet); codex: not run (ticket agent).
**Changed by review:** result to a 0600 file with the child in its own group; explicit identity-variable list; exit codes 0/1/2/3/4 with a post-steal holder check.
**Verdicts:** round 2: 2 approve, 4 approve-with-changes; 9 carried; words 1094 → 1274 (×1.16); remove 0, merge 1.
📄 Full reviews: [2026-12-01-relais-launches-a-ticket-session.reviews.md](2026-12-01-relais-launches-a-ticket-session.reviews.md)

## Picture

```
 today                            after this plan
 -----                            ---------------
 driver --claim--> ticket         driver --claim--> ticket
    |                                |
    `--Agent--> subagent             `--launch--> [claim moves to U]
         (dies with the driver)                       |
                                          claude -p --session-id U
                                                      |
                                       DONE/HELD <--- session U ends
```

A ticket ran as the driver's subagent under its claim; now launch moves
the claim to a new session and runs the ticket there.

## Goal

A programme driver starts each claimed ticket as an independent headless
Claude Code session with one command, `relais programme launch`, instead of
a background subagent of its own. The command moves the driver's claim to
the new session, starts it on the ticket's protocol brief, waits for it to
end and prints its `DONE <PR>` or `HELD <reason>` report. A fake launcher
stands in for `claude` in tests.

## Non-goals

- The programme skill keeps its subagent driver until t06 rewrites it; this
  plan adds no skill text.
- No slot accounting (t12), no adoption of running sessions by a resumed
  driver (t11), no pod launcher (agents-many-nodes): the launcher sits behind
  one trait so a pod launcher can follow.
- The launcher does not create the `prog/<slug>/<id>` branch or worktree:
  the session does that in protocol step 1, as a ticket agent does today.
- No timeout: a hung session is ended by killing its process group;
  killing the launcher alone leaves it running, by design.
- No `claude --bg`: the command blocks until the session ends, and the
  driver runs it as a background task, whose exit is the end signal.

## Code review

- relais: backend, lang:rust, unix, architect (tui left out: stderr lines and one stdout line, no screen or interaction)

## Behaviour

`relais programme launch <slug> <id> [--dir <dir>] [--driver <session>]
[--model <model>] [--permission-mode <mode>] [--json]`

1. **Driver**: `--driver`, else the environment's session id, resolved as
   `claim` resolves `--session`. None: exit 2.
2. **The claim must be the driver's.** The programme is read as `claim`
   reads it; a ticket not open exits 2. Under the programme lock the
   ticket's live claim must be a `work` claim of the driver. Otherwise exit
   3, stdout empty (`--json` too), stderr `relais: <repo> <slug> <id> is
   held by <short>, not the driver <short>` (or `is not claimed`, with a
   `next: relais programme claim … --session <driver>` line).
3. **Hand the claim over** to a fresh v4 UUID `U` (`os_random`, version
   and variant bits set) through `take_ticket` with `Contest::Steal`, the
   `claim --steal` path, so a driver that clears or ends leaves the running
   ticket held (t03). `take_ticket` takes its own lock, so the returned
   `Taken` must name the driver as the previous holder; else the ticket is
   taken back for that holder and the command exits 3. A lock that stays
   held: exit 1 with the retry command. All of this ends before the spawn;
   stderr `relais: launching <repo> <slug> <id> as session <U>`.
4. **Launch.** A `Launcher` trait, `launch(&Launch) -> io::Result<Ended>`,
   so a pod launcher can follow. The Claude Code launcher runs `<program> -p
   <brief> --session-id <U> --output-format json --permission-mode <mode>
   -n <slug>/<id> [--model <m>]` in the map's main checkout: stdin null,
   stderr inherited, stdout to `<state dir>/launches/<U>.json`, read after
   the exit, the child in its own process group. A killed launcher (the
   driver cleared) leaves the session running with its claim, and its
   result still lands in the file (t11 reads it). `<program>` is `claude`,
   or `RELAIS_LAUNCHER`, an environment-only test seam the CHANGELOG
   names. The child drops the driver's identity variables (`CLAUDECODE`,
   `CLAUDE_PID`, `CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_ENTRYPOINT`,
   `CLAUDE_CODE_EXECPATH`, `CLAUDE_CODE_CHILD_*`,
   `CLAUDE_CODE_SESSION_ATTENDED`, `CLAUDE_CODE_MESSAGING_*`) and keeps
   auth and provider ones; it gets `RELAIS_SESSION_ID=U` and
   `RELAIS_DRIVER_SESSION=<driver>`. `--permission-mode` defaults to
   `bypassPermissions`: a headless session cannot answer a prompt.
5. **Brief**, built in relais: the ticket and `map.md` paths (read with
   `git show origin/main:`), its type, the branch `prog/<slug>/<id>`, both
   session ids, "follow the programme skill's The ticket protocol" (the
   heading is one constant; a test checks the skill still has it), no plan
   mode, no second claim, and a last line of exactly `DONE <PR>` or `HELD
   <reason>`.
6. **Spawn failure**: `U`'s claim is released (the `release` store call),
   exit 1, with `next: relais programme claim … --session <driver>`. A
   relais killed between handover and spawn leaves `U` holding the ticket;
   `claim --steal` takes it back.
7. **End.** The file is Claude Code's `-p` JSON result. A report counts
   when `is_error` is false and `session_id` is `U`: the last `result` line
   starting `DONE ` or `HELD `, control characters stripped, cut to 200
   characters. stdout (a closed pipe ends quietly): text `<slug> <id> <U>:
   <report>` or `ended without a report (exit <n>)`; `--json` one line
   `{repo, slug, ticket, session, driver, exit, report: {kind, text} | null,
   result}`. A claim `U` still holds is then released (a child dead before
   its SessionEnd hook). While waiting, stderr says `relais: still running
   <slug>/<id> (<n> min)` every 5 minutes. A session past the 8 h work claim
   relies on its own claim and commits to refresh it, as today.
8. **Exit codes**: 0 report, 1 launch failed (nothing ran), 2 usage, 3 not
   the driver's claim, 4 ended without a report (non-zero exit, unreadable
   output, `is_error`, no report line); on 4, stderr adds the last 5 lines
   of `result` and `next: claude --resume <U>`.

## Phases

- [x] Phase 1 — the launcher and its command: `crates/relais/src/programme/launch.rs` (trait, brief, report parsing, UUID, unit tests), `crates/relais/src/programme/launch/claude_code.rs` (the Claude Code launcher), `crates/relais/src/programme/mod.rs`, `crates/relais/src/cli/programme/launch.rs` (the command, a child module of `cli/programme.rs`), `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/tests/programme_launch.rs` (fake launcher, real binary)
- [x] Phase 1 (continued, same PR) — release notes and ticket: `CHANGELOG.md`, `docs/programmes/drive-only/t05-launcher-in-relais.md`, `docs/programmes/drive-only/map.md` (own Decisions line only)

## Decision log

- 2026-12-01 — The launcher takes the claim over from the driver rather than the driver claiming under a pre-minted id, because the ticket requires a claim that exits 0 before launch and a launcher that refuses a claim not the driver's, while t03 requires the running ticket to be held by its own session; a handover under the lock satisfies both.
- 2026-12-01 — Round 1 grew the body ×1.47; Behaviour and Verification were rewritten tighter after the patches, same content.
- 2026-12-01 — Probe before the plan: `claude -p … --session-id U --output-format json` (2.1.333, haiku) printed one JSON object with `result`, `session_id = U`, `is_error`; inside it `CLAUDE_CODE_SESSION_ID` was `U` (t03 left this unverified).

## Verification

- Phase 1, `cargo test -p relais --test programme_launch` on the fake launcher → while the fake runs the claim is `U`'s (the fake asks `relais programme session`); argv has `-p`, `--session-id U`, `-n p/t2`; the brief names the driver and `prog/p/t2`; DONE, HELD, no report (also `is_error`, a foreign `session_id`) exit 0, 0, 4; the leftover claim is released; another holder or none exits 3, fake never run, stdout empty; a missing program exits 1 and releases; `CLAUDE_CODE_OAUTH_TOKEN` reaches the fake, `CLAUDE_CODE_SESSION_ID` does not.
- Phase 1, unit tests → UUID v4 format; ESC stripped from a report; report parsing.
- Phase 1, kill the launcher while the fake runs → the fake goes on, the claim stays `U`'s, `launches/<U>.json` gets its result.
- Phase 1, one real launch on a throwaway programme in a scratch repository (asks for `HELD throwaway` and the child's session variables) → exit 0, `HELD throwaway`, the child saw `U` and the driver id; afterwards no live claim for `U`, released by the session's own SessionEnd hook.
- Phase 1, `relais programme check docs/programmes/drive-only` → exit 0.

## Implementation review

- implementation-review (opus): round 1, Delta and Delta 2 approve-with-changes (last: plan wording only, fixed); fixed the swallowed result-file read error, the foreign-session test, `result.result` renamed `ending`, exhaustive `Released`, `count`, injectable poll; deliberate: the fleet-pack commit the worktree-task skill mandates. 82k+64k, 113+119 s.
- backend (sonnet): approve-with-changes twice, Delta 2 approve; fixed the stranded claim on a failed give-back and its message, the wait-error message, the read error; deliberate: no end-to-end race test (decision unit-tested), pruning is t11's, the wait-error path test is a filed follow-up. 55k+28k.
- lang:rust (sonnet): approve-with-changes twice, Delta 2 approve; fixed HandOver enum, SessionResult, collapsed give-back arms, private `program`; deliberate: `--permission-mode` stays a string (Claude Code owns the set), lib items stay pub for the bin. 33k+28k.
- architect (sonnet): approve-with-changes twice, Delta 2 approve; fixed launcher built at the entry behind `&dyn Launcher` with `describe()`, spawn code split to `claude_code.rs`, result-file contract on the trait. unix (sonnet): approve-with-changes, then approve; deliberate: no Ctrl-C handler, the help says the session keeps running. 43k+28k, 44k+28k.

## Outcome

Observed 2026-12-01: `cargo test -p relais --test programme_launch` 8 passed (DONE, HELD, no report for no line, `is_error`, a failed exit and a foreign `session_id`; refusals exit 3 with the fake never run and stdout empty; a missing program exits 1 and the driver can claim again; a held lock exits 1; a killed launcher leaves the fake running and its result reaches `launches/<U>.json`; `CLAUDE_CODE_OAUTH_TOKEN` reaches the fake and `CLAUDE_CODE_SESSION_ID` does not; the result file is 0600). `cargo test -p relais --lib launch` 27 passed (UUID v4 over 1000 ids, ESC stripped, report parsing, the skill keeps its heading, wait ticks). Clippy clean. `relais programme check docs/programmes/drive-only` exit 0. Real launches on a throwaway programme (haiku): first run exit 0 in about 30 s with a HELD report, the session claimed and refreshed under its own id; second run on the reviewed code, scratch repo with an origin, exit 0 with exactly `HELD throwaway`; both times the child saw `CLAUDE_CODE_SESSION_ID` and `RELAIS_SESSION_ID` equal to the launched id and `RELAIS_DRIVER_SESSION` the driver's, the claim log shows `steal` to the session then `release` by its SessionEnd hook, and no `ended/` tombstone file remained (the launcher had no leftover claim to release). Not shipped: pruning `launches/`, reading it after a driver clears (t11). Surprise: a session followed the brief's protocol over its ticket's own instructions when they conflicted.

Measure after release: of the first 10 real launches, how many end without a report (roll back above 2), and how many leave a live claim 10 minutes after the session ended (target 0).

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=7b2b73cc5dab -->
