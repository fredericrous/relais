---
status: done
branch: prog/drive-only/t22-watcher-resumes-a-dead-driver
repos: [relais]
adrs: [ADR-0092, ADR-0088, ADR-0082]
ticket: relais:drive-only/t22-watcher-resumes-a-dead-driver
plan-id: p-01M8WTZMZHNPA3BH9B1Y4J9Z0Z
---
# Watcher resumes a dead driver

## Review panel

👉 **Decide:** none — approve if a 60 s launchd tick plus a per-driver lock and stamp resume a killed driver once, never twice.
📍 relais · 3 phases · 1 step for you · next: Phase 1. Panel: architect, backend, lang:rust, po, tui, unix (sonnet); codex: not run (ticket agent).
**Changed by review:** a lock around the stamp; `waiting` stderr-only, `gave up` once, a `no-resume/<uuid>` opt-out; the resume's own argv, stdin `/dev/null`.
**Verdicts:** round 2: 6 approve-with-changes; 10 carried into implementation; words 1590 → 1986 (×1.25); remove 0, merge 0.
📄 Full reviews: [2026-12-03-watcher-resumes-a-dead-driver.reviews.md](2026-12-03-watcher-resumes-a-dead-driver.reviews.md)

## Picture

```
 launchd, every 60 s (LaunchAgents/relais.programme-watch.plist)
   |
   v
 relais programme watch --all --end-dead --resume
   |  every programme in <state>/claims/, rows as t20 judges them
   |
   +-- dead ticket --(--end-dead)--> node::end_session   "freed"
   +-- dead driver --(--resume)----> stamp watch/resumed/<uuid>
   |                                 claude -p <prompt> --resume <uuid>
   |                                 detached, in the session's cwd
   |                                 "resumed" | "waiting" | "gave up"
   v
 <state>/watch/actions.log   one line per action, none when quiet
```

A launchd job runs `watch` over every programme each minute: it frees dead
ticket sessions as `--end-dead` does today, and resumes a dead driver with
`claude -p --resume`, at most once per 10 minutes.

## Goal

A driver killed while a drive runs is noticed and resumed in about two
minutes instead of hours (t15 measured 2 h 41 min, t17 decided the
watcher). `relais install --watcher --write` installs a launchd job that
runs `relais programme watch --all --end-dead --resume` every 60 s; each
thing it does is one line in `<state dir>/watch/actions.log`.

## Non-goals

- How a resumed driver drives: the skill's refill reading `watch` is t21;
  this plan only gives the resumed session a prompt.
- Changing `watch <slug>`'s rows, judgement, `--json` keys, exit codes or
  its existing stderr lines: t21 reads them and t20's tests pin them.
- A `silent` session: still flagged only, never killed or resumed.
- A driver ended by SIGTERM reads `ended` and is not resumed: a known gap, measured in Phase 3.
- Linux and Windows schedulers: `--watcher` refuses there and names the
  command to schedule by hand.
- Installing the job on the person's machine for real: that needs a
  released relais (the plist names the installed binary), so it is a step
  after the release, below.
- f66's count of re-taken claims: f66 measures it from the action log this
  plan writes; until it reads 0 the person may drop `--end-dead` from the
  plist and keep `--resume`.

## Code review

- relais: backend, lang:rust, unix, architect (tui left out: no interactive surface; the output is log lines and a preview)

## Behaviour

**`relais programme watch --all [--end-dead] [--resume] [--json]`.** `--all`
replaces the slug: every programme the claim store holds
(`<state>/claims/<repo key>/<slug>/`), read from the store, with no
programme directory and no fetch. `--all` and a slug together, or neither,
is a usage error (exit 2). The listing is the concatenation of each
programme's rows, as `watch <slug>` prints them; with `--json` each row
gains `"programme": "<slug>"`, and the text row starts with the slug as its
first field (only under `--all`, so the per-slug contract is unchanged). A
session listed in several programmes is acted on once.

**`--resume`** (with a slug or `--all`). For each row that is `dead`, has
role `driver` and a canonical uuid id:

1. The stamp `<state>/watch/resumed/<uuid>` (JSON `{first_at, last_at,
   count}`) is read. `count` restarts at 0 when `first_at` is over 24 h
   old.
   The read, the checks and the write run under an exclusive
   non-blocking lock on `resumed/<uuid>.lock`, so a manual run and the job
   cannot both resume; a busy lock is `busy <uuid>: another watch is deciding its resume`, stderr only, never logged.
   - `<state>/watch/no-resume/<uuid>` exists (the person's opt-out, a
     plain `touch`): no resume; with `--end-dead`, action `skipped <uuid>: no-resume` and its claims are freed; under `--resume` alone nothing is said and the claims stay.
   - `last_at` under 10 minutes ago: no resume; `waiting <uuid>: resumed
     <n> min ago`, on stderr only, never in the log.
   - `count` already 3 within 24 h: no resume; `gave up <uuid>: resumed 3
     times in 24 h; resume it with: claude --resume <uuid>`, logged once (the stamp records `gave_up_at`); with
     `--end-dead` its claims are then freed as a ticket's are.
   - otherwise the stamp is written first (atomically, before the spawn,
     so a crash after the spawn cannot resume twice; a spawn that then
     fails keeps its count and its 10 minutes), then the session is
     resumed.
2. **Where.** The session's working directory: the `cwd` of the registry
   file that named it (the `kill -9` case, `RegistryAnswer::Killed`), else
   the `cwd` of the last line that has one in its transcript
   (`projects/*/<uuid>.jsonl`), read only (ADR-0088) from its last 1 MiB
   by a reader in `watch/host.rs`; unreadable is no cwd. With none, or a directory that no longer
   exists: action `failed <uuid>: no working directory; resume it with:
   claude --resume <uuid>`, and the row is freed under `--end-dead`.
3. **How.** `<claude> -p <prompt> --resume <uuid> --output-format json
   --permission-mode bypassPermissions`, where `<claude>` is `claude` or
   `RELAIS_LAUNCHER`, through the same `DETACH` shell as `programme
   launch` (own session, init as parent, stdin `/dev/null`) with an argv of
   its own: no `--session-id`, no `-n`; the caller's identity variables
   removed, `RELAIS_SESSION_ID` set to the uuid; stdout in
   `<state>/watch/resumes/<uuid>-<unix secs>.json`, its err and exit files
   beside it.
   Action `resumed <uuid> (<slugs>): pid <pid> in <cwd>`; a spawn that
   fails is `failed <uuid>: <error>` and exit 1. `claude -p --resume
   <uuid>` keeps the session id and carries it in argv (probed 2026-12-03,
   Claude Code 2.1.335), so the next tick reads the row `alive` through
   `pgrep`.
4. **The prompt** names what happened and what to do:
   `relais watcher: this session drove <slugs> and its process was found
   dead at <ISO time>; it is resumed headless (claude -p). Resume the
   drive: for each programme run relais programme launches <slug> --json
   and relais programme watch <slug> --json, wait on the running ticket
   sessions with relais programme wait, then continue the programme
   skill's Drive loop at step 0.`

A dead driver row is never freed by `--end-dead` when `--resume` is
given, except after `gave up`, `failed` or the opt-out above: freeing first would leave
the resume's SessionStart refresh nothing to refresh. Without `--resume`,
`--end-dead` behaves as today.

**Action log.** Every action of `--end-dead` or `--resume`, under a slug
or `--all`, is also appended to `<state>/watch/actions.log` as one line:
`<ISO 8601 UTC> <slug> <text>` (one line per slug), `<text>` being the stderr line (`freed`,
`skipped`, `lock busy` (the claim store's lock during a free), `failed`, `resumed`, `gave up`) with
the session's ticket ids appended as `tickets=<a,b>`. `\n` and `\r` inside `<text>` (spawn errors, cwd) are escaped so a line is
always one line. Opened with `O_APPEND`, one `write` per line. A tick with nothing to act on writes
nothing. The line format is the contract f66 reads; stamps and
`resumes/*` older than 7 days are pruned by each tick, and `launchd.err` is emptied past 1 MiB. A log that cannot be written is said on stderr and does not
change the exit status. A successful `install --watcher --write` prints
`tail -f <state>/watch/actions.log` and the `launchd.err` path. Every
tick, quiet or not, touches `<state>/watch/last-tick`, so a quiet job can
be told from one that does not run.

**`relais install --watcher [--write]` / `relais uninstall --watcher
[--write]`** (macOS). Preview first, like `--claude`; `--watcher` and
`--claude` may be given together; `install` with neither stays a usage
error, now naming both.

- The file: `~/Library/LaunchAgents/relais.programme-watch.plist`, label
  `relais.programme-watch`. Content: `ProgramArguments` = `<relais>
  programme watch --all --end-dead --resume`; `StartInterval` 60;
  `RunAtLoad` true; `AbandonProcessGroup` true (a resumed driver outlives
  the tick); `ProcessType` Standard (see the Decision log); `StandardOutPath` `/dev/null`;
  `StandardErrorPath` `<state>/watch/launchd.err` (a quiet tick writes
  nothing to stderr);
  `EnvironmentVariables` (snapshotted at install, refreshed by a reinstall) = the install-time `PATH` (launchd's is too short
  to find `claude` and `pgrep`), and `RELAIS_STATE_DIR`,
  `CLAUDE_CONFIG_DIR`, `RELAIS_LAUNCHER` when set at install time. The
  file starts with the comment `<!-- relais-owned -->`.
- `<relais>`: the first `relais` on `PATH` whose path has no `/Cellar/`
  component (Homebrew's versioned directory, gone at the next upgrade),
  else the running binary when it has none, else the install refuses with
  that reason (exit 2).
- Preview prints the path, the plist, then the two `launchctl` commands
  with the uid expanded, and `to apply, run: relais install --watcher
  --write`. `--write`: an existing file without the `relais-owned`
  comment is foreign and left alone (exit 3, as a conflict); else the file
  is written atomically, then `launchctl bootout gui/<uid>/relais.programme-watch`
  (not loaded is fine) and `launchctl bootstrap gui/<uid> <file>`; a
  failed bootstrap exits 1 with launchctl's stderr. `launchctl` is
  `RELAIS_LAUNCHCTL` when set (tests), else `/bin/launchctl`.
- Uninstall `--write`: bootout, then remove the file when it is ours.
- Not macOS: exit 2, `relais install --watcher: launchd is macOS only;
  schedule relais programme watch --all --end-dead --resume every 60 s
  with cron or a systemd timer`.

**Exit codes.** 0: ran, including `waiting`, `gave up`, `freed`, `skipped`; 1: any `failed`, a bad spawn, or a programme under `--all` that cannot be read (the others are still acted on); 2: usage; 3: foreign plist conflict. The per-slug exit codes are unchanged.

## Phases

- [x] Phase 1 — watch `--all`, `--resume`, the action log (one `Action` value per freed, skipped, failed, resumed, waiting or gave-up event, rendered once to stderr and once to the log): `crates/relais/src/programme/watch.rs`, `crates/relais/src/programme/watch/host.rs`, `crates/relais/src/programme/watch/resume.rs`, `crates/relais/src/programme/claim/store.rs`, `crates/relais/src/programme/launch/claude_code.rs`, `crates/relais/src/programme/launch.rs`, `crates/relais/src/cli/programme/watch.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/tests/programme_watch.rs`
- [x] Phase 2 — the launchd job in `relais install`: `crates/relais/src/install/watcher.rs`, `crates/relais/src/install/mod.rs`, `crates/relais/src/cli/install.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/tests/install_watcher.rs`
- [x] Phase 3 — live proof, Resolution, release note: `docs/programmes/drive-only/t22-watcher-resumes-a-dead-driver.md`, `changes/watcher-resumes-a-dead-driver.md`

### 🧑 Your steps

- `relais install --watcher --write` — because the job must name the released binary, which exists only after the next relais release; run it once that release is installed. Then `kill -9` a throwaway driver and check that `resumed` appears in `actions.log` within 2 minutes.

## Decision log

- 2026-12-03 — Resume at most 3 times per driver in 24 h, then free its
  claims (`gave up`), beyond the ticket's "once per 10 minutes", because a
  driver that dies on every start would otherwise cost a session every 10
  minutes forever.
- 2026-12-03 — The job lives in `relais install`, because it runs only relais's own `programme watch` (ADR-0093); grh listing it (ADR-0082) is a follow-up.
- 2026-12-03 — `--end-dead` and `--resume` stay separate flags, because
  f66 rolls back unattended freeing on any re-take, and that rollback
  should be one plist argument that keeps the resumes.
- 2026-12-03 — The action log is written by every `--end-dead`/`--resume`
  run, not only the job's, because f66 counts frees from whoever made
  them.
- 2026-12-03 — `ProcessType Standard`, not `Background`, because a
  Background job's 60 s timer ran every 90 s or more under load (measured
  in Phase 3), which broke the 2-minute bound.
- 2026-12-03 — A driver with no transcript is freed, not resumed, because
  `claude --resume` has no conversation to load (measured in Phase 3).
- 2026-12-03 — The concurrent-watchers check became a held-lock test,
  because two watchers find each other's `pgrep` and both read the driver
  alive; the lock is still what keeps a resume single.
- 2026-12-03 — Under `--all` the slug is the first text field (round 2's
  "sixth field" counted fields).
- 2026-12-03 — `--permission-mode bypassPermissions` for the resume, as
  `programme launch` defaults for a ticket session: a headless session
  cannot answer a permission prompt. Accepted risk, said in the release note: a resumed driver runs unattended with prompts off.

## Verification

- Phase 1: fake `claude` (`RELAIS_LAUNCHER`) on a driver whose registry file names a gone pid, `watch --all --end-dead --resume` → one spawn, cwd = the registry's, argv `-p <prompt> --resume <uuid> --output-format json --permission-mode bypassPermissions`, no `--session-id`/`-n`; claim kept; one `resumed` log line ending `tickets=t2`; `last-tick` touched → as expected (`a_dead_driver_is_resumed_once_then_waits_then_is_given_up_and_freed`).
- Phase 1: second tick within 10 min → `waiting <uuid>: resumed 0 min ago` on stderr, no spawn, no new log line; stamp `count` 3 → `gave up` then `freed … 1 claims`, both logged → as expected (same test).
- Phase 1: the 24 h window reset, `gave up` said once (`gave_up_at`), stamp round trip, log line escaping, pruning that spares locks → unit tests in `watch/resume.rs`, pass.
- Phase 1: two watchers at once → not runnable: each one's `pgrep -f <uuid>` finds the other's `pgrep`, so both read the driver `alive` (safe). Replaced: a held `resumed/<uuid>.lock` → `busy`, no spawn; released → one spawn, and the fake outlives the watcher (`pgrep` finds it after exit) → pass.
- Phase 1: opt-out marker → `skipped <uuid>: no-resume`, no spawn, claims freed under `--end-dead` (said and logged only then, so `--resume` alone does not repeat it every tick); no registry cwd and a cwd-less transcript → `failed <uuid>: no working directory; resume it with: claude --resume <uuid>`, exit 1, freed; no transcript → `failed <uuid>: no transcript to resume`, freed, stamped (the attempt counts) → pass.
- Phase 1: `--all` text row → `p\t<session>\tdriver\talive\t-\tt2`, no stderr, no `watch/` written by a listing; per-slug JSON has no `programme` key; `--all p` and bare `watch` exit 2; t20's seven watch tests unchanged and passing → pass.
- Phase 1: one `--all --end-dead --resume` tick over 20 programmes → first 10.6 s live, 34 s dead (load 11), from a walk of `~/.claude/projects` (7.2 GB, 1,397 dirs) per session read; after the review, one indexed walk per tick: 2.4 s live, 4.2 s dead (load 5: each before figure at load 11, each after at load 5, not like for like) → pass.
- Phase 2: `install --watcher` preview, temp `HOME`, fake `RELAIS_LAUNCHCTL` → plist on stdout, the relais on `PATH`, commands with the uid expanded, last line `to apply, run: relais install --watcher --write`, no file, no launchctl call; `--write` → file written, `bootout` (fake exits 113) then `bootstrap`; foreign file → exit 3, untouched, no call; bootstrap exit 5 → exit 1; uninstall preview keeps it, `--write` boots out and removes it; bare `install` → exit 2 naming `--watcher`; `plutil -lint` passes → pass.
- Phase 3 (live): scratch state, job installed by `relais install --watcher --write` from this build, haiku driver blocked in a Bash call holding `t1`, `kill -9` at 04:11:50Z → job logged `resumed … pid 83164 in /private/tmp/t22-proof/demo` at 04:12:22Z (32 s); `claude -p … --resume D` running, row `alive`, same `session_id` in its result, exit 0 → pass.
- Phase 3: first try, driver killed 15 s after start with no transcript yet → resumed after 206 s (Background timer) and `claude` answered `No conversation found`, exit 1 → led to the transcript check and `ProcessType Standard`.
- Phase 3: launchd interval → `Background`: 2 runs in 3 min; `Standard`: ticks at 04:58:25, 04:59:29, 05:00:31, 05:01:33, 05:02:39.
- Phase 3: the resumed driver exits cleanly → its SessionEnd freed `t1`, `watch --all` lists nothing, no second resume over the next ticks → pass.
- Phase 3: a driver sent SIGTERM → it ran SessionEnd: claim freed, registry file gone, no row; not resumed (the gap, measured).
- Phase 3: `relais uninstall --watcher --write` → plist removed, `launchctl print gui/501/relais.programme-watch` fails → pass.

## Implementation review

- implementation-review (opus): round 1 approve-with-changes (4 blocking, 1 high, 3 lower, all fixed); deltas fixed `n`, a `_` arm, wording; final approve. 123k+60k+68k+73k, 6 min.
- backend (sonnet): approve-with-changes → approve; fixed 1, 2, 3, 5, 6; deliberate: an unparsable stamp reads as none (documented on `read_stamp`). 73k+41k.
- lang:rust (sonnet): approve-with-changes → approve; fixed 1, 2, 3, 5; deliberate: prose failure causes, no `SessionId` newtype, `permission_mode: String` as `Launch`. 62k+39k.
- unix (sonnet): approve-with-changes → approve; fixed 1, 2, 3; deliberate: `--user` stays the Claude target's flag. 72k+40k.
- architect (sonnet): approve-with-changes → approve; fixed `Resumer` trait, built once, log contract doc; deliberate: `resume.rs` unsplit, `Job::from_environment`. 51k+41k.

## Outcome

Shipped: `relais programme watch --all [--end-dead] [--resume]`, the action log, and `relais install|uninstall --watcher` (macOS launchd). A `kill -9`'d driver was resumed by the job 32 s later and ran under its own session id. Not done here: the job on the person's machine (their step, after the release). Surprises: a driver killed before its transcript exists cannot be resumed; `ProcessType Background` stretches the 60 s timer to 90 s or more; two watchers at once see each other's `pgrep`; t20's per-session projects walk cost 0.5 to 1.7 s a row until one walk per tick replaced it.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=2c7aad22a727 -->
