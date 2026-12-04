+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t20-programme-watch", "t11-driver-clears-anywhere"]
repos = ["relais"]
+++
# A watcher job resumes a dead driver

## Question

Can a launchd job run `relais programme watch --end-dead` every 60 s and resume a dead driver with `claude -p --resume <uuid>`, at most once per 10 minutes (t17)?

## Look at

- t17's Resolution; `relais install` for where a plist would be installed; t11 for how a resumed driver adopts running sessions.

## Answer looks like

A plist installed by `relais install`, one log line per action, and one live proof: a killed driver resumed within 2 minutes.

## Resolution

decided-by: agent (ADR-0092); reopen: set status = "open" in docs/programmes/drive-only/t22-watcher-resumes-a-dead-driver.md. Plan `docs/plans/2026-12-03-watcher-resumes-a-dead-driver.md`.

gist: yes: `relais install --watcher --write` loads a launchd job running `relais programme watch --all --end-dead --resume` every 60 s; a `kill -9`'d driver was resumed 32 s later, one line in `<state>/watch/actions.log`.

- **The job.** `~/Library/LaunchAgents/relais.programme-watch.plist`, label `relais.programme-watch`, written by `relais install --watcher` (preview first, `--write` applies, `bootout` then `bootstrap` in `gui/<uid>`), removed by `relais uninstall --watcher --write`. It names the first `relais` on `PATH` outside Homebrew's `Cellar`, snapshots `PATH`, `RELAIS_STATE_DIR`, `CLAUDE_CONFIG_DIR` and `RELAIS_LAUNCHER`, sends stdout to `/dev/null` and stderr to `<state>/watch/launchd.err`. `ProcessType` is `Standard`: measured under load, `Background` ran the 60 s timer every 90 s or more, `Standard` every 62 to 66 s. A plist without the `<!-- relais-owned -->` line is left alone (exit 3).
- **`watch --all`** reads every programme of the claim store, no directory and no fetch; text rows gain the slug as their first field, JSON rows a `programme` key; the per-slug output is unchanged.
- **`--resume`.** A `dead` `driver` row with a uuid id is resumed with `claude -p <prompt> --resume <uuid> --output-format json --permission-mode bypassPermissions`, detached as `programme launch` detaches (stdin `/dev/null`, no `--session-id`, no `-n`), in its registry file's `cwd`, else its transcript's last `cwd`. Under a non-blocking lock on `<state>/watch/resumed/<uuid>.lock`, the row is read again, then the stamp decides: `no-resume/<uuid>` present → `skipped …: no-resume`, then freed under `--end-dead`; the lock held by another watch → `busy` (stderr only); resumed under 10 min ago → `waiting` (stderr only); 3 resumes in 24 h → `gave up`, said once, and its claims freed under `--end-dead` (again on later ticks while it holds any); else the stamp is written, then the spawn. A driver with no transcript, or no directory to run in, is `failed` (the attempt counts) and freed. One session's error is its own `failed` line; the others are still acted on and logged. A dead driver is never freed while it may be resumed.
- **Action log.** `<ISO time> <slug> <line> tickets=<ids>` per action and per programme, CR and LF escaped; `waiting` is not logged; every acting tick touches `<state>/watch/last-tick`; stamps and resume outputs over 7 days old are pruned.
- **Live proof, 2026-12-03, Claude Code 2.1.335, load about 20.** Scratch state dir, a throwaway programme, the job installed by `relais install --watcher --write` from this branch's build. A haiku `claude -p --session-id D` blocked in a Bash call held `t1`; `kill -9` at 04:11:50Z; the job logged `resumed D (demo): pid 83164 in /private/tmp/t22-proof/demo` at 04:12:22Z, 32 s later; the resumed `claude -p … --resume D` read `alive`, answered under the same session id and exited 0; its SessionEnd freed the claim and no later tick resumed it. A first try killed a driver 15 s after its start, before Claude Code wrote any transcript: `claude --resume` answered `No conversation found` and exited 1, hence the transcript check. A driver sent SIGTERM runs SessionEnd: its claims go, its registry file goes, and it is never resumed.
- **Tick cost.** One walk of `~/.claude/projects` (7.2 GB, 1,397 directories) per tick, indexed by session, instead of one per session read: 20 programmes with live sessions 10.6 s → 2.4 s, with dead sessions 34 s → 4.2 s (each before figure at load 11, each after figure at load 5: not like for like). launchd never overlaps the job's runs, so a slow tick only delays the next.

Fog made precise: a resumed driver is a headless `claude -p` that ends at the end of its turn, so it drives only while its turn lasts; a driver closed with SIGTERM, or with its terminal (SIGHUP), is not resumed. Follow-ups for the driver to file: the SIGTERM/SIGHUP gap; a `--resume` rollback threshold after a week (`gave up` above 0, or a resumed driver not `alive` on the next tick); a failed resume (its `.exit` file non-zero) logged as such instead of only `resumed`; grh listing the job.
