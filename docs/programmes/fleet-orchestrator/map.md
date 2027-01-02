+++
status = "approved"
approved = "2026-12-06"
lane = "factory"
+++
# Fleet orchestrator

## Destination

Every programme drives itself with no person in the loop. A relais tick,
deterministic and outside any Claude session, is the driver of every
approved or standing, unpaused programme: it refills ticket sessions from
the frontier as slots free, frees and resumes dead sessions, and relays
stuck `next:` lines. A model runs only when an event needs judgement (a
ticket's report to fold into its map, a session that ended without one),
as one short fresh `claude -p` with that ticket as its context. Session
state comes from hooks, so nothing waits out a timer to learn it. The
person reads one daily digest, is paged only for what nothing else can
do, and holds a kill switch and a spend ceiling. An ADR replaces
ADR-0092's "starting a programme is the person's call".

The fleet keeps running with the laptop closed (added 2026-12-23, the
person). Two peer ticks drive it with no leader: one on the homelab, always
on, and one on the laptop while it is open. Both read one shared state
(claims, launch records, ledger, spend, the kill switch and the ceiling),
claim a ticket with a fenced lease before they start it, and start sessions
only on their own host's seats: the homelab tick in cluster actors, the
laptop tick on the Mac, so the Mac's CPU and RAM add seats only while it is
open. Work that would hold the Mac's slots starts in the cluster first
(t55's rule), and that rule stays deterministic: no model chooses a place.
Any repository the fleet drives, on GitHub or Forgejo, can start in an
actor.

## Notes

- Asked by the person on 2026-12-06: "an agent that is the orchestrator and
  babysits all Claude sessions", root sessions included.
- Re-charted 2026-12-06 at the person's request ("goal is full autonomy
  without human, no need for so many or so long timers, use the model
  efficiently, do not code what we do not need"). What changed:
  - The drive loop's steps 0 to 3 and 5 to 7 (watch, frontier, capacity,
    claim, launch, exit codes) are bookkeeping a model was executing from
    prose. The tick runs them; a model is called per event (t27). This
    drops the driver lease (t17), the long-lived headless driver and its
    200k relay (t18), the tick-starts-a-driver ticket (t22) and the `/loop`
    judge session (t24).
  - Sessions with a terminal attached are left to the person, so the
    clear-relay's outside submit (t20) is dropped.
  - Session state is read from hooks (t26) instead of transcript age and
    waits; t01 had read only signals from outside the process.
  - The pause tickets t13 to t15 are one ticket (t13).
  - The cluster tickets (t11, t12, t25) waited in `

2026-12-31: folded keen-silo (greenlift PR #1858, merged as e4ba9769b5; the ticket on origin/main reads closed). Reproduced on a scratch repository: git removes its lock files on SIGTERM and SIGINT, never on SIGKILL. Only `stranded`'s board fetch was SIGKILLed on the first signal; it now stops with SIGTERM and a kill 1 s later, with two tests. Filed from its leftovers, afk: [zen-canyon](zen-canyon-stranded-fetch-gives-an-interrupted-stop-its-own.md) (a `CommandEnd::Interrupted` variant; low review finding), [spicy-jar](spicy-jar-the-board-fetch-can-still-be-sigkilled-past-its.md) (the three paths that still SIGKILL the fetch) and [zen-knoll](zen-knoll-a-ctrl-c-of-a-slow-fetch-from-a-real-ssh-remote.md) (a real SSH remote). Past the Destination, filed in follow-ups: [unseen-cake](../follow-ups/unseen-cake-confirm-greensummit-main-tests-on-e4ba9769b5.md) (the `main-tests` run on e4ba9769b5; Out of scope). Nothing in Not yet specified changed. Its worktree `relais-wt-keen-silo` is the drive's reap, not a fold step.

2026-12-31: folded hazy-glider (greenlift PR #1756, merged as 66afc6fbf7; the ticket on origin/main reads closed). `KilledInTheInstall` kills the cutover job inside step 7 and checks the restart's revert; `scripts/greenlift-cutover.py` needed no change. Filed from its leftovers, afk: [sheer-belfry](sheer-belfry-killedintheinstall-points-home-at-the-temporary.md) (point `HOME` at the temporary home) and [heavy-barn](heavy-barn-check-a-real-kill-during-step-7-leaves-no-greenl.md) (a real kill's `greenlift install` child). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded hale-stag (greenlift PR #1763, merged as 4f385d5163; the ticket on origin/main reads closed). The suspected defect did not reproduce, so `fetch.rs` is unchanged; a pseudo-terminal test holds that a terminal Ctrl-C during an ssh fetch says only `interrupted`. Filed in follow-ups, afk: [spry-gem](../follow-ups/spry-gem-repair-red-main-test-macos-15-intel-at-4f385d516.md) (`test (macos-15-intel)` ended `failure` on the merge commit, which the session had not waited for). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded shrewd-spruce (greenlift PR #1766, merged as 65a2b6e88f; the ticket on origin/main reads closed). When a takeover claim times out, the drive reads the row back from the primary before it releases the claim and says `taken over from`, `was not taken over: the row still names` or `may have been taken over from` the old node and session; it says nothing when its own grant is not confirmed. Filed from its leftovers, afk: [sinewy-tavern](sinewy-tavern-a-claim-killed-between-its-grant-and-the-clear-k.md) (a claim killed between its grant and the clear leaves the row naming the old session), [kind-camera](kind-camera-run-the-shared-state-conformance-suite-on-the-de.md) (the conformance suite, its epoch case included, against the deployed primary) and [sparse-boot](sparse-boot-time-out-a-real-takeover-claim-on-the-deployed-p.md) (a real takeover claim timed out on the deployed primary). Past the Destination, filed in follow-ups: [spicy-igloo](../follow-ups/spicy-igloo-confirm-greensummit-main-tests-on-65a2b6e88f.md) (the `main-tests` run on 65a2b6e88f; Out of scope). The shrewd-spruce entry under Not yet specified now reads closed with its leftovers. The two low wording findings kept in its plan stay there. Its worktree `relais-wt-shrewd-spruce` is the drive's reap, not a fold step.

2026-12-31: folded cosmic-cart (greenlift PR #1784, merged as 2aed2f319a; the ticket on origin/main reads closed). A Ctrl-C during `greenlift programme launch` says at once that it stops after the current step, then releases any claim taken and exits 130 or 143; a repeat is recorded and the git step under way finishes first. Filed from its leftovers, afk: [misty-circle](misty-circle-a-launch-that-cannot-release-its-claim-keeps-its.md) (a failed release still deletes the launch record), [cosmic-parlor](cosmic-parlor-a-closed-stderr-cannot-panic-the-launch-s-claim.md) (a closed stderr during the claim hand-over or release) and [glib-cider](glib-cider-tidy-the-low-review-findings-of-the-launch-signa.md) (five low review findings left unfixed). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded brave-hazel (greenlift PR #1790, merged as 0aab993559; the ticket on origin/main reads closed). The reap, stranded pulls-cache, plan-holder and reclaim notes head every line through `headed_lines` in `check.rs`, each with its site's whole head, and the reap prints its note through `say`. Filed from its leftovers, afk: [inland-nest](inland-nest-a-head-holding-a-newline-splits-a-headed-note-li.md) (a head holding a newline or carriage return splits a headed line; Codex's medium plan finding), [blue-atlas](blue-atlas-reap-error-and-skipped-map-lines-head-every-line.md) (the reap's `{error}` print and `skipped_map` cause lines still print later lines bare), [sour-snail](sour-snail-stranded-and-reclaim-notes-survive-a-closed-stde.md) (the stranded and reclaim notes still panic on a closed stderr; the plan-holder notes via `say_notes` reuse the open [arctic-cave](arctic-cave-reap-path-eprintln-calls-panic-on-a-closed-stder.md)) and [snug-cymbal](snug-cymbal-feature-file-states-the-every-line-rule-for-note.md) (the feature file states the every-line rule only for map notes; low). The full suite on 0aab993559 was green but for `test (macos-15-intel)`, still running at the fold; nothing filed for it. Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-brave-hazel` is the drive's reap, not a fold step.

2026-12-31: folded heavy-barn (greenlift PR #1805, merged as ab881fd588; the ticket on origin/main reads closed). A real SIGKILL during step 7 leaves `greenlift install` running for its remaining seconds, and launchd does not restart the job. A restart inside that window can end `revert_failed`, because the orphan recreates `~/.local/state/greenlift` after the revert moved the state back; settings and plugins were intact. Filed from its leftovers, afk: [dusty-stag](dusty-stag-a-restarted-cutover-job-can-revert-while-a-kille.md) (the receipt names the install's process group, a restarted job waits for it, and the overlap case joins the scratch harness) and [wavy-stream](wavy-stream-can-an-orphaned-install-write-settings-json-afte.md) (research: whether a late `settings.json` write can land after the restore; not reproduced by heavy-barn). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded sheer-belfry (greenlift PR #1807, merged; the ticket on origin/main reads closed). `KilledInTheInstall` patches `HOME` to the temporary home beside `PATH` and pops each `cutover.OVERRIDES` variable; `revert` asserts a child process sees the temporary home and none of the overrides. Filed from its leftovers, afk: [direct-bud](direct-bud-killedintheinstall-env-check-reads-its-exit-stat.md) (the `env` check reads its exit status; low unix review finding). The advisory feature file for `scripts/test_greenlift_cutover.py` reuses the open [grand-lute](../follow-ups/grand-lute-no-feature-file-covers-the-cutover-scripts.md). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded arctic-cave (greenlift PR #1810, merged as 6b7d57429d; the ticket on origin/main reads closed). A hand-run `programme reap` with a closed stderr keeps its own exit status (130, 143, 0, 1 or 2) instead of 101: every stderr line on the reap path drops its write error (`ctx::say` in the CLI, `say_notes` and the top-level print included; `writeln!` in the two programme-crate lines), and `clippy::print_stderr` is denied there. Filed from its leftovers, afk: [handy-kernel](handy-kernel-one-closed-stderr-safe-say-helper-in-greenlift-p.md) (one shared closed-stderr-safe `say` helper in `greenlift-programme` for `reap.rs`, `worktree_budget.rs` and `claim/store.rs`; low). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded placid-bat (greenlift PR #1809, merged as 60723d9cc2; the ticket on origin/main reads closed). `features/stop-a-running-command.md` owns the stop signals of a command: the first signal, a repeat during a git read (the read's grace is cut short and its group killed) and a repeat with no read alive (the process ends by the signal); `crates/greenlift/tests/it/feature_map.rs` holds its seven `code:` rows. Filed from its leftovers, afk: [rosy-fennel](rosy-fennel-stop-a-running-command-wording-guarded-read-and.md) (two sentences of the feature file are slightly too broad; low), [keen-silo](keen-silo-programme-load-and-stranded-git-calls-sigkilled.md) (the first signal SIGKILLs the programme load's and `stranded`'s git calls, which may leave a lock file; not reproduced) and [brisk-lens](brisk-lens-second-signal-during-the-programme-load-s-git-re.md) (a second Ctrl-C during the load's git read can end greenlift and leave `git` running; not reproduced). The `make check` host gap is already [eerie-magpie](../follow-ups/eerie-magpie-greenlift-make-check-lint-tools-pins-greenspotte.md). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded kind-camera (greenlift PR #1813, merged as f2f3281771; the ticket on origin/main reads closed). shrewd-spruce's epoch case passes against the live `relais-primary` (`main-9d92332`, relais v0.124.0), run from a scratch client test: epochs 1 to 4 across a real 1801 s lapse, then 5 after a release; the whole suite passes on that build against a scratch database. Its test rows under repo key `conf-kind-camera-conformance-68014-0` stay on the primary, unread by any node. Filed from its leftovers, afk: [tame-shadow](tame-shadow-fabric-conformance-run-carries-the-epoch-case-af.md) (relais-fabric's `RELAIS_VERSION` moves to a relais tag carrying 65a2b6e88f, so its regular conformance run includes the epoch case; beside the open [ample-delta](../follow-ups/ample-delta-relais-fabric-pr-21-bump-conflicts-on-fabric-n-a.md)). The kind-camera entry under Not yet specified now reads closed with its leftover. Nothing moved to Out of scope.

2026-12-31: folded misty-circle (greenlift PR #1831, merged as 36449a1f21; the ticket on origin/main reads closed). When `greenlift programme launch` cannot release the claim it took for the new session, a store error from the release keeps that session's launch record, so the next drive pass frees the claim; the launch says the release could not be confirmed and names the `programme release … --session` command. Its leftovers: none; the run correction (`run-663edce655940-c252`, magnitude 0.1) is the commit already merged in the PR. Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded inland-nest (greenlift PR #1835, merged as e514068cf1; the ticket on origin/main reads closed). `headed_lines` escapes the control characters of the head through `holders::escaped`, so a directory name holding a line break cannot split a headed note line; a head without one prints as before. Filed from its leftovers, afk: [chalky-lodge](chalky-lodge-headless-reap-and-stranded-prints-escape-control.md) (the other `reap <slug>` and `stranded: <repo>` prints bypass `headed_lines` and print the raw name) and [nutmeg-bison](nutmeg-bison-note-bodies-escape-control-characters.md) (note bodies are split on line breaks but not escaped, so an ESC in a quoted path reaches the terminal raw). Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-inland-nest-head-newline` is the drive's reap, not a fold step.

2026-12-31: folded cosmic-parlor (greenlift PR #1836, merged as 4e993eb65d; the ticket on origin/main reads closed). A `programme launch` with a closed stderr no longer panics while it hands over or releases the ticket's claim: the lines `launch.rs` and `switch.rs` write before the release drop their write error under `clippy::print_stderr` denies, and six tests close stderr; `node.rs` needed no change. Filed from its leftovers, afk: [lush-monk](lush-monk-launch-lines-before-a-claim-release-survive-a-cl.md) (the lines in `repos.rs`, `host_place.rs`, `capacity.rs`, `disk_floor.rs` and the `claim`, `release` and `wait` commands, written while only the driver holds the claim). The session's final answer reached this fold only in part. Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded dusty-stag (greenlift PR #1840, merged as f9c1dfe26d; the ticket on origin/main reads closed). A restarted cutover job waits for the killed job's `greenlift install`, which runs in a session of its own behind a `/bin/sh` gate holding `install.lock`, before it reverts; the cutover receipt records that session before the install starts, and after 900 s the revert kills the holders. The `overlap` scratch case in `scripts/greenlift_cutover_scratch.py` ends `reverted`, not `revert_failed`. The session's final answer reached this fold only in part, so its leftovers are not read here and nothing is filed. Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded handy-kernel (greenlift PR #1848, merged as f750787a8d; the ticket on origin/main reads closed). `greenlift-programme` has one closed-stderr-safe `programme::say`; `claim/store.rs`, `reap.rs`, `worktree_budget.rs`, `repos.rs`, `herdr/open.rs` and `herdr/sweep.rs` print through it, `clippy::print_stderr` stays denied, and the closed-stderr tests in `programme_drive.rs` pass. Filed from its leftovers, afk: [bright-fiord](bright-fiord-programme-crate-eprintln-calls-left-panic-on-a-c.md) (the `eprintln!` calls in `disk_floor.rs`, `sweep_spawn.rs` and `reap/give_back.rs` still panic on a closed stderr; `disk_floor.rs` overlaps the open [lush-monk](lush-monk-launch-lines-before-a-claim-release-survive-a-cl.md)). The untested closed-stderr paths of the converted lines ride with bright-fiord's test. Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-handy-kernel` is the drive's reap, not a fold step.

2026-12-31: folded brisk-lens (greenlift PR #1850, merged as 7842a95308; the ticket on origin/main reads closed). A second Ctrl-C during a programme load's `git` no longer ends greenlift before that `git` is dead: each load `git` holds `interrupt::reading()`, the fetch cuts its 2 s grace on the repeat, and the wait for a failed fetch's stderr ends on it; three `a_second_ctrl_c_*` tests in `programme_drive.rs` cover it. `test (macos-15-intel)` on the merge commit passed, so the CI result it left open needs no ticket. Filed from its leftovers, afk: [pastel-bow](pastel-bow-a-killed-load-git-s-surviving-output-holder-keep.md) (a process holding a killed `git`'s output keeps the shared drain in `procs.rs` waiting up to 10 s or 15 s through Ctrl-C) and [ample-magnet](ample-magnet-a-second-signal-during-reap-reclaim-or-clone-git.md) (`reap`'s `run_process`, `reclaim` and `repos/clone` run `git` with no `reading()` guard; read from the code, not reproduced). Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-brisk-lens` is the drive's reap, not a fold step.

2026-12-31: folded rosy-fennel (greenlift PR #1852, merged as 4cae36825c; the ticket on origin/main reads closed). `features/stop-a-running-command.md` now says which reads are guarded (`stranded`'s opening fetch, board read, probe commands and the wait for a pull request's checks are killed at once) and that a session probe and its process group are killed at once while the rest of its session gets SIGTERM on Linux and macOS, survivors killed 500 ms after the stop. Its leftovers: none. Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded sour-snail (greenlift PR #1853, merged as 9bb142b2c8; the ticket on origin/main reads closed). `programme stranded` and `programme reclaim` keep their own exit status when stderr is closed: their notes print through a closed-stderr-safe say, not `eprintln!`, and the closed-stderr tests of `stranded` pass. Filed from its leftovers, afk: [shy-walrus](shy-walrus-tick-path-and-stranded-spawn-eprintln-calls-pani.md) (the tick path and `stranded/spawn.rs` still have `eprintln!` lines that panic on a closed stderr; it skips the lines the open [bright-fiord](bright-fiord-programme-crate-eprintln-calls-left-panic-on-a-c.md) and [lush-monk](lush-monk-launch-lines-before-a-claim-release-survive-a-cl.md) already own) and [ruddy-pirate](ruddy-pirate-feature-file-states-stranded-and-reclaim-keep-ex.md) (no `features/` file states the closed-stderr exit status of stranded and reclaim; low) and [tame-kite](tame-kite-size-tree-gate-warned-on-the-closed-stderr-push.md) (the `pre-push-greenspotter-size-tree` gate warned on its push, warn-only, and its cause was not read). The `greensummit/main-tests` check on 9bb142b2c8 is past the Destination and reuses the open follow-up [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md), listed under Out of scope. Nothing in Not yet specified changed. Its worktree `relais-wt-sour-snail` is the drive's reap, not a fold step.

2026-12-31: folded pearly-magnet (greenlift PR #1855, merged as daad95404a; the ticket on origin/main reads closed). The full suite on greenlift main at 4ebb1cac48 is green: CI run 52958940868 ended `conclusion: success`, all 14 jobs passed, no job left unstarted; no code changed. Its leftovers: none. Nothing in Not yet specified or Out of scope changed. Its worktree is the drive's reap, not a fold step.

2027-01-01: folded lush-monk (greenlift PR #1864, merged as 795454109190; the ticket on origin/main reads closed). Launch-side lines written while only the driver holds the claim now drop a closed-stderr write error: `repos.rs`, `host_place.rs`, `capacity.rs`, the `claim`, `release` and `wait` commands, `relaunch` and `exit_status`, under `clippy::print_stderr` denies on those modules and on `resolve_ticket_id`, with seven closed-stderr tests in `programme_launch.rs`. `disk_floor.rs`'s remaining `eprintln!` lines sit in `tick`, which runs before a pass claims, so they are not reachable under a claim; they stay with the open [bright-fiord](bright-fiord-programme-crate-eprintln-calls-left-panic-on-a-c.md), reused, not refiled. Nothing in Not yet specified or Out of scope changed.

2027-01-01: folded cedar-rose (greenlift PR #1868, merged as 80904711; the ticket on origin/main reads closed). Every stderr line of `capacity.rs`, `warn_unreadable_want` included, carries the `greenlift: ` head through the head functions in `drive/pass.rs`, also when its text spans lines; tests through the binary cover `programme capacity` and a drive pass with a broken `machine.toml` and an unreadable want record. Its leftovers are filed: `host_place.rs`'s raw `say` warnings during a ticket launch as [placid-cheese](placid-cheese-host-place-warnings-print-unprefixed-continuatio.md), and the unwaited `greensummit/main-tests` run on 80904711 as follow-ups [cozy-rabbit](../follow-ups/cozy-rabbit-confirm-greensummit-main-tests-on-80904711.md). Nothing in Not yet specified or Out of scope changed.

2027-01-01: folded still-chalk (greenlift PR #1869, merged as 7758d28059; the ticket on origin/main reads closed). A logout during the stop, drain or freeze phase of `scripts/greenlift-cutover.py` no longer ends the job `failed`. If the job got the signal too, it keeps its plist and phase, and the next login resumes the drain on the same deadline. If only the command was killed, the same process waits one poll and drains again, until the 12 h wall or `cancel`. The scratch harness has a `logout` case. No real logout was run. Filed from its leftovers, afk: [gamy-reef](gamy-reef-a-command-that-traps-the-logout-signal-still-end.md), for a command that traps the signal and exits non-zero before the job gets its own, which still ends `failed`. Past the Destination, filed in follow-ups: [woven-walnut](../follow-ups/woven-walnut-the-plugin-test-stamp-can-use-a-relais-run-s-who.md), because the `plugin-test` stamp took 3686 s and used up the relais run's budget. Two open follow-ups are reused, not refiled. The `greensummit/main-tests` check on 7758d28059 goes to [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md), still running at the fold. The missing feature file for the cutover scripts goes to [grand-lute](../follow-ups/grand-lute-no-feature-file-covers-the-cutover-scripts.md). Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-still-chalk` is the drive's reap, not a fold step.

2027-01-01: folded lavish-cactus (greenlift PR #1909, merged as 7e97ecdfac; the ticket on origin/main reads closed). One `programme drive --dry-run` against the deployed `relais-primary` (`main-9d92332`), from a private build of main at 2ab2552e23 on one probe node, printed `would launch t1 (salvage)` and the `salvage t1` line, never `held on the primary`, for a ticket whose ended session still held it; the lease, fleet row and beat were byte-identical afterwards, and the real pass then claimed and launched t1. The probe rows are pruned; no `--steal`. Its leftovers: none; the two harness problems it names (a pre-seeded branch, a second stand-in's worktree) were in the probe, not greenlift. The lavish-cactus entry under Not yet specified now reads closed; nothing moved to Out of scope.

2027-01-01: folded gamy-reef (greenlift PR #1920, merged; the ticket on origin/main reads closed). No `relais` or `greenlift` command the cutover job runs in stop, drain or freeze traps a logout signal (read from source at relais v0.125.0, greenlift v0.129.0 and main), so each dies of the signal and the job resumes; `scripts/greenlift-cutover.py` is unchanged, since reading a non-zero exit as an interruption would hide real failures. The `logout` scenario in `scripts/greenlift_cutover_scratch.py` gains a third part that signals the six commands with SIGTERM, SIGHUP and SIGINT; it runs by hand on macOS, not in CI. Filed from its leftovers, afk: [spiffy-fog](spiffy-fog-tidy-the-low-review-notes-of-the-cutover-logout.md) (three low review findings on the probe: `settle_for`'s discarded exit status, `coordinator_up` not waiting for a stopped coordinator, `probe`'s unused `settle=2` default). The missing feature file for the scratch script reuses the open [grand-lute](../follow-ups/grand-lute-no-feature-file-covers-the-cutover-scripts.md), not refiled. Nothing in Not yet specified or Out of scope changed.

## Not yet specified`
    until homelab agents-many-nodes an-t41 and homelab-offload t02 and t16
    landed; on 2026-12-17 the session path was charted as t55 to t58 (see
    there).
  - Dropped ids (t11, t12, t14, t15, t17, t18, t20, t22, t24, t25) are not
    reused.
- Read first: ADR-0092 (`decisions/docs/adr/0092-drive-is-the-only-mode.md`)
  and the "Drive a programme" section of `claude-plugin/skills/programme/SKILL.md`.
- What exists: on the laptop, the tick is `~/.local/bin/relais-tick-loop`,
  a supervised Python loop in a herdr pane that runs
  `relais programme tick --quiet` every 60 s (checked 2026-12-30,
  [old-gopher](old-gopher-find-what-drives-the-relais-tick-on-this-mac-wit.md)).
  No launchd job runs it, on purpose: macOS Local Network privacy keeps a
  launchd child from reaching the LAN API proxy (2026-12-11), so do not
  reinstall one with `relais install --watcher --write`; a machine setting
  `tick = "pane"` makes that command refuse. The tick's heartbeat is the mtime
  of `<state>/watch/last-tick`, an empty file; `actions.log` records only
  resumes and frees, so a quiet day adds no line. The tick started as the
  watcher of drive-only t22 (`relais programme watch --all --end-dead
  --resume`) and is what this map grows.
- A pause today is prose at the top of a map's `## Handoff` (the relais
  and decisions follow-ups drives are paused until homelab
  agents-many-nodes an-t41 closes). No tool reads it, so the tick cannot
  start a drive before [t13](t13-pause-key-and-resolver.md) lands.
- Load: on 2026-12-05 the laptop ran 14 claude processes at load 56 to
  332. `greengate slots` is the one capacity figure; no second load rule.
- Open follow-ups that sit in this space and stay where they are:
  follow-ups f68 (a failed resume is logged, SIGTERM'd drivers) and f69
  (launch status in the pane).

## Handoff

2026-12-31: folded [direct-bud](direct-bud-killedintheinstall-env-check-reads-its-exit-stat.md) (greenlift PR #1844, merged as 52d1a66e83; the ticket on origin/main reads closed). `KilledInTheInstall.revert` keeps the `env` result and asserts `returncode == 0`, with stderr as the message, before it filters stdout, so a failed `env` no longer passes the no-override check. Its leftovers were none: the advisory note that no feature file owns the cutover test path is the open [grand-lute](../follow-ups/grand-lute-no-feature-file-covers-the-cutover-scripts.md), reused, not refiled. Its worktree `relais-wt-direct-bud` is the drive's reap, not a fold step. Nothing in Not yet specified or Out of scope changed.

2026-12-30: brief-toad closed (PR #1676, merged as 1c6639dfad): every line `driven_slugs` prints about an unreadable map carries `greenlift: <slug>: `. Filed from its leftovers: [frank-rain](frank-rain-load-listed-notes-prefix-every-line-of-a-multi-l.md) and [tiny-falcon](tiny-falcon-drive-eprintln-calls-prefix-every-line-of-multi.md).

2026-12-27: alpine-ridge closed (PR #1528, merged as 3194d56d8a): a drive pass
stopped by SIGINT or SIGTERM during the stranded reads now reports
`skipped: interrupted`, with no fault-like line. Filed from its leftovers:
[lazy-cactus](lazy-cactus-a-release-that-exits-0-leaves-the-claim-live-to.md)
(afk; `programme release` exits 0, yet the claim reads live to the sweep and
`worktree finish`, which keeps the worktree `relais-wt-alpine-ridge`).
[trim-bird](trim-bird-ctrl-c-on-drive-and-drive-all-is-checked-under-a.md)
(afk; a Ctrl-C on `drive` and `drive --all` under a pseudo-terminal, which may
signal git too) and, in follow-ups,
[ruddy-reef](../follow-ups/ruddy-reef-confirm-main-tests-on-the-alpine-ridge-merge-pas.md)
(afk; the `main-tests` run for 3194d56d8a, none posted when it merged). Reused,
not filed: [sober-vessel](sober-vessel-signal-paths-of-a-drive-pass-have-tests.md)
(signal-path tests; the `programmes_of` notes path has no test, which fits its
subject) and [dainty-foal](../follow-ups/dainty-foal-the-closing-the-terminal-viewer-test-is-flaky.md)
(the flaky closing-the-terminal viewer test).

2026-12-27: cosmic-spring closed (PR #1526, merged as d16e0c36): the ceiling
mismatch warning prints as four lines of at most 80 columns, with
`greenlift orchestrator start` alone on its line; a test at the widest figures
fails on the old one-line text. Filed from its leftovers, in the relais
follow-ups map: [nutty-bull](../follow-ups/nutty-bull-the-ceiling-warning-test-has-two-similar-closure.md)
(afk; two similar closures in that test) and
[plumed-paddle](../follow-ups/plumed-paddle-check-the-ceiling-warning-on-a-real-terminal.md)
(afk; the warning seen on a real terminal, not run by the ticket).

2026-12-26: weary-bay closed (PR #1487, merged as b314dc1d): the four wildcard
forms flat-oyster left are answered on throwaway actors in the scratch atespace
`wb-probe`. A deeper name over `https` or `tlsPassthrough` is refused; IPv6
metadata and loopback literals are refused under `*`, and IPv6 names do not
resolve on this cluster; other clients are checked like curl; a random label
under a `*.<domain>` or `*` rule is forwarded upstream as a DNS query, so such a
rule is a DNS channel out. Full logging was restored and the probe objects
deleted. Nothing filed here: the `*.<domain>` DNS case is homelab follow-up
t215 (`t215-validate-actor-egresspolicy-before-apply`, open; reused, not
extended from this fold), and the untested name path and other ULA addresses
are homelab follow-up `fond-quiver` (open; reused). elated-bridle closed
2026-12-26 (the homelab actor templates mount the trust bundle).

2026-12-26: icy-deer closed (PR #1481, merged as 84e941c5): nodes sharing a
primary have one kill switch and one daily spend ceiling, through
`FleetSwitch` in `crates/greenlift/src/shared_state/switch.rs`; the sum of the
nodes' day spends trips it. Nodes on local state behave as in 0.125.0; nothing
has run against a live primary yet. Filed from its answer:
[loud-butter](loud-butter-a-shared-start-that-cannot-relock-exits-3.md)
(a shared `start` that cannot relock exits 3),
[elfin-magpie](elfin-magpie-a-raised-shared-ceiling-resets-every-node-s-step.md)
(a raised ceiling resets every node's step),
[cosmic-spring](cosmic-spring-the-ceiling-mismatch-warning-wraps-at-80.md)
(wrap the ceiling mismatch warning at 80 columns). All afk, low.

2026-12-27: elfin-magpie closed (PR #1538, merged as 87917a1e): a raised shared
ceiling makes every node measure its step again at its next tick. Filed from
its leftovers: [fabled-anvil](fabled-anvil-orchestrator-start-help-says-a-raise-resets-the.md)
(the `start --help` text on the reset), [tonal-pier](tonal-pier-a-node-lowering-its-ceiling-mid-tick-can-run-a-w.md)
(a node lowering its ceiling mid-tick, low) and [grown-hill](grown-hill-the-full-suite-on-main-after-the-raised-ceiling.md)
(the full suite on main at 87917a1e, which did not finish before the merge). All afk.

2026-12-26: noble-dingo closed (PR #1476, merged as b18ae50c): `reap --all`
has a test for each failure, a repository's failed listing (through the real
binary) and a checkout skipped for too many open files (a unit test, with the
per-repository listing now a parameter of `list_maps`); each fails when the
exit turns 0. Filed from its answer: relais follow-ups
[cozy-stag](../follow-ups/cozy-stag-main-tests-names-a-cancelled-leg-instead-of-no-s.md)
(afk; `greensummit/main-tests` read `no status computed (join failure)` when
one leg was cancelled and another failed).

2026-12-26: good-moon closed (PR #1472; homelab PR 2529, merged as
204a9bf76): a Role in `ate-system` (`pods` get and list, `pods/log` get)
bound to `relais/relais-coordinator` lets the coordinator read the egress
gateway log, byte for byte what the admin reads. The Role covers every pod's
log in `ate-system`, accepted: no live credential was found there, so a
secret must never ride in an actor's arguments. The read needs `--tail=-1`.
Nothing filed: the Loki full-disk leftover is homelab follow-up
`fabled-ginger-monitor-loki-disk-full`.

2026-12-26: t60 closed (PR #1434): a drive pass reads its launches and
frontier in process from the map it loaded, and git reads by object id are
asked once per drive. A `drive --all --dry-run` round over 34 maps went from
622 s to 427 s (2582 git calls, from 6149); the 120 s target is not reached.
Filed from its answer: [elite-wizard](elite-wizard-a-drive-round-takes-under-120-s.md)
(time the ~300 s outside git and cut the round under 120 s),
[sober-vessel](sober-vessel-signal-paths-of-a-drive-pass-have-tests.md)
(tests of the signal paths),
[huge-pond](huge-pond-the-root-resume-loop-stops-on-a-signal.md) (the root
resume loop stops on a signal),
[alpine-ridge](alpine-ridge-a-signal-reads-as-interrupted-in-driven-slugs-an.md)
(`driven_slugs` and `standing` wording on a signal),
[lofty-cable](lofty-cable-an-interrupted-programme-wait-prints-a-stopped-l.md)
(`programme wait` interrupted in its load),
[nimble-bamboo](nimble-bamboo-origin-project-mode-treats-a-stopped-read-as-unk.md)
(`origin_project_mode` on a stopped read); in relais follow-ups
[sienna-saddle](../follow-ups/sienna-saddle-drive-memo-and-naming-cleanups-from-t60.md)
(memo rule and naming cleanups, low). All afk.

2026-12-26: lemon-cave closed (PR #1387, released as v0.122.0; closing PR
#1399): `relais programme stranded` finishes a gone session's work before
the tick starts a ticket; live pass on 2026-12-25 over 7514 branches.
Filed from its answer: [ripe-orbit](ripe-orbit-the-stranded-pass-asks-again-on-an-unknown-merge.md)
(ask again on a GitHub `UNKNOWN` mergeability),
[mystic-snail](mystic-snail-a-refused-stranded-push-names-its-gate-and-cause.md)
(a refused push names its gate and cause),
[jade-ermine](jade-ermine-the-stranded-pass-keeps-its-error-causes.md)
(review findings: dropped error causes),
[giant-chapel](giant-chapel-the-stranded-listing-wraps-at-80-columns.md)
(wrap the listing at 80 columns),
[sable-copper](sable-copper-prove-the-stranded-pass-s-untried-paths-live.md)
(the first live merge, hold pages, the five refused pushes, and the paths
not checked by hand); in relais follow-ups
[novel-drawer](../follow-ups/novel-drawer-programme-watch-tests-fail-locally-pass-on-ci.md)
(`programme_watch` tests fail locally, pass on CI). All afk.

2027-01-01: folded placid-cheese (greenlift PR #1904, merged as 12616f6f6c; the ticket on origin/main reads closed). Every stderr line of `host_place.rs` goes through `tell_headed`, the later lines of a `machine.toml` parse error included. A binary test launches a ticket with such a file, and a source guard forbids raw stderr writes in that file. `relaunch` has no test of its own: it shares `host_place::ask`. Its leftover is filed in follow-ups as [fair-newt](../follow-ups/fair-newt-drive-head-functions-print-raw-control-character.md) (the drive's head functions do not escape other control characters; it predates the change, and the Rust and Unix reviewers raised it). Nothing in Not yet specified or Out of scope changed.

2026-12-24: bare-farm closed (PR #1360, merged as e54600c3): a drive pass
gives its programme the main checkout, so a worktree removed mid-pass no
longer fails the pass. Filed from its answer: [noble-dingo](noble-dingo-reap-all-exit-code-has-no-test-for-a-failed-list.md)
(afk; tests for `reap --all` exiting 1 on a failed listing or a skipped
checkout, relais). Open: t19, t47, t51, t56 to t60, t63 to t66, noble-dingo.

2026-12-23: t62 closed (PR #1283): on relais 0.116.0 the tick's hourly reap
writes `reap.log` with its header and each kept worktree's gate; t44's three
worktrees were already gone (swept 2026-12-16). Filed from its answer:
[bare-farm](bare-farm-pass-survives-removed-worktree.md) (a drive pass
survives a worktree removed mid-pass; afk); in relais follow-ups
[rainy-magpie](../follow-ups/rainy-magpie-brew-cleanup-old-relais.md)
(remove the 0.115.0 keg); in skills follow-ups t33 (greenharness/skills#142,
merged); in greenspotter follow-ups f10 (greenharness/greenspotter#103,
merged).

2026-12-23: the person added the laptop-closed goal to the Destination (two
peer ticks, homelab and laptop, no leader) and wound down homelab-offload;
its seven open tickets moved here (see Not yet specified). Next for that goal:
[lanky-bay](lanky-bay-two-ticks-share-one-fleet.md) (afk grilling, no
blocker), then zigzag-horse and dotted-hound; velvet-elder waits on t58.

2026-12-20: t49 closed (the tick appends reap's report to
`<state>/orchestrator/reap.log`, 256 KiB plus `reap.log.1`); t62 filed to
read that log after a live tick. t50 closed (PR #1241, merged as 58027369).
Filed from t50: t63 (one owner of the `prog/<slug>/` selection), t64 (an
end-to-end reap test with a fake probe), t65 (cap the probe stderr tail; the
plan's candidate-set wording), t66 (main's Windows check and the cli-probe
gate for #1241 and #1248). Open: t19, t47, t51, t56 to t60, t62 to t66.

2026-12-19, drained: nothing runs and nothing is ready. Closed since the
previous handoff: t52, t53, t54, t61 (and t55). `relais programme launches`
shows the ticket sessions' last outcomes.

Closed: t01 to t10, t13, t16, t21, t23, t26 to t46, t48, t49, t50, t52 to t55, t60, t61, t62.
Dropped (not reused): t11, t12, t14, t15, t17, t18, t20, t22, t24, t25. Once
installed, the tick drives every approved or standing, unpaused programme;
a model runs only per event (t27).

Held, with reasons:
- [t19](t19-session-notifier.md): hitl. The code is merged; the live proof
  waits on the person's Discord `sessions` webhook
  (`~/.config/relais/discord-sessions-webhook`, absent on 2026-12-17).
- [t47](t47-stranded-backlog-drains.md): afk. Blockers t45 and t46 are closed
  and the installed relais is 0.114.0, which holds both. Its last session
  held on "installed relais is 0.112.0", a stale hold; the next session
  updates that line first.
- [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md),
  [t56](t56-cluster-seats-in-capacity.md): afk, no blocker open, yet not
  ready. Cause found: each one's last session (51 b318f27c, 56 56427bce;
  t60's d0aaf979 too, which later closed on a relaunch) ended with no DONE or HELD line, the result an error, so the
  drive treats them as failed attempts. Read one session's transcript
  (`claude --resume <id>`) for the error, then relaunch; if both share
  it, it is one defect to file in follow-ups. (t49 had the same error on
  c35e8e46 and closed on a relaunch; t50 had it on 1b908071 and closed too.)
- [t57](t57-relais-runs-inside-an-actor.md): hitl. The actor image's relais
  grant (rebuild with `origin` set) needs the person's recorded yes.
- [t58](t58-drive-launches-into-the-cluster.md): the code is released in
  v0.125.0; the live proof waits on the person's `[drive.cluster.homelab]`
  entry (steps in its Handoff); [t59](t59-actor-launcher-for-any-forgejo-repo.md) waits on t58.

Steps only the person can run:
- Confirm the installed orchestrator job runs `programme tick` (t27). Not
  verified: no `relais orchestrator status` exists. If it is not running,
  run `relais orchestrator stop`, `relais install --watcher --write`, then
  `relais orchestrator start`.
- Create the Discord `sessions` webhook, write its URL to
  `~/.config/relais/discord-sessions-webhook` (mode 600), relaunch t19.
- Give or refuse t57's actor-image grant, then relaunch t57.
- Look at the two errored sessions above and clear the failed attempts so
  the drive relaunches them.

The programme stays `approved`, not `done`, until t19, t47, t51, t56 to
t59, t63 to t66 and the tickets filed since close.

Spend: the daily ceiling was lifted by the person on 2026-12-08 and
2026-12-09; t28 and t34 replace it with a graded budget once installed.

## Decisions so far

- t02, t04, t07 revised by the person on 2026-12-06 (see each
  Resolution's "Revised" part): the tick drives, a model runs per event,
  attached sessions are the person's, no load rule beside slots.

2026-12-30: folded dusty-anvil (PR #1700, closed; the ticket on origin/main reads closed). Filed oaken-ranch (a tick on unmigrated state sees no claims, `afk`) here, and in follow-ups merry-seal (macos-15-intel probe test red since 977b91e), topaz-foal (no feature file for paths.rs) and agile-stork (migrate --dry-run with a stopped orchestrator), all `afk`. The size-tree warning is already gifted-plum, reused. Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded old-gopher (greenlift PR #1702, merged as 30bcf0b7c8; the ticket on origin/main reads closed). The laptop's tick is the herdr-pane loop `~/.local/bin/relais-tick-loop`, not launchd, and the Notes now say so. Held for the person: [dulcet-dome](dulcet-dome-set-tick-pane-in-this-mac-s-machine-toml.md) (`tick = "pane"` in this Mac's `machine.toml`, so `relais install --watcher` refuses; `hitl`, since that file holds the trust grants). Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded exact-radish (greenlift PR #1708, merged as d6a8a27de8; the ticket on origin/main reads closed). The origin-read plan's notes on the `git failed in` prefix test read resolved by PR #1668, and `features/work-programme-tickets.md` says origin-read messages escape checkout paths and offer no command for a path that cannot be copied. Filed from its leftovers, afk: [onyx-hawk](onyx-hawk-unread-checkout-lists-drop-paths-containing-a-co.md) (`unread_env` drops checkout paths holding `:` from the children's unread lists; not reproduced) and, in follow-ups, [main-root](../follow-ups/main-root-a-timed-out-origin-read-s-git-error-prints-stder.md) (a timed-out read's `git_failed` prints git's stderr raw; beside the open stern-stork). Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-exact-radish` is the drive's reap, not a fold step.

2026-12-30: folded salty-harbor (greenlift PR #1731, merged as e8162d49f3; the ticket on origin/main reads closed). The job is `scripts/greenlift-cutover.py`, not armed; [shady-honey](shady-honey-arm-the-job-that-switches-this-mac-to-greenlift.md) arms it. Filed from its leftovers, afk: [hazy-glider](hazy-glider-test-a-cutover-revert-after-a-kill-during-the-pl.md) (revert after a kill during the plugin install) and [still-chalk](still-chalk-a-logout-during-the-cutover-drain-resumes-the-jo.md) (a logout during the drain ends the job `failed`), and in follow-ups [grand-lute](../follow-ups/grand-lute-no-feature-file-covers-the-cutover-scripts.md) (no feature file for the cutover scripts). The red `main-tests` is already in the repository inbox, and the worktree that cannot remove itself is already in follow-ups. Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded chalky-cactus (greenlift PR #1741, merged; the ticket on origin/main reads closed). Origin reads got their own ceiling of 64 from the same permit pool, so a healthy unlisted checkout after fewer hung ones is listed; ordinary git is unchanged. Filed from its Resolution, afk: [epic-star](epic-star-the-drive-s-list-still-stops-at-the-origin-ceili.md) (as many hung checkouts as the ceiling still spend the 30 s wall, and the checkouts after them are not listed on that pass). Its one leftover, the warn-only `greenspotter-size-tree` warning on the root-resume change, is already open as [gifted-plum](../follow-ups/gifted-plum-the-size-tree-push-gate-warned-on-the-root-resum.md) and reused, not filed again. Nothing in Not yet specified changed.

2026-12-30: folded murky-hearth (greenlift PR #1743, merged as e8e50fc9a3; the ticket on origin/main reads closed). A parked `prog/` branch whose launch failed is started again at the next pass (`tick::start_never_ran`), and a retry that fails no longer stops the map's other tickets from starting. Filed from its leftovers, afk: [dizzy-dome](dizzy-dome-a-launch-that-always-fails-gets-a-bounded-retry.md) (a bounded retry for drive launches, `holds-until:` in `drive/fleet.rs`), [lofty-bean](lofty-bean-a-failed-takeover-is-checked-on-the-live-primary.md) (the takeover-then-launch failure on the live primary, with no `--steal`) and [glad-rose](glad-rose-say-restart-s-real-pass-wording-is-tested.md) (the real-pass wording of `say_restart`, a low review finding left open). Its red `main` note (Windows, `a_queue_does_not_spend_the_work_budget`) reuses the open follow-up [smart-belfry](../follow-ups/smart-belfry-the-queue-work-budget-test-is-flaky-on-windows.md), not refiled, and is Out of scope. The murky-hearth entry under Not yet specified now reads closed with its three leftovers; no other fog changed.
2026-12-30: folded oaken-ranch (greenlift PR #1747, merged; the ticket on origin/main reads closed). `greenlift programme tick` and `drive`, `--dry-run` included, refuse a whole pass on unmigrated state with exit 3, writing nothing but the cap of an over-1 MiB `watch/launchd.err`; `doctor`'s `tick` line names it and `migrate` sets that log aside. Filed from its implementation review's one low finding left open, afk: [famed-rudder](famed-rudder-a-refused-tick-dry-run-leaves-a-large-launchd-er.md) (no test that a refused dry run leaves a large `launchd.err` untouched). Nothing in Not yet specified or Out of scope changed.
2026-12-31: folded famed-rudder (greenlift PR #1782, merged as ea3d51c1c7; the ticket on origin/main reads closed). A test holds that a refused `tick --dry-run` or `drive --all --dry-run` on unmigrated state leaves an oversized `watch/launchd.err` byte for byte; no product file changed. No leftovers. Nothing in Not yet specified or Out of scope changed.
2026-12-30: folded sure-lark (greenlift PR #1746, merged; the ticket on origin/main reads closed). After 250 ms waiting on the list's lock, `Repos::update` writes `greenlift: the list of repositories is in use; waiting up to 2 s` to stderr once, and the SIGINT listing test signals only once it sees that line (20 of 20 runs under 12 CPU burners). Filed from its Resolution, afk: [true-pirate](true-pirate-the-sigint-listing-test-holds-when-it-stalls-pas.md) (a test stalled more than about 1.7 s after the line still signals a drive that gave up the wait). Its warn-only `greenspotter-size-tree` warning, on files the change does not touch, reuses the open [gifted-plum](../follow-ups/gifted-plum-the-size-tree-push-gate-warned-on-the-root-resum.md). Its worktree `relais-wt-sigint-lock-wait` is the drive's reap, not a fold step. Nothing in Not yet specified or Out of scope changed.
2026-12-31: folded lofty-bean (greenlift PR #1785, merged as 8d20b1c773; the ticket on origin/main reads closed). On the deployed primary, a takeover whose launch was refused (no `claude` on PATH) left the row `running` with no session and its lease released, and the same node's next pass started the ticket again from its branch, `attempts` still 0; the peer stopped its own old session at its next pass. No `--steal`. Filed from its leftovers, afk: [pure-noodle](pure-noodle-prune-the-probe-rows-lofty-bean-left-on-the-prim.md) (prune the `probe:lofty-bean` rows and the two probe beats), [level-fork](level-fork-a-peer-starts-a-never-ran-row-named-for-another.md) (a peer with no session alive starts a never-ran row naming another node) and [sparse-daisy](sparse-daisy-a-takeover-whose-session-dies-at-once-on-the-pri.md) (a takeover whose session spawns then dies at once). The lofty-bean entry under Not yet specified now reads closed with its three leftovers; nothing moved to Out of scope.
2026-12-31: folded true-pirate (greenlift PR #1792, merged as d302a06318; the ticket on origin/main reads closed). `a_list_that_cannot_be_written_is_still_said_under_sigint` now signals a drive blocked on a FIFO, so no stall outlasts it; `a_held_list_lock_is_said_once` holds the lock lines with no signal. No product code changed; the CI mutation checker (`scripts/mutants_check.py`) now accepts tests in files directly under `tests/`. Not covered, decided-by: agent (ADR-0080), as the plan records: a signal that lands during the lock wait itself, since testing it would bring the race back. Filed from its leftovers, afk, in relais follow-ups: [primal-brick](../follow-ups/primal-brick-mutants-check-matches-tests-by-name-without-thei.md) (`scripts/mutants_check.py` in greenlift matches tests by name without their package). Its worktree `relais-wt-true-pirate` is the drive's reap, not a fold step. Nothing in Not yet specified changed.
2026-12-31: folded sparse-daisy (greenlift PR #1828, merged as 6e1e8a39b0; the ticket on origin/main reads closed). On the deployed primary, a takeover whose session exited 1 at once was released and started again from its branch by the same node's next pass, with no lease wait and no model run; the death counts one hold, so a second death goes to a judgement run (read from a dry run). The probe rows are pruned. No `--steal`. Filed from its leftovers, afk: [mighty-elder](mighty-elder-a-drive-dry-run-says-held-on-the-primary-for-a-t.md) (a dry run printed `salvage t1` then `idle: 1 ready, held on the primary` for a ticket the real pass started) and [dapper-bell](dapper-bell-a-takeover-with-no-pushed-branch-whose-session-d.md) (a takeover with no pushed branch whose session dies at once). Its worktree `relais-wt-sparse-daisy` is the drive's reap, not a fold step. The sparse-daisy entry under Not yet specified now reads closed with its two leftovers; nothing moved to Out of scope.
2027-01-01: folded dapper-bell (greenlift PR #1859, merged as 4c7abeeccf; the ticket on origin/main reads closed). On the deployed primary, a takeover with no pushed branch whose session died at once was not restarted: the next pass released the claim and started a judgement run, and after 3 failed runs held the ticket (`ticket_held`, `pushed: null`); the peer stopped its own old session but did not take the ticket over. The probe rows are pruned. No `--steal`. Filed from its leftovers, afk: [steely-cocoon](steely-cocoon-a-refused-report-names-a-local-branch-the-checko.md) (a refused report names local branch `prog/r1/t1` that the checkout lacks, `drive/fleet.rs:1074`) and [zesty-ladder](zesty-ladder-a-hold-recorded-on-one-node-leaves-the-row-runni.md) (a hold recorded on one node leaves the primary's row `running` there with a released lease, so a peer cannot see it held nor take it over). Its worktree `relais-wt-dapper-bell` is the drive's reap, not a fold step. The dapper-bell entry under Not yet specified now reads closed with its two leftovers; nothing moved to Out of scope.
2027-01-01: folded steely-cocoon (greenlift PR #1894, merged as ffb4a45a6b; the ticket on origin/main reads closed). A refused report names the local `prog/` branch only when the checkout holds it (`Pass::holds_local_branch`), says nothing is left unpushed when it does not, and says the checkout is unread when git cannot answer; test `a_refused_report_names_the_local_branch_only_when_the_checkout_holds_it`. Filed from its leftovers, afk: [peachy-onion](peachy-onion-the-steely-cocoon-plan-s-code-review-line-lacks.md) (the plan's `## Code review` line needs its repository prefix), [turbid-fox](turbid-fox-the-no-branch-wording-is-tested-only-on-a-missin.md) (the no-branch wording is inferred from a missing ref, not tested on a detached HEAD), [ornate-rattle](ornate-rattle-a-real-greenlift-programme-drive-run-checks-the.md) (a real `programme drive` run of the wording) and [secure-acorn](secure-acorn-the-full-greenlift-test-suite-runs-on-main-after.md) (the full suite on the merged tree). Nothing in Out of scope changed.
2027-01-02: folded ornate-rattle (greenlift PR #1943, merged; the ticket on origin/main reads closed). A real `greenlift programme drive p --dir . --dry-run` on a scratch map printed all three refused-report wordings, with and without `--dry-run`; the fence marker was written by hand, so the line says `on another holder`. One case does not hold: a branch whose ref file is at mode 000 was reported as absent. Filed from its leftovers, afk: [rare-shield](rare-shield-a-branch-whose-ref-file-cannot-be-read-is-report.md) (`holds_local_branch` reads git's exit 1 for an unreadable or garbage ref as "branch absent"). Its worktree `relais-wt-ornate-rattle` is the drive's reap, not a fold step. Nothing in Not yet specified or Out of scope changed.
2027-01-02: folded peachy-onion (greenlift PR #1947, merged as 2f39f4d9cc; the ticket on origin/main reads closed). The plan's `## Code review` line reads `- relais: backend, lang:rust`; on a scratch copy of PR #1894's head the review brief reads the profiles as declared, where the old line read `not declared`. Filed from its leftovers, afk: [vital-carrot](vital-carrot-run-the-backend-and-lang-rust-code-reviews-on-th.md) (the backend and lang:rust profile reviews of the code PR #1894 merged). Nothing in Not yet specified or Out of scope changed.
2027-01-02: folded secure-acorn (greenlift PR #1948, merged; the ticket on origin/main reads closed). The full suite on ffb4a45a6b is not green in CI (run 53118703118): one Windows test, `an_agent_that_never_stops_ends_at_the_wall_timeout`, failed; no failure traces to PR #1894. A detached local run failed six signal tests that all pass in the foreground. No ticket filed: its leftovers extend open follow-ups [nice-fiddle](../follow-ups/nice-fiddle-relaunch-sigint-tests-need-the-signal-reset-a-de.md) (two more SIGINT-ignored tests), [speedy-monk](../follow-ups/speedy-monk-the-native-wall-timeout-test-ends-on-its-work-bu.md) (the Windows failure) and [violet-bluff](../follow-ups/violet-bluff-a-second-ctrl-c-ends-the-wait-for-a-killed-read.md) (red main at 2f39f4d). Nothing in Not yet specified or Out of scope changed.

## Not yet specified

- The cluster as a second target was charted on 2026-12-17, at the person's
  request: an-t42 proved a ticket session in a cluster actor, and actor
  liveness exists (an-t49, f165), so it no longer waits on homelab-offload
  t02 and t16, which are about relais worker runs in pods. Tickets:
  [t55](t55-which-sessions-start-in-the-cluster.md) (which sessions go and
  how a launch picks its place),
  [t56](t56-cluster-seats-in-capacity.md) (cluster seats in `capacity`, was
  t11), [t57](t57-relais-runs-inside-an-actor.md) (relais runs inside an
  actor, was t12 and an-t33; hitl for the image grant) and
  [t58](t58-drive-launches-into-the-cluster.md) (the tick launches into the
  cluster, proven on a real ticket) and
  [t59](t59-actor-launcher-for-any-forgejo-repo.md) (the actor launcher for
  any Forgejo repository).
- The laptop closed (Destination, second paragraph; charted 2026-12-23 at
  the person's request, replacing "a tick in a pod, was t25"):
  [lanky-bay](lanky-bay-two-ticks-share-one-fleet.md) (closed, ADR-0122; its build
  tickets: [svelte-flock](svelte-flock-the-primary-holds-the-fleet-s-shared-rows.md)
  (closed; relais v0.124.0, the deployed primary serves the rows; its leftovers:
  [tough-jar](tough-jar-the-homelab-tick-has-an-operator-identity-on-the.md), the
  homelab tick's operator identity, and
  [dark-cliff](dark-cliff-the-primary-prunes-fleet-rows-and-audit-past-1-m.md),
  pruning the rows (closed, PR #1535; its leftovers:
  [square-torch](square-torch-the-primary-keeps-a-retention-rule-for-audit-row.md)
  (closed, greenlift PR #1570, relais-fabric #33; ticketless audit expires after
  7 days; released in fabric.9, see [grim-cork](grim-cork-release-relais-fabric-with-the-batched-prune-and.md)),
  [unbent-moth](unbent-moth-relais-primary-resolves-on-the-mac-through-the-s.md)
  (closed, greenlift PR #1571; the Mac resolves the primary's name to
  192.168.1.166 with nothing pinned),
  [famed-cup](famed-cup-the-primary-s-containers-take-one-lock-around-th.md)
  (closed, greenlift PR #1568, relais-fabric #32; released in fabric.9, see
  [grim-cork](grim-cork-release-relais-fabric-with-the-batched-prune-and.md);
  its leftover: [gentle-lens](gentle-lens-relais-fabric-s-schema-start-up-line-names-the-p.md),
  the start-up line names the Postgres cause; closed, relais-fabric #39, released by
  [dual-circle](dual-circle-release-relais-fabric-with-the-schema-line-namin.md)),
  [ample-crate](ample-crate-the-prune-deletes-in-bounded-batches-when-a-back.md))),
  [homey-quill](homey-quill-each-tick-claims-a-ticket-on-the-primary-before.md)
  (closed, PR #1491; its leftovers, before any node goes `external`:
  [glassy-silo](glassy-silo-a-same-holder-second-claim-raises-the-epoch-on-a.md)
  (closed, greenlift PR #1564; the epoch rises 1 to 2 on a real primary, so it
  no longer holds back `external`), the real-primary check fine-armor (closed,
  PR #1543) left,
  [flat-candle](flat-candle-renew-answering-lost-drops-the-lease-it-resumed.md)
  (its leftover [homely-frost](homely-frost-a-lapsed-hold-resumes-and-releases-with-its-epoc.md),
  closed, greenlift PR #1604: a lapsed hold resumes and releases with its
  epoch on the real primary; its leftover:
  [bold-branch](bold-branch-relais-fabric-s-client-matches-resourceid-decisi.md),
  the fabric client's `ResourceId::Decision` arms, before any node goes `external`),
  [frugal-ermine](frugal-ermine-a-failed-release-keeps-the-pass-s-hold.md),
  [upper-bee](upper-bee-tick-exits-3-only-when-its-watch-succeeded.md),
  [flat-cradle](flat-cradle-the-pass-summary-names-each-wait-reason.md) and
  [proper-cocoa](proper-cocoa-placement-builds-each-peer-s-repo-map-once.md)),
  [jade-grouse](jade-grouse-a-lapsed-lease-is-taken-over-and-the-old-session.md)
  (closed, greenlift PR #1634; its leftovers:
  [firm-flower](firm-flower-the-fence-s-already-ended-branch-is-worded-by-ca.md) and
  [rural-nectar](rural-nectar-the-takeover-command-runs-end-to-end-under-a-sha.md)
  (closed, greenlift PR #1685; run on the deployed primary, the takeover now
  takes a ticket with a pushed branch; its leftovers:
  [honest-angel](honest-angel-a-retaken-ticket-s-old-worktree-takes-in-the-pus.md),
  [murky-hearth](murky-hearth-a-takeover-whose-launch-fails-is-retried-at-the.md)
  (closed, greenlift PR #1743; a parked branch whose launch failed is started
  again at the next pass; its leftovers:
  [dizzy-dome](dizzy-dome-a-launch-that-always-fails-gets-a-bounded-retry.md)
  (closed, greenlift PR #1781; a failed drive launch counts as a hold against
  `HOLD_CAP`; its leftovers:
  [lanky-dingo](lanky-dingo-a-launch-that-cannot-be-spawned-is-tested.md)
  (closed, greenlift PR #1833) and
  [jolly-bale](jolly-bale-the-failstolaunch-fake-s-cut-is-a-plain-bool.md)
  (closed, greenlift PR #1820; `FailsToLaunch::cut` is a plain `bool`, and the
  full suite on main is [pearly-magnet](pearly-magnet-the-full-greenlift-suite-on-main-at-4ebb1cac48-p.md))),
  [lofty-bean](lofty-bean-a-failed-takeover-is-checked-on-the-live-primary.md)
  (closed, greenlift PR #1785; on the deployed primary a refused takeover
  launch is started again at the next pass; its leftovers:
  [pure-noodle](pure-noodle-prune-the-probe-rows-lofty-bean-left-on-the-prim.md)
  (closed, greenlift PR #1823; lofty-bean's probe lease and fleet row are gone from the primary),
  [level-fork](level-fork-a-peer-starts-a-never-ran-row-named-for-another.md)
  (closed, greenlift PR #1821; on the deployed primary a peer with no session
  on the ticket starts a never-ran row naming another node at its next pass;
  its leftover:
  [sharp-orchid](sharp-orchid-cut-a-relais-release-that-holds-murky-hearth-s-f.md)) and
  [sparse-daisy](sparse-daisy-a-takeover-whose-session-dies-at-once-on-the-pri.md)
  (closed, greenlift PR #1828; on the deployed primary a takeover whose session
  dies at once is salvaged from its branch by the next pass, once; its leftovers:
  [mighty-elder](mighty-elder-a-drive-dry-run-says-held-on-the-primary-for-a-t.md)
  (closed, greenlift PR #1875; a dry run reads an ended session's hold as given
  back, as the real pass does; its leftovers:
  [lavish-cactus](lavish-cactus-a-dry-run-on-the-deployed-primary-says-would-lau.md)
  (closed, greenlift PR #1909; on the deployed primary the dry run says
  `would launch` and `salvage`, writes nothing, and the real pass starts the
  ticket) and
  tender-beam (closed, greenlift PR #1911; the test asserts `t1`'s claim; its leftover:
  [stoic-bobcat](stoic-bobcat-tear-down-the-tender-beam-ticket-worktree-and-it.md),
  the worktree teardown)) and
  [dapper-bell](dapper-bell-a-takeover-with-no-pushed-branch-whose-session-d.md)
  (closed, greenlift PR #1859; with no pushed branch the next pass releases the
  claim and starts a judgement run, held after 3 failed runs; its leftover:
  [zesty-ladder](zesty-ladder-a-hold-recorded-on-one-node-leaves-the-row-runni.md)))) and
  [glad-rose](glad-rose-say-restart-s-real-pass-wording-is-tested.md)),
  [shrewd-spruce](shrewd-spruce-a-timed-out-takeover-claim-still-names-the-node.md)
  (closed, greenlift PR #1766; a timed-out takeover claim reads the row back
  and names the node and session it took from; its leftovers:
  [sinewy-tavern](sinewy-tavern-a-claim-killed-between-its-grant-and-the-clear-k.md)
  (closed, greenlift PR #1817; a drive finishes the clear under a lost grant, and
  its leftover: [mystic-rabbit](mystic-rabbit-a-timed-out-takeover-whose-row-cannot-be-read-ba.md)
  (closed, greenlift PR #1861; a timed-out takeover whose row cannot be read back
  keeps its hold and deletes its claim file; its leftover:
  [cosmic-cairn](cosmic-cairn-time-out-a-takeover-claim-whose-row-cannot-be-re.md)
  (closed, greenlift PR #1901; one real takeover claim timed out on the deployed
  primary kept its hold, left no claim file, and a peer started the ticket; its
  leftover: [gold-sloth](gold-sloth-a-claim-killed-between-writing-and-renaming-leav.md),
  a claim killed between writing and renaming leaves its staging file)),
  [kind-camera](kind-camera-run-the-shared-state-conformance-suite-on-the-de.md)
  (closed, greenlift PR #1813; the epoch case passes on the live primary; its
  leftover: [tame-shadow](tame-shadow-fabric-conformance-run-carries-the-epoch-case-af.md)) and
  [sparse-boot](sparse-boot-time-out-a-real-takeover-claim-on-the-deployed-p.md)
  (closed, greenlift PR #1822; a real takeover claim timed out on the deployed
  primary prints `taken over from` on stderr, in the timeout error's tail only
  when the claim had printed it itself)),
  [sheer-grove](sheer-grove-the-old-node-says-report-refused-and-lease-lost.md))),
  [steep-quail](steep-quail-an-ended-session-is-folded-once-by-either-tick.md) and
  [icy-deer](icy-deer-one-kill-switch-and-one-spend-ceiling-for-both-t.md)
  (closed; one switch and one ceiling for nodes sharing a primary)),
  [zigzag-horse](zigzag-horse-homelab-runs-a-tick.md) (the homelab runs its tick),
  [dotted-hound](dotted-hound-laptop-tick-joins-and-leaves.md) (the laptop tick joins and
  leaves across a sleep) and
  [velvet-elder](velvet-elder-actor-launcher-for-github-repos.md) (the actor launcher for
  GitHub-hosted repositories, beside t59).
- Moved from homelab-offload on 2026-12-23, when it wound down (a session in
  an actor is this map's now, so its sandbox and spend are too):
  [broad-poppy](broad-poppy-actor-image-shared-state-primary.md) (an actor's spend reaches
  the shared counter, held on relais-fabric's spend slice; was t48, and lanky-bay
  builds on it), and the actor denials work: [good-moon](good-moon-coordinator-reads-gateway-log.md)
  (closed; the coordinator reads the gateway log),
  [azure-shore](azure-shore-actor-denials-typed-and-loud.md),
  [sylvan-wheel](sylvan-wheel-actor-denials-feature-file.md) (were t63, t65 and t66).
- Left by the fold of [fine-armor](fine-armor-a-hand-over-past-its-deadline-writes-no-row.md)
  (closed, PR #1543): [solar-turtle](solar-turtle-shared-state-tick-rs-and-fake-rs-get-an-owning-f.md)
  (the shared-state files get an owning feature file) and
  [bare-tent](bare-tent-the-late-hand-over-s-resolution-wording-a-review.md)
  (closed, PR #1561; the Resolution names the three steps the flag guards).

## Out of scope

- Past the Destination, found by true-pirate's closure (closed, greenlift PR
  #1792): the mutation checker's test matching in greenlift is CI code, not
  drive work. Filed as relais follow-up
  [primal-brick](../follow-ups/primal-brick-mutants-check-matches-tests-by-name-without-thei.md).
- Past the Destination, found by rapid-walrus's closure (closed, greenlift PR
  #1776): the `greensummit/main-tests` status on main at 1ac4ce4b69 is repo CI
  housekeeping, not drive work. Filed as relais follow-up
  [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md).
- Past the Destination, found by sour-snail's closure (closed, greenlift PR #1853): the `greensummit/main-tests` status on main at 9bb142b2c8 is repo CI housekeeping, not drive work. It is the same check as the open follow-up [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md), which is not refiled here.
- Past the Destination, found by bright-fiord's closure (closed, greenlift PR #1883): the `greensummit/main-tests` run on main at b81dcb12c4 is repo CI housekeeping, not drive work. It reuses the open follow-up [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md), not refiled here.
- Past the Destination, found by chalky-cactus's closure (closed, greenlift PR
  #1741): the warn-only `greenspotter-size-tree` gate on the root-resume change
  is repo code-size housekeeping, not drive work. Filed as relais follow-up
  [gifted-plum](../follow-ups/gifted-plum-the-size-tree-push-gate-warned-on-the-root-resum.md).
- Past the Destination, found by keen-silo's closure (closed, greenlift PR #1858): the `greensummit/main-tests` run on main at e4ba9769b5 is repo CI housekeeping, not drive work. Filed as relais follow-up [unseen-cake](../follow-ups/unseen-cake-confirm-greensummit-main-tests-on-e4ba9769b5.md).
- Past the Destination, found by ruddy-pirate's closure (closed, greenlift PR #1878): the full `greensummit/main-tests` run on main at 2698ea1ceb, still running when the session finished, is repo CI housekeeping, not drive work. Filed as relais follow-up [spunky-pond](../follow-ups/spunky-pond-confirm-greensummit-main-tests-on-2698ea1ceb.md).
- Past the Destination, found by ruddy-pirate's closure (closed, greenlift PR #1878): the `lint` job cancelled on main at 8301299, which the inbox raised, is repo CI housekeeping, not drive work. Filed as relais follow-up [ardent-pepper](../follow-ups/ardent-pepper-confirm-greenlift-main-lint-on-8301299-after-a-c.md).
- Past the Destination, found by vacant-harp's closure (closed, greenlift PR #1937): the warn-only `greenspotter-size` warning on `procs.rs` (grew past 200 lines in 30 days) is repo code-size housekeeping, not drive work. Filed as relais follow-up [fond-owl](../follow-ups/fond-owl-procs-rs-and-stranded-repository-rs-grew-past-20.md). The `greensummit/main-tests` run on d4f830d9fc is the same check as the open follow-up [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md), which is not refiled here.
- Past the Destination, found by curly-yarn's closure (closed, greenlift PR #1941): a Ctrl-C of a hand-run view (`programme list`, `check`, `waits`) during the load fetch's ref writes can still leave a ref lock, since those views defer no signal; it concerns a person's own command, not the drive. Filed as relais follow-up [tall-bamboo](../follow-ups/tall-bamboo-a-ctrl-c-of-programme-list-check-or-waits-can-le.md).
- Sessions of other agents than Claude Code (Codex, local models).
- Supervisors for Windows hosts, or Linux hosts outside the cluster: the
  Mac and the homelab cluster are the places a tick runs.
- A long-lived Claude session that supervises the fleet.
- Removing the old relais 0.115.0 Homebrew keg on this Mac: a host chore, not a
  tick job. Filed as relais follow-up
  [rainy-magpie](../follow-ups/rainy-magpie-brew-cleanup-old-relais.md).
- Repository housekeeping after PR #1543: the greenlift full-suite check on
  main and removing the finished fine-armor worktree are not drive work. Filed
  as relais follow-ups [legal-pearl](../follow-ups/legal-pearl-the-full-suite-on-main-after-1543-is-green-or-na.md)
  and [tame-ribbon](../follow-ups/tame-ribbon-remove-the-fine-armor-worktree-once-its-session.md).
- Rechecking the primary's name on the Mac after unbent-moth (closed, PR
  #1571): after a restart, and away from the home network, are host checks,
  not drive work. Filed as relais follow-ups
  [elite-peach](../follow-ups/elite-peach-relais-primary-resolves-on-the-mac-after-a-resta.md)
  and [supple-button](../follow-ups/supple-button-relais-primary-resolves-on-the-mac-away-from-hom.md)
  (hitl: the Mac on another network).
- Past the Destination, found by grim-cork's closure (closed, PR #1576): the
  bot's version bump in relais-fabric and the pointer plans' status are repo
  housekeeping, not drive work. Filed as relais follow-ups
  [ample-delta](../follow-ups/ample-delta-relais-fabric-pr-21-bump-conflicts-on-fabric-n-a.md)
  and [glossy-dory](../follow-ups/glossy-dory-the-pointer-plans-in-relais-fabric-and-homelab-s.md).
- Past the Destination, found by true-donkey's closure (closed, greenlift PR
  #1602): the `greensummit/main-tests` status on main at a10f062f is repo CI
  housekeeping, not drive work. Filed as relais follow-up
  [poised-peach](../follow-ups/poised-peach-confirm-greensummit-main-tests-on-main-at-a10f06.md).
- Past the Destination, found by cool-pagoda's closure (closed, greenlift PR
  #1607): the full test suite on greenlift main at 6edaa02806 is repo CI
  housekeeping, not drive work. Filed as relais follow-up
  [brainy-carrot](../follow-ups/brainy-carrot-confirm-greenlift-main-tests-on-main-at-6edaa028.md).
- Past the Destination, found by huge-pond's closure (closed, greenlift PR
  #1621): the warn-only `pre-push greenspotter-size-tree` gate on its land is
  repo CI housekeeping, not drive work. Filed as relais follow-up
  [gifted-plum](../follow-ups/gifted-plum-the-size-tree-push-gate-warned-on-the-root-resum.md).
- Past the Destination, found by jade-ermine's closure (closed, greenlift PR
  #1645): the full test suite on greenlift main at 381c9ed365 is repo CI
  housekeeping, not drive work. Filed as relais follow-up
  [useful-pixie](../follow-ups/useful-pixie-confirm-greenlift-main-tests-on-main-at-381c9ed3.md).
- Past the Destination, found by jade-ermine's closure (closed, greenlift PR
  #1645): the greenspotter size warnings on `migrate/mod.rs` and the scripts
  directory are repo housekeeping, not drive work. Reused the open relais
  follow-up [avian-hawk](../follow-ups/avian-hawk-size-warnings-on-migrate-and-actor-denials-and-s.md).
- Past the Destination, found by mellow-fox's closure (closed, greenlift PR
  #1648): the full test suite on greenlift main at 446b667f29 is repo CI
  housekeeping, not drive work. Filed as relais follow-up
  [kindly-bakery](../follow-ups/kindly-bakery-confirm-greenlift-main-tests-on-main-at-446b667f.md).
- Past the Destination, found by urban-hound's closure (closed, greenlift PR
  #1662): the `test (macos-15-intel)` job of run 52645333316 on main at
  7f53bf0380 is repo CI housekeeping, not drive work. Filed as relais follow-up
  [brisk-sand](../follow-ups/brisk-sand-confirm-greenlift-test-macos-15-intel-on-main-at.md).
- Past the Destination, found by close-gander's closure (closed, greenlift PR
  #1666): the size gate that warned on its first land, and which function it
  flags, is repo CI housekeeping, not drive work. Filed as relais follow-up
  [mellow-shield](../follow-ups/mellow-shield-close-gander-s-land-warned-on-the-size-gate-and.md).
- Past the Destination, found by muddy-ermine's closure (closed, greenlift PR
  #1671): the `greensummit/main-tests` status on main at 333190b7bc is repo CI
  housekeeping, not drive work. Filed as relais follow-up
  [wired-bottle](../follow-ups/wired-bottle-confirm-greensummit-main-tests-on-333190b7bc.md).
- Past the Destination, found by rapt-pocket's closure (closed, greenlift PR
  #1670): the `greencrag check` findings on main, two `code-overlap` errors on
  `crates/greenlift-view/src/tui` and five `after-malformed` warnings in
  `features/work-programme-tickets.md`, are feature-file lint, not drive work.
  Reused the open relais follow-ups
  [cobalt-pagoda](../follow-ups/cobalt-pagoda-greencrag-check-overlap-on-greenlift-view-tui.md)
  and [peachy-oak](../follow-ups/peachy-oak-after-malformed-graph-bullets-in-work-programme.md).
- Past the Destination, found by mild-goat's closure (closed, greenlift PR
  #1683): raw-fabric's runbook, which still pastes the migrate and install
  steps the one-shot job now does, is the relais-modularise host runbook, not
  this map's drive work. Filed as relais follow-up
  [happy-palm](../follow-ups/happy-palm-raw-fabric-s-runbook-follows-the-one-shot-job.md).
- Past the Destination, found by tiny-falcon's closure (closed, greenlift PR
  #1728): the command's own top-level `greenlift: {e}` print in `cli/mod.rs` is
  the CLI's error output, not drive work. Filed as relais follow-up
  [pure-flute](../follow-ups/pure-flute-top-level-command-error-prints-unprefixed-contin.md).
- Past the Destination, found by murky-hearth's closure (closed, greenlift PR
  #1743): the Windows red on main since f6c570d, `runner::tests::budgets::a_queue_does_not_spend_the_work_budget`,
  is repo CI housekeeping, not drive work. Reused the open relais follow-up
  [smart-belfry](../follow-ups/smart-belfry-the-queue-work-budget-test-is-flaky-on-windows.md),
  not refiled.
- Past the Destination, found by ashen-garlic's closure (closed, greenlift PR
  #1751): the full greenlift suite on main at 1d6690d3da is repo CI
  housekeeping, not drive work. Filed as relais follow-up
  [happy-thorn](../follow-ups/happy-thorn-confirm-greenlift-main-tests-on-main-at-1d6690d3.md).
- Past the Destination, found by wiry-plaza's closure (closed, greenlift PR
  #1753): the full greenlift suite on main at c4e0157a59 is repo CI
  housekeeping, not drive work. Filed as relais follow-up
  [sleepy-cocoon](../follow-ups/sleepy-cocoon-confirm-greenlift-main-tests-on-main-at-c4e0157a.md).
- Past the Destination, found by shrewd-spruce's closure (closed, greenlift PR
  #1766): the `greensummit/main-tests` run on main at 65a2b6e88f is repo CI
  housekeeping, not drive work. Filed as relais follow-up
  [spicy-igloo](../follow-ups/spicy-igloo-confirm-greensummit-main-tests-on-65a2b6e88f.md).
- Past the Destination, found by spicy-jar's closure (closed, greenlift PR #1887): the greenspotter push gates on that change passed only under warn, so they were not attested locally, and the full `cargo test -p greenlift` run was left to CI. That is repo CI housekeeping, not drive work. Filed as relais follow-up [silver-weasel](../follow-ups/silver-weasel-the-greenspotter-push-gates-on-the-board-fetch-c.md).
- Past the Destination, found by plucky-jar's closure (closed, greenlift PR #1905): the `greensummit/main-tests` run on 7057a1be4e is repo CI housekeeping, not drive work. Filed as relais follow-up [fast-parrot](../follow-ups/fast-parrot-confirm-greensummit-main-tests-on-7057a1be4e.md).
- Past the Destination, found by upbeat-yarn's closure (closed, greenlift PR #1917): the `<command>: <message>` refusal print, the `greenlift: {error}` prints in `claim_cli.rs` and `waits.rs`, the quoted-path newline in an ending error, and the untested `--protocol` open-failure print are error prints outside drive work. Filed as relais follow-ups [broad-caper](../follow-ups/broad-caper-the-refusal-claim-and-waits-error-prints-send-ra.md), [nomad-mason](../follow-ups/nomad-mason-a-newline-inside-a-quoted-path-starts-an-unprefi.md) and [satin-stork](../follow-ups/satin-stork-the-protocol-open-failure-error-print-has-no-tes.md).
- Past the Destination, found by dusty-saddle's closure (closed, greenlift PR #1924): greenlift main's test status is red since 4776199 on `test-macos-15-intel` (`programme::herdr::tests::an_empty_answer_with_exit_zero_is_success`), repo CI housekeeping, not drive work. Filed as relais follow-up [pretty-pagoda](../follow-ups/pretty-pagoda-red-main-since-4776199-herdr-empty-answer-test-o.md).
- Past the Destination, found by dotted-lamp's closure (closed, greenlift PR #1926): greenlift main red since ebc01d5 (`lint: cancelled`) and the size gate's warn-only finding on `stranded/repository.rs` are repo CI and size housekeeping, not drive work. Filed as relais follow-ups [savvy-sled](../follow-ups/savvy-sled-red-main-since-ebc01d5-lint-cancelled.md) and [brisk-seal](../follow-ups/brisk-seal-split-stranded-repository-rs-or-waive-its-size.md).
- Past the Destination, found by russet-cart's closure (closed, greenlift PR #1928): the `test (windows-latest)` red on main since c445e4b, `threshold_of_zero_turns_the_guard_off_with_no_stop_and_no_shadow_line`, is repo CI, not drive work. It reuses the open follow-up [f290](../follow-ups/f290-windows-native-zero-threshold-test-wall-budget.md).

2026-12-29: folded gentle-lens (relais-fabric PR #39, closed; the ticket on origin/main reads closed). The start-up lines now print the SQLSTATE and message. Filed dual-circle (release relais-fabric with #39 and roll it in homelab, `afk`). The orphan etcd it reported is already stern-sword. Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded flat-candle (greenlift PR #1594, merged as fc3f276c1e; the ticket on origin/main reads closed). A lost renewal gives its resumed lease back. Filed from its leftovers: [dual-elm](dual-elm-lease-lost-names-a-session-that-may-hold-no-leas.md) (the `lease lost` wording), [homely-frost](homely-frost-a-lapsed-hold-resumes-and-releases-with-its-epoc.md) (a lapsed hold resumed and released on a real primary, before any node goes `external`) and [true-donkey](true-donkey-a-losing-node-s-pass-claims-and-gives-back-a-row.md) (the losing node's pass claims and gives back a row; beside jade-grouse). All afk. Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded true-donkey (greenlift PR #1602, merged as a10f062f; the ticket on origin/main reads closed). `renew` answers `Lost` from the row it reads first when that names another node's session, so the owner's renewal is not answered `Lost` by a passing claim. Filed from its leftovers: [stoic-brick](stoic-brick-two-nodes-on-a-live-primary-the-losing-pass-leav.md) (the losing node's passes leave the row unchanged on a live primary, both nodes on the new build; afk). Past the Destination, filed in follow-ups: [poised-peach](../follow-ups/poised-peach-confirm-greensummit-main-tests-on-main-at-a10f06.md) (the `main-tests` status on a10f062f; Out of scope). Nothing in Not yet specified changed.

2026-12-29: folded dual-elm (greenlift PR #1600, merged as 406df525aa; the ticket on origin/main reads closed). `lease lost` now says `the row names <session>`. Filed from its leftovers: [cool-pagoda](cool-pagoda-lease-lost-next-line-depends-on-the-case.md) (the `next:` line per case; afk). Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded homely-frost (greenlift PR #1604, merged; the ticket on origin/main reads closed). On the deployed primary a hold lapsed by its own 30 minutes resumes, then releases with the epoch `resume` answered, and the row ends released; a resume keeps the epoch unless the same holder claimed again. Filed from its leftovers: [bold-branch](bold-branch-relais-fabric-s-client-matches-resourceid-decisi.md) (relais-fabric's client gets its `ResourceId::Decision` match arms; afk; the crate rename stays relais-modularise's genial-violin). Its worktree is the drive's reap. Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded cool-pagoda (greenlift PR #1607, merged as 6edaa02806; the ticket on origin/main reads closed). The `lease lost` `next:` line names the other node's drive when the row names a session that node launched, and keeps `greenlift programme holders` for any other holder. Filed from its leftovers: [violet-nest](violet-nest-the-lease-lost-drive-line-on-a-live-primary-name.md) (on a live shared primary with two nodes, the printed node is a host a person knows and its drive command helps; afk). Past the Destination, filed in follow-ups: [brainy-carrot](../follow-ups/brainy-carrot-confirm-greenlift-main-tests-on-main-at-6edaa028.md) (the full suite on main at 6edaa02806; Out of scope). Reused the open [lazy-cactus](lazy-cactus-a-release-that-exits-0-leaves-the-claim-live-to.md) for the kept worktree `relais-wt-cool-pagoda`. Nothing in Not yet specified changed.

2026-12-29: folded stoic-brick (greenlift PR #1613, merged as 43136222be; the ticket on origin/main reads closed). On the deployed primary, with the fix on both nodes, the losing node's passes leave the row's epoch and hold unchanged, and the owner's node prints no `lease lost`. Filed from its leftovers: [pine-castle](pine-castle-prune-the-seven-probe-rows-stoic-brick-left-on-t.md) (prune the seven released probe rows stoic-brick left on the primary; afk), [fluent-ferry](fluent-ferry-install-relais-v0-129-0-on-this-mac-the-build-th.md) (install relais v0.129.0 on the Mac, the build that holds the fix; afk) and [glassy-toad](glassy-toad-repeat-the-two-node-losing-pass-check-from-two-h.md) (the same check from two hosts, reading launch records; afk; blocked by fluent-ferry). Already open, not refiled: [bold-branch](bold-branch-relais-fabric-s-client-matches-resourceid-decisi.md) (the client's match arms) and [genial-violin](../relais-modularise/genial-violin-homelab-and-fabric-names-follow-greenlift.md) (the crate rename). Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded fresh-apple (greenlift PR #1614, merged as 5120885826; the ticket on origin/main reads closed). Each checkout's origin read is asked once per command, all of them share one 30 s wall, and `drive` prints the `origin reads stopped at their 30 s wall in sum` line on every way out. Filed from its leftovers, all afk: [urban-hound](urban-hound-the-origin-read-wall-is-per-process-so-claim-and.md) (the wall is per process, so `claim` and `launch` children each get their own 30 s), [sacred-wigwam](sacred-wigwam-origin-read-review-nits-refused-read-wording-pla.md) (the low review findings left unfixed), [heavy-belfry](heavy-belfry-features-delta-for-one-origin-read-per-command-a.md) (the feature-file delta), [mellow-fox](mellow-fox-the-integration-test-s-55-s-bound-keeps-the-test.md) (the integration test's bound) and [elated-stream](elated-stream-a-ctrl-c-during-a-drive-with-a-hung-origin-read.md) (a Ctrl-C during a hung origin read, checked by a machine). Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded huge-pond (greenlift PR #1621, merged as bb531b98; the ticket on origin/main reads closed). A signalled `programme tick` stops between root resumes, before each relay or wait run, and skips the herdr sweep. Past the Destination, filed in follow-ups: [gifted-plum](../follow-ups/gifted-plum-the-size-tree-push-gate-warned-on-the-root-resum.md) (the warn-only size-tree gate on its land; Out of scope). Filed from its leftovers: [dapper-pillar](dapper-pillar-a-signalled-live-tick-stops-between-root-resumes.md) (a signalled tick on the live launchd job, checked by a machine; afk). Nothing in Not yet specified changed. The ticket worktree `relais-wt-huge-pond` is the drive's reap, not a fold step.

2026-12-29: folded giant-chapel (greenlift PR #1618, merged as ceecc5115f; the ticket on origin/main reads closed). The `programme stranded` listing wraps its detail lines within 80 columns, continuation lines indented six spaces; `--json` is unchanged. Filed from its leftovers: [lunar-desert](lunar-desert-stranded-dry-run-over-every-repository-finishes.md) (why `stranded --dry-run --quiet` over every repository runs past 580 s on this host; afk). Past the Destination, filed in follow-ups: [glib-iris](../follow-ups/glib-iris-stranded-details-fit-80-columns-in-the-work-prog.md) (the 80-column rule in `features/work-programme-tickets.md`; Out of scope). Its worktree is the drive's reap. Nothing in Not yet specified changed.

2026-12-29: folded jade-ermine (greenlift PR #1645, merged as 381c9ed365; the ticket on origin/main reads closed). The stranded pass prints each dropped error cause on stderr, and `read_again` matches a typed `ReadError`. Filed from its leftovers, all afk: [happy-stork](happy-stork-work-programme-tickets-names-the-stderr-causes-a.md) (the feature file's rule for the stderr causes and the `next:` lines), [smooth-jungle](smooth-jungle-a-test-runs-the-merge-after-next-command-through.md) (a binary test for the `merge-after:` `next:` command) and [brief-toad](brief-toad-driven-slugs-prefixes-every-line-of-a-load-error.md) (the `driven_slugs` load-error prefix; low, not reproduced). Reused the open [avian-hawk](../follow-ups/avian-hawk-size-warnings-on-migrate-and-actor-denials-and-s.md) for the size warnings on migrate and actor_denials. Past the Destination, filed in follow-ups: [useful-pixie](../follow-ups/useful-pixie-confirm-greenlift-main-tests-on-main-at-381c9ed3.md) (the full suite on main at 381c9ed365; Out of scope). Nothing in Not yet specified changed. The worktree `relais-wt-jade-ermine` is the drive's reap, not a fold step.

2026-12-30: folded urban-hound (greenlift PR #1662, merged as 7f53bf0380; the ticket on origin/main reads closed). A drive pass names the checkouts whose origin it could not read to its `claim`, `launch` and `capacity` children, which then do not ask those checkouts again to resolve a name. Filed from its leftovers, afk: [azure-bottle](azure-bottle-capacity-skips-the-checkouts-the-drive-pass-coul.md) (a test that `capacity` skips the unread checkouts; its share is not proven yet). Past the Destination, filed in follow-ups: [brisk-sand](../follow-ups/brisk-sand-confirm-greenlift-test-macos-15-intel-on-main-at.md) (the `test (macos-15-intel)` job on main at 7f53bf0380; Out of scope). Reused the open [lush-toad](lush-toad-the-drive-s-repository-list-reads-origins-outsid.md) for the drive's own repository list, which still reads origins outside the wall. Nothing in Not yet specified changed. The worktree `relais-wt-urban-hound` is the drive's reap, not a fold step.

2026-12-29: folded mellow-fox (greenlift PR #1648, merged as 446b667f29; the ticket on origin/main reads closed). The `--dry-run` integration test asserts no wall-clock bound: the 55 s assertion was removed, not widened, since twice the 33-36 s round is over the 60 s that two unshared walls take. The call log and the exact `origin reads stopped` line stay. Past the Destination, filed in follow-ups: [kindly-bakery](../follow-ups/kindly-bakery-confirm-greenlift-main-tests-on-main-at-446b667f.md) (the full suite on main at 446b667f29; Out of scope). Nothing in Not yet specified changed. The answer's note that no test pins the wall remainder is a pre-existing coverage gap it does not ask to close, so nothing is filed for it.

2026-12-29: folded pine-castle (greenlift PR #1652, merged; the ticket on origin/main reads closed). The seven released probe rows under `probe:stoic-brick` and `probe:stoic-brick-old`, and their seven records, are gone from the deployed primary; the other 33 lease rows and 3 fleet rows hashed the same before and after. The 2124 audit rows naming them stay as history, under the primary's own 7-day rule. Filed from its leftovers: [dusty-anvil](dusty-anvil-a-launched-ticket-session-s-own-claim-refresh-is.md) (a launched ticket session's own `claim` refresh was refused with exit 8 as driven by the tick, on greenlift 0.129.0; afk). Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded elated-stream (greenlift PR #1657, merged as f913d9d4; the ticket on origin/main reads closed). A Ctrl-C during a hung origin read now ends the drive within 0.1 s with no git left. Filed from its leftovers, all afk: [hollow-grape](hollow-grape-a-signal-during-the-drive-s-up-front-fetch-is-te.md) (a signal during the up-front fetch is untested), [primal-kelp](primal-kelp-the-ship-step-and-a-live-pass-read-origin-throug.md) (three reads still on the non-cancellable runner), [glad-cloud](glad-cloud-signal-stop-review-nits-repos-refresh-result-fet.md) (three low review findings) and, in follow-ups, [snowy-loom](../follow-ups/snowy-loom-a-closed-terminal-during-a-hung-read-leaves-no-g.md) (SIGHUP). Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded dapper-pillar (greenlift PR #1663, merged as 311c9e3c4a; the ticket on origin/main reads closed). Not checked live: the installed relais (0.125.0+fabric.1) predates the fix 9e4a346f81, no release tag contains it yet (v0.129.0 was cut before it), and no relais launchd job is loaded on this Mac. Filed from its leftovers, afk: [silver-teapot](silver-teapot-a-signalled-live-tick-stops-between-root-resumes.md) (the live check again, once a release with the fix is installed and the watcher job loaded; blocked by fluent-ferry) and [old-gopher](old-gopher-find-what-drives-the-relais-tick-on-this-mac-wit.md) (what drives the tick with no launchd job; reinstall it or correct the Notes). Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded close-gander (greenlift PR #1666, merged as fb85a7cd9f; the ticket on origin/main reads closed). The launch-record-to-process mapping is `process_of` in `lease_fence.rs`, with injected probes and a unit test over its four arms; behaviour is unchanged. Filed from its leftovers: [mellow-shield](../follow-ups/mellow-shield-close-gander-s-land-warned-on-the-size-gate-and.md) (which size signal the first land's gate flagged; relais follow-up, Out of scope). Its leftovers were otherwise none. Removed its entry from the jade-grouse leftovers in Not yet specified. Its worktree is the drive's reap, not a fold step.

2026-12-30: folded sacred-wigwam (greenlift PR #1668, merged as ea21c1b862; the ticket on origin/main reads closed). The refused-read message, the drive line and the pass children's message now pick their command by one rule, escape checkout paths and always give a cause; the origin-read clock is read under its lock. Filed from its leftovers, all afk: [elite-kernel](elite-kernel-test-an-unread-pass-checkout-whose-path-cannot-b.md) (a test of an unread pass checkout whose path cannot be copied) and [exact-radish](exact-radish-origin-read-review-nits-plan-notes-and-feature-f.md) (the plan notes and feature file delta); in the relais follow-ups map [stern-stork](../follow-ups/stern-stork-origin-exit-failure-message-escapes-control-char.md) (the exit-failure message prints paths raw), [fixed-quill](../follow-ups/fixed-quill-gate-is-inherited-unread-replaces-inherited-deta.md) (`Gate::is_inherited_unread`) and [casual-flame](../follow-ups/casual-flame-pause-and-frontier-lines-wrap-the-command-in-a-p.md) (the pause and frontier lines wrap the command in `)`). Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded muddy-ermine (greenlift PR #1671, merged as 333190b7bc; the ticket on origin/main reads closed). The lease fence logs one line with its cause for each check that fails and lets the call run, once per session per 30 minutes for each kind of cause; what runs and what is denied is unchanged. Filed from its leftovers, afk: [marine-otter](marine-otter-check-the-lease-fence-line-on-a-real-terminal-at.md) (the lease-fence line on an interactive terminal at 80 columns with a long cause; low). Past the Destination, filed in follow-ups: [wired-bottle](../follow-ups/wired-bottle-confirm-greensummit-main-tests-on-333190b7bc.md) (the `main-tests` run on 333190b7bc; Out of scope). Removed its entry from the jade-grouse leftovers in Not yet specified.

2026-12-30: folded nutty-fawn (greenlift PR #1672, merged as 9f0fc27ba9; the ticket on origin/main reads closed). The tick says a refused report once per session through a `refused-<session>` marker in the drive's directory, and once more when the row first names another node; a drive run by hand or a dry run still says it each time, and a marker that cannot be read or written is warned about and the line said again. Its leftovers were none. Removed its entry from the jade-grouse leftovers in Not yet specified.

2026-12-30: folded rapt-pocket (greenlift PR #1670, merged as 14b1d3a7c2; the ticket on origin/main reads closed). Rule 5 of `share-state-between-nodes` bars another node's ticket unless its hold is open to takeover, and `lease_fence.rs`, `lease-fence.ts`, `native.rs`, `fx.ts` and the README have owning feature files; `work-programme-tickets` says a `prog/` branch is not rebased under a shared primary; a test in `crates/greenlift/tests/it/feature_map.rs` fails when an entry, its file or its symbol is gone. Filed from its leftovers: [rare-fig](rare-fig-shared-state-md-s-renewal-paragraph-says-nothing.md) (the `docs/shared-state.md` Renewal paragraph says nothing is killed on a lost lease, against the Fence paragraph's SIGTERM; afk). Reused the open [cobalt-pagoda](../follow-ups/cobalt-pagoda-greencrag-check-overlap-on-greenlift-view-tui.md) and [peachy-oak](../follow-ups/peachy-oak-after-malformed-graph-bullets-in-work-programme.md) for the `greencrag check` findings (Out of scope). Main's CI run 52673612596 on 14b1d3a7c2 reads success for every job, the Intel macOS job included, so nothing is filed for it. Removed its entry from the jade-grouse leftovers in Not yet specified. Its worktree `relais-wt-rapt-pocket` is the drive's reap, not a fold step.

2026-12-30: folded happy-stork (relais PR #1677, merged as 0a6dcd416a; the ticket on origin/main reads closed). `features/work-programme-tickets.md` has Rules for the stranded pass's stderr causes, its `next:` lines and the `follow-ups` drive pass's map lines, and `greencrag check` exits 0 on main, since `watch-host-slots` alone owns `crates/greenlift-view/src/tui/`. Past the Destination, filed in follow-ups: [clever-pencil](../follow-ups/clever-pencil-close-cobalt-pagoda-done-by-pr-1677.md) (close [cobalt-pagoda](../follow-ups/cobalt-pagoda-greencrag-check-overlap-on-greenlift-view-tui.md), which PR #1677 answered; afk, Out of scope). The five `after-malformed` warnings stay with the open [peachy-oak](../follow-ups/peachy-oak-after-malformed-graph-bullets-in-work-programme.md). Nothing in Not yet specified changed. Its worktree `relais-wt-happy-stork` is the drive's reap, not a fold step.

2026-12-30: folded firm-flower (greenlift PR #1681, merged as 5e0527bdd1; the ticket on origin/main reads closed). The fence's undeliverable-SIGTERM line names its cause: a gone process `had already ended`, one this user may not signal `was not stopped; permission denied for pid <pid>`. Past the Destination, filed in follow-ups: [supple-flask](../follow-ups/supple-flask-confirm-greensummit-main-tests-on-5e0527bdd1.md) (the `main-tests` run on 5e0527bdd1; Out of scope). Reused the open [lazy-cactus](lazy-cactus-a-release-that-exits-0-leaves-the-claim-live-to.md) for the claim kept live after `programme release`. Nothing in Not yet specified changed. The worktree `relais-wt-firm-flower` is the drive's reap, not a fold step.

2026-12-30: folded lucid-rain (greenlift PR #1682, merged as 01270d690d; the ticket on origin/main reads closed). Both 0.129.0 processes (pids 78249 and 81791) had already exited, and no process runs the 0.129.0 image. The 0.129.0 pass pushed and merged nothing itself: `greengate land` refused its six pushes; duro-app #309, which it opened, was merged later by a tick run as d923ef69, and relais #1655 was closed unmerged. The coordinator daemon left running (pid 52712) is the 0.121.0 binary, no longer on disk, not 0.125.0. Nothing filed; nothing in Not yet specified or Out of scope changed.

2026-12-30: folded mild-goat (greenlift PR #1683, merged as 7d6f1bb550; the ticket on origin/main reads closed). The decision is a one-shot launchd job outside every session: it drains the Mac, migrates from a staged binary, swaps it, and reverts on failure; the person arms it with one command, since the plugin install records the routing and learning envelopes. Filed from its leftovers: [salty-harbor](salty-harbor-build-the-one-shot-job-that-switches-this-mac-to.md) (the afk build of the job; blocked by lucid-rain, closed) and [shady-honey](shady-honey-arm-the-job-that-switches-this-mac-to-greenlift.md) (the arming command; hitl, blocked by salty-harbor). Edited [fluent-ferry](fluent-ferry-install-relais-v0-129-0-on-this-mac-the-build-th.md) to be blocked by shady-honey; it then only reads the receipt and `relais --version`. Past the Destination, filed in follow-ups: [happy-palm](../follow-ups/happy-palm-raw-fabric-s-runbook-follows-the-one-shot-job.md) (raw-fabric's runbook follows the job; Out of scope). [old-gopher](old-gopher-find-what-drives-the-relais-tick-on-this-mac-wit.md) is already open and was not refiled. Nothing in Not yet specified changed.

2026-12-30: folded hollow-grape (greenlift PR #1689, merged as 81098d5727; the ticket on origin/main reads closed). A test now sends SIGINT during the drive's up-front fetch and checks exit 130, no git left, and the "fetch stopped; lock left" line; no production code changed. Leftovers: the stale `fetch_origin` comment went into the open [glad-cloud](glad-cloud-signal-stop-review-nits-repos-refresh-result-fet.md), and the terminal Ctrl-C check into the open [trim-bird](trim-bird-ctrl-c-on-drive-and-drive-all-is-checked-under-a.md); filed in the greengate follow-ups map: bouncy-dish (`greengate commit` refuses with "could not set the unstaged changes aside", PR #901). Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded lush-toad (greenlift PR #1695, merged as 14ea7d6f7f; the ticket on origin/main reads closed). The drive's repository list reads each checkout's origin through the pass's gate, eight at a time under the shared 30 s wall, so a hung checkout is asked once per pass; a checkout left unread keeps its entry and is read again on the next pass. Filed from its leftovers: [chalky-cactus](chalky-cactus-the-drive-s-repository-list-reaches-checkouts-be.md) (with eight or more hung checkouts sorting first, the checkouts after them are never read, so a new one there is never listed; afk). Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-lush-toad` is the drive's reap, not a fold step.

2026-12-30: folded tart-finch (greenlift PR #1696, merged as 121b770e6e; the ticket on origin/main reads closed). The stranded pass says on stderr, with `--quiet` too, `skipped launch record <path>: <cause>` once a pass and `fence marker not read: <path>: <cause>`; which branches are held, stdout and the exit code are unchanged. Its leftovers were none; the full `cargo test` it stopped at 20 minutes is main's CI to run, not a leftover. Removed its entry from the jade-grouse leftovers in Not yet specified. Its worktree `relais-wt-tart-finch` is the drive's reap, not a fold step.

2026-12-30: folded rare-fig (greenlift PR #1710, merged as 303e0756b8; the ticket on origin/main reads closed). The Renewal paragraph of `docs/shared-state.md` says renewal stops no process, and the Fence paragraph says which lost sessions get SIGTERM and which are only warned; the phrase "nothing is killed" is gone. Its leftovers were none; the worktree it could not remove is the drive's reap, not a fold step. Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded frank-rain (greenlift PR #1713, merged as 05121aadc0; the ticket on origin/main reads closed). `load_listed` prints every line of a multi-line note with the `greenlift: ` prefix. Filed from its leftovers, afk: [ashen-garlic](ashen-garlic-stranded-and-list-print-later-lines-of-a-multi-l.md) (`resolve_dir`, `stranded.rs` and `list.rs` still print the prefix once per note, so a multi-line note leaves later lines bare; not reproduced). Past the Destination, filed in follow-ups: [sylvan-clay](../follow-ups/sylvan-clay-re-run-the-listed-notes-test-on-greenlift-main.md) (the listed-notes test was not re-run after the rebase onto newer main; Out of scope). Nothing in Not yet specified changed. Its worktree is the drive's reap, not a fold step.

2026-12-30: folded marine-otter (greenlift PR #1707, merged; the ticket on origin/main reads closed). The lease-fence line wraps cleanly at 80 columns on a real terminal (tmux, Claude Code 2.1.358); not checked: the exit 28 toast, other terminals. Filed [even-bee](even-bee-the-lease-fence-line-keeps-the-failure-reason-an.md) (`afk`: the 60-character cut can drop the failure reason; the plugin name shows twice). Nothing in Not yet specified or Out of scope changed. (Moved here by glad-cloud's fold: it had been written inside a Notes bullet.)

2026-12-30: folded glad-cloud (greenlift PR #1719, merged as 6db65724; the ticket on origin/main reads closed). `Repos::refresh` answers `Listing::Written | Interrupted`; after a signal, a fetch or a listing that failed by itself is still named and no queued fetch starts; `fetch_origin`'s comment and SPEC §31 say which commands stop git when only greenlift's pid is signalled. Neither relais run is acceptance (`run-663d4a4660fa1-8912`'s `accepted_by_person` is a wrong record, already filed as follow-up [wary-goblin](../follow-ups/wary-goblin-decide-salvaged-refuses-a-commit-that-does-not-e.md)). Filed from its leftovers, afk: [sure-lark](sure-lark-the-sigint-listing-test-waits-on-the-lock-not-50.md) (the SIGINT listing test waits a fixed 500 ms; the backend reviewer's unfixed low finding) and [hale-stag](hale-stag-a-terminal-ctrl-c-during-an-ssh-fetch-is-not-nam.md) (a terminal Ctrl-C during an ssh fetch may be named failed; unchecked in its Resolution). Nothing in Not yet specified or Out of scope changed.
>
2026-12-30: folded creamy-stone (greenlift PR #1722, merged as 0a5a82e060; the ticket on origin/main reads closed). The four released probe ticket rows under `probe:rural-nectar`, their four fleet rows and the two probe beats `probe-a` and `probe-b` are gone from the deployed primary; the other 33 lease rows and 3 fleet rows hashed the same before and after. The 193 audit rows naming the probe stay as history. Leftovers: none. Removed its entry from the rural-nectar leftovers in Not yet specified. Nothing in Out of scope changed.

2026-12-30: folded primal-kelp (greenlift PR #1721, merged as 6e00a11a48; the ticket on origin/main reads closed). A SIGINT or SIGTERM now ends every origin read a live pass makes (`Runner::read`: the ship step's `Forge::open` and PR read, the reaps' fetches, the push-proving `ls-remote`, the stranded pass's reads), and a cut read is recorded as no failure. Filed from its leftovers, all afk: [misty-crypt](misty-crypt-primal-kelp-review-nits-mergeafter-wrap-debug-ru.md) (four review nits: the `MergeAfter` wrap, `Debug` on `RunError`, stale doc comments, the empty-`ships` signal test), [lilac-porch](lilac-porch-the-stranded-merge-step-can-start-greengate-ship.md) (the stranded merge step can ship after a late signal), [unbent-cradle](unbent-cradle-a-second-ctrl-c-within-the-1-s-grace-leaves-a-si.md) (a second Ctrl-C in the 1 s grace leaves a SIGTERM-ignoring git), [wiry-plaza](wiry-plaza-programme-reap-run-by-hand-defers-no-signal-and.md) (a hand-run `programme reap` defers no signal; not covered in its Resolution) and, in follow-ups, [eerie-magpie](../follow-ups/eerie-magpie-greenlift-make-check-lint-tools-pins-greenspotte.md) (`lint-tools` pins greenspotter 0.24.0; Out of scope). Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded tiny-falcon (greenlift PR #1728, merged as 67cfa65db7; the ticket on origin/main reads closed). Every drive site builds its stderr lines through the head functions in `drive/pass.rs`, and a source test refuses a `greenlift: ` literal outside them. Filed from its leftovers, afk: [cedar-rose](cedar-rose-drive-helpers-outside-drive-print-unprefixed-con.md) (`capacity.rs` and `warn_unreadable_want` still print unprefixed continuation lines; not reproduced). Past the Destination, filed in follow-ups: [pure-flute](../follow-ups/pure-flute-top-level-command-error-prints-unprefixed-contin.md) (the top-level `greenlift: {e}` in `cli/mod.rs`; Out of scope). Nothing in Not yet specified changed. Its worktree `relais-wt-tiny-falcon` is the drive's reap, not a fold step.

2026-12-30: folded honest-angel (PR #1733, merged; the ticket on origin/main reads closed). A launch now catches up this host's ticket branch to origin's pushed tip, keeping any old tip in `refs/set-aside/`. Filed from its leftovers, both afk: [quaint-nugget](quaint-nugget-catch-up-failure-line-names-a-missing-worktree-d.md) (a gone worktree's catch-up failure line suggests a command that cannot run; the backend review finding left unfixed) and [cosmic-cart](cosmic-cart-ctrl-c-during-launch-catch-up-gives-no-hint.md) (Ctrl-C during the catch-up gives no hint, and a second one leaves the claim held). Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded sheer-grove (PR #1736, merged; the ticket on origin/main reads closed). A drive run by hand now says each `lease lost` notice and refused report once, keeping its own `.hand` marker. Past the Destination, filed in follow-ups: [regal-belfry](../follow-ups/regal-belfry-a-write-scope-entry-ending-in-matches-the-files.md) (a `write_scope` entry ending in `/` matched no file under it, `scope_exceeded`; Out of scope). Nothing in Not yet specified changed.

2026-12-30: folded even-bee (PR #1739, merged; the ticket on origin/main reads closed). The lease-fence line cuts only the command's own cause (first 100, last 59 characters), so a long ssh failure keeps its reason at 80 columns, and both `$.ui.log` lines drop their own `greenlift · `, so the plugin's name shows once. Filed from its leftovers, afk: [rapid-walrus](rapid-walrus-lease-fence-keeps-every-line-of-a-multi-line-err.md) (a multi-line `greenlift native lease-fence` error keeps only its `greenlift: ` line; no error path checked). The TypeScript code review's three low style points (labelled tuple, `includes` asserts, wrap) are recorded as deliberate in its plan, so nothing is filed for them. Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-even-bee-lease-fence` is the drive's reap, not a fold step.

2026-12-30: folded ashen-garlic (greenlift PR #1751, merged as 1d6690d3da; the ticket on origin/main reads closed). `resolve_dir`, `stranded`, `list`, `next`, `reap` and `waits` print every line of a listed or resolution note with the `greenlift: ` prefix, through the line rule of `load_listed`; two tests drive the built binary on a linked worktree whose name holds a newline. Filed from its leftovers, afk: [brave-hazel](brave-hazel-reap-stranded-take-and-reclaim-print-later-lines.md) (`reap.rs`, `stranded/repository.rs`, `take.rs` and `reclaim.rs` still print their notes bare on later lines; not checked whether a note can span lines) and [shy-rocket](shy-rocket-resolve-dir-s-origin-view-note-has-no-test-of-it.md) (the origin-view note in `resolve_dir` has no test of its own; a reviewer's inference, not reproduced). Past the Destination, filed in follow-ups: [happy-thorn](../follow-ups/happy-thorn-confirm-greenlift-main-tests-on-main-at-1d6690d3.md) (the full suite on main at 1d6690d3da; Out of scope). Nothing in Not yet specified changed. Its worktree `relais-wt-ashen-garlic` is the drive's reap, not a fold step.

2026-12-30: folded wiry-plaza (greenlift PR #1753, merged as c4e0157a59; the ticket on origin/main reads closed). A hand-run `programme reap` defers SIGINT and SIGTERM as the drive does: a signal during a fetch ends `git`, keeps the worktrees not yet judged and exits 130 or 143 with one partial-report line, and no removal starts after a signal, in the drive's reap too. Filed from its leftovers, afk: [arctic-cave](arctic-cave-reap-path-eprintln-calls-panic-on-a-closed-stder.md) (older `eprintln!` calls on the reap path, `say_notes` among them, panic on a stderr pipe closed by Ctrl-C, so the reap exits 101). Past the Destination, filed in follow-ups: [sleepy-cocoon](../follow-ups/sleepy-cocoon-confirm-greenlift-main-tests-on-main-at-c4e0157a.md) (the full suite on main at c4e0157a59; Out of scope). Nothing in Not yet specified changed. Its worktree `relais-wt-wiry-plaza-programme-reap-run-by-hand-defers-no-signal-and` is the drive's reap, not a fold step.

2026-12-31: folded unbent-cradle (greenlift PR #1752, merged as d7c207a78f; the ticket on origin/main reads closed). A second SIGINT or SIGTERM in a cancelled git read's grace sends the SIGKILL at once: `interrupt::defer` counts the two signals and no longer resets its handler, and `terminate_and_wait` ends the grace on a second signal. A test sends two SIGINTs 100 ms apart to a SIGTERM-ignoring fake `git`. Filed from its leftovers and checks, afk: [famed-bone](famed-bone-a-second-signal-with-no-git-read-alive-still-kil.md) (the re-raise branch, a second signal with no read alive, has no subprocess test), [placid-bat](placid-bat-interrupt-handling-in-procs-rs-has-no-feature-fi.md) (`procs.rs` interrupt handling has no feature file) and [airy-oasis](airy-oasis-re-run-clippy-and-the-second-signal-test-on-the.md) (clippy after the last review fixes was not re-run; the test's git-survival assertion was not seen to fail on the old code). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded quaint-nugget (greenlift PR #1770, merged as 5f27bcf449; the ticket on origin/main reads closed). The catch-up's failure line for a deleted, unpruned worktree now says its directory is gone and names `git -C <repo> worktree list`; a standing worktree keeps its `status` hint. Past the Destination, found by its closure: the `ci_gh` test that failed on Ubuntu with `Text file busy` on the fake `gh` script is CI housekeeping, not drive work. Filed as relais follow-up [eerie-coast](../follow-ups/eerie-coast-a-failed-exit-with-only-stdout-flakes-on-ubuntu.md) (Out of scope). Nothing in Not yet specified changed. Its worktree is the drive's reap, not a fold step.

2026-12-31: folded rapid-walrus (greenlift PR #1776, merged as 1ac4ce4b69; the ticket on origin/main reads closed). The lease-fence line joins the command's own line with the lines after it before the 160-character cut, so a multi-line `greenlift native lease-fence` error keeps its reason. Filed from its leftovers, afk: [viral-tavern](viral-tavern-a-long-single-error-line-pushes-its-reason-out-o.md) (a long single error line can push its reason out of the cut; the backend reviewer's finding, left on purpose by the session). Past the Destination, filed in follow-ups: [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md) (the `main-tests` run on 1ac4ce4b69; Out of scope). The size-tree gate that warned on this change reuses the open [gifted-plum](../follow-ups/gifted-plum-the-size-tree-push-gate-warned-on-the-root-resum.md), not filed again. Nothing in Not yet specified changed. Its worktree `relais-wt-rapid-walrus` is the drive's reap, not a fold step.

2026-12-31: folded dizzy-dome (greenlift PR #1781, merged as 477480d726; the ticket on origin/main reads closed). A drive launch that fails counts as a hold, `launch failed: <why>`, once per pass, against `drive::HOLD_CAP` (3) shared with held sessions, so a launch that always fails bounces with one `ticket_bounced` page; refused (exit 3, 8) and interrupted launches count nothing. Filed from its leftovers, afk: [lanky-dingo](lanky-dingo-a-launch-that-cannot-be-spawned-is-tested.md) (no test of a launch that cannot be spawned; the backend reviewer's low finding) and [jolly-bale](jolly-bale-the-failstolaunch-fake-s-cut-is-a-plain-bool.md) (`FailsToLaunch::cut` can be a plain `bool`; the lang:rust reviewer's optional finding). Its accepted limits (a host-wide exit-1 fault bounces several tickets, a failed salvage restart is judged, a launch that dies on a signal reads -1 and is retried, named by a `holds-until:` in `start.rs`) stay in its plan. The dizzy-dome entry under Not yet specified now reads closed with its two leftovers; Out of scope is unchanged. Its worktree `relais-wt-dizzy-dome` is the drive's reap, not a fold step.

2026-12-31: folded shy-rocket (greenlift PR #1789, merged as e2a87e3b41; the ticket on origin/main reads closed). `frontier_heads_every_line_of_its_origin_view_note` in `crates/greenlift/tests/programme_claims.rs` drives the built binary on an emptied origin tree, so every line of the origin-view note in `resolve_dir` keeps the `greenlift: ` prefix; PR #1794 (merged as fd5bf2df36) drops the test's assertion of git's exit status, which is 1 on Apple git. Filed nothing: the one leftover, closing follow-up [long-flame](../follow-ups/long-flame-repair-red-main-test-macos-15-intel-since-e2a87e.md), is already open and carries that step. Its worktree `relais-wt-shy-rocket` is the drive's reap, not a fold step. Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded famed-bone (greenlift PR #1808, merged as 16958099d3; the ticket on origin/main reads closed). A test runs a hand `programme reap` inside `git worktree remove`, sends SIGINT twice and asserts that the process dies of SIGINT within 10 s with the worktree left in place; it fails with the handler's re-raise removed. No product change. Filed nothing: both leftovers are already open in follow-ups, [eerie-magpie](../follow-ups/eerie-magpie-greenlift-make-check-lint-tools-pins-greenspotte.md) (greenspotter 0.25.0 installed on the Mac against the 0.24.0 pin) and [avian-hawk](../follow-ups/avian-hawk-size-warnings-on-migrate-and-actor-denials-and-s.md) (the size-tree warnings on migrate and actor_denials), reused rather than filed again. Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-famed-bone-signal` is the drive's reap, not a fold step.

2026-12-31: folded sinewy-tavern (greenlift PR #1817, merged as 5f10b876f2; the ticket on origin/main reads closed). A takeover claim killed after its grant and before its clear no longer leaves a row no node can take over: the drive finishes the clear under that grant (`taken over from <node> (<session>)`), or keeps its hold so it lapses, and a claim whose own clear fails keeps its hold too. Filed from its leftovers, afk: [mystic-rabbit](mystic-rabbit-a-timed-out-takeover-whose-row-cannot-be-read-ba.md) (a timed-out takeover whose row cannot be read back still releases, the `holds-until:` in `drive/fleet.rs`; the rust reviewer rated it high). The sinewy-tavern entry under Not yet specified now reads closed with its leftover. Out of scope is unchanged. Its worktree `relais-wt-sinewy-tavern` is the drive's reap, not a fold step.

2026-12-31: folded jolly-bale (greenlift PR #1820, merged as 4ebb1cac48; the ticket on origin/main reads closed). `FailsToLaunch::cut` in the drive tests is a plain `bool`, set only by its two constructors and read only in `launched`; test-only, no product change. Filed from its leftovers, afk: [pearly-magnet](pearly-magnet-the-full-greenlift-suite-on-main-at-4ebb1cac48-p.md) (the full suite on main at 4ebb1cac48, which the session did not run after the merge; in this map, inside the Destination). The size-tree warning on `migrate` and `actor_denials` reuses the open [avian-hawk](../follow-ups/avian-hawk-size-warnings-on-migrate-and-actor-denials-and-s.md), not filed again. The jolly-bale entry under Not yet specified now reads closed with its leftover. Out of scope is unchanged. Its worktree `relais-wt-jolly-bale` is the drive's reap, not a fold step.

2026-12-31: folded level-fork (greenlift PR #1821, merged as c99c44c259; the ticket on origin/main reads closed). On the deployed primary, with a client built from main, a peer with no session on the ticket started a never-ran row naming another node at its next pass, with a parked branch and without one: a failed start releases its lease, so there is no lapse to wait for. No `--steal`; the probe rows were pruned. Filed from its leftovers, afk: [sharp-orchid](sharp-orchid-cut-a-relais-release-that-holds-murky-hearth-s-f.md) (cut a release holding murky-hearth's e8e50fc9a3 and install it on the Mac; v0.129.0 and the installed 0.125.0+fabric.1 lack it, and fluent-ferry installs v0.129.0 only; blocked by fluent-ferry). The level-fork entry under Not yet specified now reads closed with its leftover. Out of scope is unchanged. Its worktree `relais-wt-level-fork` is the drive's reap, not a fold step.

2026-12-31: folded pure-noodle (greenlift PR #1823, merged as 393c3c70ea; the ticket on origin/main reads closed). lofty-bean's one probe lease and one fleet row (`r1/t1` under `probe:lofty-bean`) are gone from the deployed primary in one transaction; the probe beats were already gone, and no other lease or fleet row changed. No leftovers. Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded sparse-boot (greenlift PR #1822, merged as 72da90db21; the ticket on origin/main reads closed). A real takeover claim held at the drive's 300 s wall on the deployed primary printed `taken over from` on stderr in both cases; the timeout error's tail (last three lines, 200 characters) holds it only when the claim had printed it before hanging, so the drive's own line, read back from the row, is the one to read. No `--steal`; the probe rows were pruned, and the `probe-a`/`probe-b` beats it deleted are the ones pure-noodle's Resolution already accounts for. Nothing filed: the session left nothing to file or hold. The sparse-boot entry under Not yet specified now reads closed. Out of scope is unchanged. Its worktree is the drive's reap, not a fold step.

2026-12-31: folded lanky-dingo (greenlift PR #1833, merged as 936c8fcd36; the ticket on origin/main reads closed). The drive's `FailsToLaunch` fake takes a `LaunchFault::CannotSpawn(kind)` fault: a launch whose spawn fails with `NotFound` bounces the ticket after `drive::HOLD_CAP` launches, and one whose spawn fails with `Interrupted` records no hold. Mutating the spawn-error arm of `counts_as_failed` fails the first test, and the reverse mutation fails the second. No product code changed. Nothing filed or held: the session's leftovers were none, with nothing past the Destination. The lanky-dingo leftover under the dizzy-dome entry in Not yet specified now reads closed. Out of scope is unchanged. Its worktree `relais-wt-lanky-dingo` is the drive's reap, not a fold step.

2027-01-01: folded mystic-rabbit (greenlift PR #1861, merged as 85ac029557; the ticket on origin/main reads closed). A takeover claim that timed out while its row could not be read back no longer releases: the hold is kept so it lapses (30 minutes, 8 hours for a hand launch), and the drive deletes only its own claim file, on the other two kept-hold paths too. Decided by the agent (ADR-0080). Filed from its leftovers, afk: [cosmic-cairn](cosmic-cairn-time-out-a-takeover-claim-whose-row-cannot-be-re.md) (one real takeover claim timed out on the deployed primary with the read-back failing; nothing was run there). The mystic-rabbit entry under Not yet specified now reads closed with its leftover. Out of scope is unchanged. Its worktree `relais-wt-mystic-rabbit` is the drive's reap, not a fold step.

2027-01-01: folded chalky-lodge (greenlift PR #1865, merged as eed99a6fd3; the ticket on origin/main reads closed). Every `stranded:` line that names a repository, branch or slug, and the `reap` prints that bypassed `headed_lines`, now escape the control characters of the name; a `next:` command that escaping changed ends with `# escaped, not runnable as pasted`. Filed from its leftovers, afk: [plucky-jar](plucky-jar-reap-path-prints-escape-control-characters.md) (the two path prints, "could not clear the attempt" and "could not delete", still print the raw path). Nothing in Not yet specified or Out of scope changed.

2027-01-01: folded mighty-elder (greenlift PR #1875, merged as 639ec7c574; the ticket on origin/main reads closed). A dry run clears an ended session's hold from its own in-memory row, releases nothing, and so says `would launch` where the real pass starts the ticket. Its session ended held because `run-663f5f5c46f0a-27eb` was blocked by a load-sensitive viewer test the change does not touch; the work was complete and the push gate green, so the held event's run merged it. Filed from its leftovers, afk: [lavish-cactus](lavish-cactus-a-dry-run-on-the-deployed-primary-says-would-lau.md) (the dry run on the deployed primary), [tender-beam](tender-beam-the-dry-run-salvage-test-asserts-the-claim-of-t1.md) (the test's claim check names `t1`) and follow-ups [twin-peach](../follow-ups/twin-peach-the-tailrows-2000-character-plugin-test-times-ou.md) (the `tailRows` test times out under load). Already open: dainty-foal, cheery-mouse and eerie-magpie in follow-ups. Out of scope is unchanged.

2027-01-01: folded nutmeg-bison (greenlift PR #1874, merged as 3c9e1b754d; the ticket on origin/main reads closed). `headed_lines` escapes the control characters of each note line after the `\n` and `\r` split, tabs included, so an ESC or a tab quoted in a note no longer reaches the terminal raw; checked on the real binary with `programme reap`. Filed from its leftovers, afk: [steely-badger](steely-badger-drive-pass-lines-escape-control-characters-in-no.md) (the drive pass's `under` and `headed_lines` print note bodies raw; read from the code) and [upbeat-yarn](upbeat-yarn-an-error-that-ends-a-command-escapes-control-cha.md) (the error print in `outcome.rs` and `reclaim failed:` in `reclaim.rs`; the first reproduced). The six local Ctrl-C test failures were a launch artefact and passed alone. Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-nutmeg-bison` is the drive's reap, not a fold step.

2027-01-01: folded ruddy-pirate (greenlift PR #1878, merged as 2698ea1ceb; the ticket on origin/main reads closed). `features/work-programme-tickets.md` states under Rules that `programme stranded` and `programme reclaim` keep their own exit status, and print the same stdout, when stderr is a closed pipe; the reclaim report notes reach stderr only when a tick or a clone that needs room runs the reclaim. Filed from its leftovers, afk: [spunky-pond](../follow-ups/spunky-pond-confirm-greensummit-main-tests-on-2698ea1ceb.md) (the full `greensummit/main-tests` run on 2698ea1ceb, still running at the fold) and [ardent-pepper](../follow-ups/ardent-pepper-confirm-greenlift-main-lint-on-8301299-after-a-c.md) (the inbox's `lint: cancelled` on 8301299, taken from the inbox and not yet checked). The `reap` closed-stderr gap (`clear_leftovers` at `give_back.rs:184`) reuses the open [bright-fiord](bright-fiord-programme-crate-eprintln-calls-left-panic-on-a-c.md), not refiled. Nothing in Not yet specified changed; the two follow-ups are listed under Out of scope. Its worktree `relais-wt-ruddy-pirate` is the drive's reap, not a fold step.

2027-01-01: folded ample-magnet (greenlift PR #1879, merged as 808ba2e182; the ticket on origin/main reads closed). A second Ctrl-C during `reclaim`'s probes and `rev-list --stdin` or during `repos clone` no longer leaves their `git` running: they run through `procs::run_interruptible` under `interrupt::reading()`, as do `stranded`'s board read and probes and the drive intake's `branch_tips`; three pseudo-terminal tests in `programme_repos.rs` went from 11, 14 and 15 of 20 runs leaving `git` to 0 of 20. `reap` had no unguarded flag-cancelled `git`. Filed from its leftovers, afk: [busy-cable](busy-cable-a-second-signal-during-reap-s-launches-probe-can.md) (reap's `programme launches` probe, flag-cancelled through `run_session_with_timeout`, still has no guard). Nothing in Not yet specified or Out of scope changed.

2027-01-01: folded bright-fiord (greenlift PR #1883, merged as b81dcb12c4; the ticket on origin/main reads closed). A closed stderr no longer makes a `greenlift-programme` warning end a command with exit 101: all 13 `eprintln!` calls left in the crate print through `programme::say`, `lib.rs` denies `clippy::print_stderr` crate-wide, and a `programme_drive.rs` test closes stderr on a `programme tick` that warns from `sweep_spawn.rs` and `disk_floor.rs`, exiting 101 on the old sources and its usual code now. Its `stranded/spawn.rs` line answers that line for the open [shy-walrus](shy-walrus-tick-path-and-stranded-spawn-eprintln-calls-pani.md), which keeps the `greenlift` crate's tick path. The size-tree warning on its push named only files the open avian-hawk already covers. The `greensummit/main-tests` run on b81dcb12c4, still running at the fold, is past the Destination and reuses the open follow-up [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md), not refiled. Nothing in Not yet specified changed. Its worktree `relais-wt-bright-fiord` is the drive's reap, not a fold step.

2027-01-01: folded pastel-bow (greenlift PR #1885, merged as 694122572b; the ticket on origin/main reads closed). When greenlift killed a child itself (a cancel or its time limit), a second Ctrl-C or SIGTERM now ends the wait for output a surviving descendant still holds, instead of up to 10 s (15 s with input); a cut output is `Captured::Partial` naming the second signal, and a child that ended by itself is drained as before. The pseudo-terminal test `a_second_ctrl_c_ends_the_wait_for_a_killed_read_s_output` exits 130 about 150 ms after the second Ctrl-C (20 of 20 runs). Filed nothing: the `greensummit/main-tests` run on 694122572b, still running at the fold, is past the Destination and reuses the open follow-up [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md); the warn-only `pre-push-greenspotter-size-tree` failure on its push, cause unread, reuses the open follow-up [gifted-plum](../follow-ups/gifted-plum-the-size-tree-push-gate-warned-on-the-root-resum.md) (the earlier tame-kite on the same warning is closed). Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-pastel-bow` is the drive's reap, not a fold step.

2027-01-01: folded spicy-jar (greenlift PR #1887, merged as 71950f80b5; the ticket on origin/main reads closed). The board fetch clears the ref locks a killed fetch left when the fetch ended without git's exit: `*.lock` under `refs/remotes/origin` and `refs/tags`, plus `packed-refs.lock` and `packed-refs.new`, modified since 2 s before the fetch. Each search and removal phase stops after 5 s. One test per SIGKILL path: git outlasting the grace, a second signal, and the 3 s wall. Filed from its leftovers, afk, in this map: [hidden-bean](hidden-bean-a-spawn-failure-of-the-board-fetch-also-triggers.md) (a spawn failure runs the sweep), [dotted-lamp](dotted-lamp-a-signal-during-the-board-fetch-s-rev-parse-stil.md) (a signal during `rev-parse` still starts the fetch), [limber-cork](limber-cork-the-board-fetch-lock-sweep-lacks-tests-for-tags.md) (missing tests), [dusty-saddle](dusty-saddle-a-third-signal-during-the-lock-sweep-can-leave-t.md) (a third signal during the sweep), [decent-nettle](decent-nettle-the-lock-sweep-does-not-clear-reftable-and-shall.md) (reftable and `shallow.lock`), [russet-cart](russet-cart-reap-and-the-forge-reads-guarded-fetches-keep-th.md) (reap and the forge reads keep the SIGKILL paths) and [dapper-ribbon](dapper-ribbon-merge-turn-leave-says-not-in-line-on-main-after.md) (`merge_turn leave` reports not in line). The greenspotter attestation is past the Destination: see Out of scope. Nothing in Not yet specified changed.

2027-01-01: folded zen-knoll (greenlift PR #1888, merged as 1063f7f3cc; the ticket on origin/main reads closed). A Ctrl-C of a slow fetch from a real SSH remote leaves no lock, but a signal during the board fetch's ref writes can leave a 0-byte `refs/remotes/origin/<branch>.lock` that fails the next fetch. Checked with git 2.56.1 over the real ssh with a relay: 7 of 23 ref-write runs left one, and plain `git fetch` with no greenlift and no ssh left one in 17 of 50 runs with SIGTERM and 20 of 50 with SIGINT. Nothing Not yet specified changed. Filed from its leftovers: [curly-yarn](curly-yarn-a-signal-during-the-board-fetch-s-ref-writes-lea.md) (the lock, with the load and guarded fetches to check; spicy-jar PR #1887 covers SIGKILL only) and [vacant-harp](vacant-harp-the-stranded-doc-comment-says-sigterm-always-rem.md) (the doc comment claim). Its worktree `relais-wt-zen-knoll` is the drive's reap, not a fold step.

2027-01-01: folded shy-walrus (greenlift PR #1891, merged as 89a07c9908; the ticket on origin/main reads closed). `programme tick` with a closed stderr runs every step and exits as it does with stderr open: every `eprintln!` the tick path reaches drops a failed write, under `clippy::print_stderr` denies. Filed from its leftovers, afk: [linen-brick](linen-brick-a-once-only-stderr-line-lost-to-a-closed-stderr.md) (a once-only line lost to a closed stderr still counts as said; low). Nothing in Not yet specified or Out of scope changed. The `greenspotter` size-tree gate warned on files the branch did not change; not filed (warn-only, unrelated files). `greensummit/main-tests` on 89a07c9908 was not observed; reuses the open [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md). Its worktree `relais-wt-shy-walrus` is the drive's reap, not a fold step.
2027-01-01: folded cosmic-cairn (greenlift PR #1901, merged as 64e6557ea7; the ticket on origin/main reads closed). One real takeover claim timed out on the deployed primary while its row could not be read back kept its hold, left no claim file, and a peer then started the ticket (`probe-c`, after the 30-minute lapse); the probe rows were pruned and no `--steal` was used. Filed from its leftovers, afk: [gold-sloth](gold-sloth-a-claim-killed-between-writing-and-renaming-leav.md) (a claim killed between writing and renaming leaves its `.t1.toml.greenlift-<pid>-0` staging file in the claims directory; low, harmless). The cosmic-cairn entry under Not yet specified now reads closed with its leftover. Out of scope is unchanged. Its worktree `relais-wt-cosmic-cairn` is the drive's reap, not a fold step.

2027-01-01: folded plucky-jar (greenlift PR #1905, merged as 7057a1be4e; the ticket on origin/main reads closed). The reap's "could not clear the attempt on" line and the give-back's "could not delete" and "could not move … aside" messages spell out the control characters of their path through `shown_path`, which moved from `load/origins.rs` to `say.rs`. Filed from its leftovers, afk: [wet-bolt](wet-bolt-the-reap-s-other-raw-path-prints-can-still-split.md) (the reap's `Entry::lines` report and `UNKNOWN: <lock dir>` notes still print a raw path; read from the code) and [polar-deer](polar-deer-parse-worktrees-cuts-a-worktree-path-holding-a-l.md) (`parse_worktrees` reads the worktree listing without `-z`, so a line feed in a path cuts it; read from the code). Past the Destination, filed in follow-ups: [fast-parrot](../follow-ups/fast-parrot-confirm-greensummit-main-tests-on-7057a1be4e.md) (the `main-tests` run on 7057a1be4e; Out of scope). Nothing in Not yet specified changed. Its worktree `relais-wt-plucky-jar-reap-path-prints-escape-control-characters` is the drive's reap, not a fold step.

2027-01-01: folded tender-beam (greenlift PR #1911, merged as 1c9298d17c; the ticket on origin/main reads closed). The dry-run salvage test now asserts `claims.contains_key("t1")`, so only t1's claim satisfies it; `cargo test -p greenlift --bins a_dry_run_starts_a_salvaged_ticket` ran one test and it passed. Filed from its leftovers, afk: [stoic-bobcat](stoic-bobcat-tear-down-the-tender-beam-ticket-worktree-and-it.md) (the `relais-wt-tender-beam` worktree and its local `prog/` branch, left in place by the session) and follow-ups [docile-bone](../follow-ups/docile-bone-confirm-greensummit-main-tests-on-1c9298d17c-gre.md) (the `greensummit/main-tests` run on 1c9298d17c, not checked by the session). The tender-beam entry under Not yet specified now reads closed with its leftover. Nothing is past the Destination; Out of scope is unchanged.

2027-01-01: folded upbeat-yarn (greenlift PR #1917, merged as 2f63ed09b2; the ticket on origin/main reads closed). An error that ends a command (`ctx::ending_error`, printed by `main` in `cli/mod.rs`) and the `reclaim failed` line escape control characters, with tabs and line breaks kept, so a multi-line error keeps its layout; the new test failed before the fix. Filed from its leftovers: [lemon-pier](lemon-pier-the-tripped-gate-drive-test-fails-under-extreme.md) (afk, inside the Destination: `a_tripped_gate_starts_nothing_and_the_answered_probe_restarts_the_cut_off_tickets` in `programme_drive.rs` fails under extreme load, seen once). The three error prints past the Destination and the untested `--protocol` print are follow-ups, listed under Out of scope: [broad-caper](../follow-ups/broad-caper-the-refusal-claim-and-waits-error-prints-send-ra.md), [nomad-mason](../follow-ups/nomad-mason-a-newline-inside-a-quoted-path-starts-an-unprefi.md) and [satin-stork](../follow-ups/satin-stork-the-protocol-open-failure-error-print-has-no-tes.md). Nothing in Not yet specified changed. Its worktree `relais-wt-upbeat-yarn` is the drive's reap, not a fold step.

2027-01-01: folded dapper-ribbon (greenlift PR #1922, merged as eba263ef68; the ticket on origin/main reads closed). The report was `merge_turn.py leave`'s normal success message, so nothing was broken and no code changed. Filed from its leftovers, afk: [gritty-reef](https://github.com/greenharness/skills/blob/main/docs/programmes/follow-ups/gritty-reef-reword-the-merge-turn-leave-success-line.md) (reword the `leave` line and assert its text; follow-ups of greenharness/skills, skills PR #196) and [round-axe](round-axe-dapper-ribbon-resolution-omits-the-exit-2-of-bad.md) (the Resolution omits exit 2 for bad usage; low review finding). Nothing in Not yet specified or Out of scope changed. Its worktree is the drive's reap, not a fold step.

2027-01-01: folded dusty-saddle (greenlift PR #1924, merged as fca359638d; the ticket on origin/main reads closed). `fetch_board` holds its signal guard through the fetch and the ref-lock sweep, so a repeated signal there is only recorded and no `<ref>.lock` stays; the sweep says it is running, its warnings and hint print under `--quiet`, and the search deadline is checked before each directory. Filed from its leftovers, afk: [broad-goblet](broad-goblet-the-third-signal-sweep-test-covers-sigterm-and-e.md) (a SIGTERM case for the third-signal test, exit 143) and [elite-seal](elite-seal-the-lock-sweep-s-repeat-signal-deferral-has-one.md) (the deferral departs from `cli.signals.ctrl-c-exits`; decided-by: agent (ADR-0080): keep it, bound it by one wall-clock limit, record the exception). The untested per-directory deadline and "could not look for ref locks" warning and hint were added to the open [limber-cork](limber-cork-the-board-fetch-lock-sweep-lacks-tests-for-tags.md). Past the Destination, filed in follow-ups: [pretty-pagoda](../follow-ups/pretty-pagoda-red-main-since-4776199-herdr-empty-answer-test-o.md) (red main since 4776199; Out of scope). Nothing in Not yet specified changed. Its worktree is the drive's reap, not a fold step.

2027-01-01: folded dotted-lamp (greenlift PR #1926, merged as d190c75575; the ticket on origin/main reads closed). `fetch_board` checks for a pending deferred signal after `git rev-parse --git-common-dir` and before it spawns the fetch, so a SIGINT or SIGTERM there returns interrupted with no fetch started; two tests through the binary fail without the check. Past the Destination, filed in follow-ups, afk: [savvy-sled](../follow-ups/savvy-sled-red-main-since-ebc01d5-lint-cancelled.md) (main red since ebc01d5, `lint: cancelled`; Out of scope) and [brisk-seal](../follow-ups/brisk-seal-split-stranded-repository-rs-or-waive-its-size.md) (the size finding on `stranded/repository.rs`; Out of scope). Nothing in Not yet specified changed. Its worktree `relais-wt-dotted-lamp` is the drive's reap, not a fold step.

2027-01-02: folded russet-cart (greenlift PR #1928, merged as bdd038559d; the ticket on origin/main reads closed). `reap`'s fetch, the lossless reap's `git fetch --prune` and `stranded`'s base fetch go through `Runner::fetch`, which clears the ref locks a SIGKILLed or timed-out fetch left (`reap/fetch.rs` and `fetch_locks.rs`): only locks modified since 2 s before the fetch, and only when the fetch's process group is dead. A real `git fetch` killed at its 5 s wall through both real runners leaves no lock, and the forge client's reads take no ref lock. Filed from its leftovers, afk, in this map: [lemon-mural](lemon-mural-the-launch-catch-up-s-fetch-keeps-the-sigkill-pa.md) (the launch catch-up's fetch), [pale-fern](pale-fern-the-programme-load-s-and-reclaim-s-git-fetches-c.md) (the programme load's and reclaim's fetches), [nomad-lion](nomad-lion-a-test-signals-programme-reap-through-the-binary.md) (a signal test of `programme reap` through the binary) and [curved-anvil](curved-anvil-stranded-s-board-fetch-sweep-moves-onto-fetch-lo.md) (move `stranded`'s board-fetch sweep onto `fetch_locks.rs`, after hidden-bean, limber-cork and decent-nettle). As a grilling ticket: [meek-card](meek-card-should-the-fetch-lock-sweeps-prove-a-fresh-lock.md) (should the sweeps prove a fresh lock is the stopped fetch's own; Codex's finding 1, kept as the age rule by `decided-by: agent (ADR-0080)`). Past the Destination, the red `windows-latest` run since c445e4b reuses the open follow-up [f290](../follow-ups/f290-windows-native-zero-threshold-test-wall-budget.md) (Out of scope). Nothing in Not yet specified changed. Its worktree `relais-wt-russet-cart` is the drive's reap, not a fold step.

2027-01-02: folded decent-nettle (greenlift PR #1930, merged as 5cdd53ecd1; the ticket on origin/main reads closed). A SIGKILLed fetch leaves `shallow.lock` and `reftable/tables.list.lock` (git 2.56.1; SIGTERM removes them), so `stranded`'s board fetch now also clears `reftable/*.lock` and `shallow.lock` modified since 2 s before it started, with a test for each. Filed from its leftovers, afk, in this map: [savvy-owl](savvy-owl-the-shared-fetch-lock-sweep-misses-reftable-and.md) (the shared `fetch_locks::clear` of `reap`'s and `stranded`'s base fetch still misses both; beside the open [curved-anvil](curved-anvil-stranded-s-board-fetch-sweep-moves-onto-fetch-lo.md)) and [humid-geyser](humid-geyser-the-reap-fetch-test-git-stub-lacks-set-e.md) (the `git` stub in `reap/fetch/tests.rs` lacks `set -e`). The size warning of `greenspotter-size` is warn-only and reuses the open follow-up [brisk-seal](../follow-ups/brisk-seal-split-stranded-repository-rs-or-waive-its-size.md). Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-decent-nettle-locks` is the drive's reap, not a fold step.

2027-01-02: folded hidden-bean (greenlift PR #1932, merged as ce5c4eeb94; the ticket on origin/main reads closed). A board fetch that git could not spawn now ends `CommandEnd::Unstarted` and sweeps no lock, and a `--dry-run` board fetch runs with `--no-prune --no-auto-maintenance` and leaves `packed-refs.lock` and `packed-refs.new`; a failed fetch's `next:` line carries the fetch's own flags, and `reap`'s fetch sweep uses the same spawn-failure error. Filed from its leftovers, afk, in this map: [lunar-lumber](lunar-lumber-stranded-dry-run-fetch-needs-git-that-accepts-no.md) (whether the oldest git on the fleet's hosts accepts `fetch --no-auto-maintenance`; low). The rule that only a pruning fetch clears the packed-refs files is added to the open [curved-anvil](curved-anvil-stranded-s-board-fetch-sweep-moves-onto-fetch-lo.md) and [savvy-owl](savvy-owl-the-shared-fetch-lock-sweep-misses-reftable-and.md), not refiled. Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-hidden-bean` is the drive's reap, not a fold step.

2027-01-02: folded limber-cork (greenlift PR #1933, merged as 20c0ac9553; the ticket on origin/main reads closed). Each case of the board fetch's lock sweep now has a test that fails when the sweep is stubbed or broken: `refs/tags` locks, `packed-refs.lock` and `packed-refs.new`, a non-zero git exit, a linked worktree, the 5 s deadlines at a directory, an entry and a removal, an unreadable ref directory, a symlinked one, and the warning and hint under `--quiet`. `clear_fetch_locks` now takes the clock that its deadlines read. Behaviour is unchanged. Filed from its leftovers, afk, in this map: [yellow-chess](yellow-chess-tidy-the-lock-sweep-test-helpers-in-stranded-rep.md), for the three low review notes on the test helpers in `stranded/repository/tests.rs`. The `greenspotter-size` warning on `stranded/repository.rs` (1096 lines in 30 days) is warn-only and reuses the open follow-up [brisk-seal](../follow-ups/brisk-seal-split-stranded-repository-rs-or-waive-its-size.md). Nothing in Not yet specified or Out of scope changed. Its worktree `relais-wt-limber-cork` is the drive's reap, not a fold step.

2027-01-02: folded vacant-harp (greenlift PR #1937, merged as d4f830d9fc; the ticket on origin/main reads closed). The sentences that said git removes its lock files on SIGTERM or SIGINT now add that either signal during the ref writes can leave a 0-byte lock: the doc comments in `stranded/repository.rs`, `procs.rs`, `procs/session_kill.rs`, `fetch_locks.rs`, `reap/fetch.rs` and `load/fetch.rs`, `docs/SPEC.md`, `features/stop-a-running-command.md` and two changelog fragments. No code changed. Filed from its leftovers, afk, in this map: [genial-oak](genial-oak-keen-silo-s-dated-records-still-say-sigterm-alwa.md) (the keen-silo fold line above and keen-silo's Resolution still state the claim without the exception; they are corrected by an appended dated line, not rewritten). Past the Destination, filed in follow-ups: [fond-owl](../follow-ups/fond-owl-procs-rs-and-stranded-repository-rs-grew-past-20.md) (the `procs.rs` size warning; `repository.rs` stays with brisk-seal) and the `greensummit/main-tests` run on d4f830d9fc, which reuses the open [cuddly-frog](../follow-ups/cuddly-frog-confirm-greensummit-main-tests-on-greenlift-main.md) (Out of scope). Nothing in Not yet specified changed. Its worktree `relais-wt-vacant-harp` is the drive's reap, not a fold step.

2027-01-02: folded curly-yarn (greenlift PR #1941, merged as 902c0828c2; the ticket on origin/main reads closed). Of the four fetches, the board fetch (`stranded`, covered by spicy-jar PR #1887, whose sweep also runs after a SIGTERM or SIGINT) and the step and reap fetches (`reap/fetch.rs`, since bbd72a98bf) already cleared the 0-byte ref lock a signal in the ref writes leaves; the programme load's fetch (`load/fetch.rs`) now does too: when its `git` dies of a signal it removes the ref locks modified since 2 s before the fetch, runs with `--no-auto-maintenance`, and says how many it removed and which may remain. SIGINT and SIGTERM tests signal a real `git fetch` mid-ref-write, and the next fetch succeeds with no `*.lock` left. This narrows the open [pale-fern](pale-fern-the-programme-load-s-and-reclaim-s-git-fetches-c.md) to the load fetch's SIGKILL path and `reclaim`'s fetch. Past the Destination, filed in follow-ups, afk: [tall-bamboo](../follow-ups/tall-bamboo-a-ctrl-c-of-programme-list-check-or-waits-can-le.md) (a Ctrl-C of `programme list`, `check`, `waits` or another view, which defer no signal, ends greenlift with its `git` and can still leave a lock; the plan kept it out of scope). The `ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused` flake under load reuses the open follow-up [olive-reef](../follow-ups/olive-reef-ipc-missing-endpoint-test-passes-under-load.md), not refiled. The plan's carried finding (a failed wait on the load fetch's `git` returns without sweeping, and no test reaches the "a ref lock may stay" lines) stays in the plan. Nothing in Not yet specified changed. Its worktree `relais-wt-curly-yarn` is the drive's reap, not a fold step.

2027-01-02: folded linen-brick (greenlift PR #1945, merged as db06462616; the ticket on origin/main reads closed). A once-only `programme tick` line lost to a gone stderr reader is counted as said only after a write that succeeded, so the next run says it again; closed-stderr tests are in `programme_drive.rs`, `programme_watch.rs` and the fleet unit tests. Filed from its leftovers, afk: [rural-armor](rural-armor-try-say-is-must-use-so-a-once-only-mark-cannot-d.md) (`#[must_use]` on `try_say`; low Rust review finding). Main red at 3fba219 on `test-ubuntu-latest:programme_graph_tty::closing_the_terminal_ends_the_viewer_within_a_second` reuses the open follow-up [dainty-foal](../follow-ups/dainty-foal-the-closing-the-terminal-viewer-test-is-flaky.md), not refiled. Nothing in Not yet specified or Out of scope changed.
