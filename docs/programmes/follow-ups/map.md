+++
status = "standing"
+++
# Follow-ups

## Destination

Every follow-up a session notices in relais, outside the task it works, is a
ticket here until it is resolved or moved into a programme of its own.

## Notes

- The standing follow-ups map of ADR-0077 (`work.programme-map`): inbox lines
  filed at a boundary land here when no programme owns them.

## Decisions so far

- [f01](f01-flaky-end-session-tombstone-test.md) (2026-11-20): the
  claim passes wait out a brief lock (30 ms). A concurrent fork's copy of a
  freed flock read as held (#508).
- [f02](f02-claims-record-common-dir.md) (2026-11-20): claims do not
  record the git common dir. Their `repo` is already the main checkout
  (#430), which a worktree removal leaves in place; a test pins it.
- [f03](f03-pane-placed-after-resize.md) (2026-11-20): no change. A
  narrowing resize moves a placed pane inline above the prompt, never
  hides it, and `$.ui.panes()` keeps `isPlaced` true; live in tmux on
  Claude Code 2.1.329.
- [f04](f04-claim-pushes-branch.md) (2026-11-21): a claim does not push
  its `prog/` branch. A branch never expires and would make release and
  SessionEnd depend on the network; `frontier` already reads
  `origin/prog/*` with `--prune`, and the lasting fix is claims on the
  primary (homelab an-t02).
- [f05](f05-homewatch-injected.md) (2026-11-21): the engine gets its
  home as a `HomeWatch` on `RunConfig`, built at the CLI root;
  `home_override` is removed.
- [f07](f07-home-drift-output-lows.md) (2026-11-21): the three low
  output findings of #512 all held and are fixed: run-end problem lines
  carry `relais run: warning:`, the doc names `~\`, the no-home line is
  split under 80 columns.
- [f06](f06-homeprint-stream-and-absolute-paths.md) (2026-11-21): the
  home fingerprint does not read a file over 1 MiB (size, mtime and mode
  instead, as greenbelay#306 does); it caps the read and does not stream.
  `home_drift` records hold the absolute path, and `~/` is applied when
  they print.
- [f09](f09-claims-hook-lock-flake.md) (2026-11-21): the two claims hook
  tests bound a busy lock at 1 s, not 100 ms. The pass waits its 30 ms
  grace exactly; the overrun was the log append and tombstone write after
  it, which a loaded disk stretches to 25–95 ms. `ONCE_GRACE < 100 ms` is
  a compile-time check; the hook's real limit is 10 s.
- [f10](f10-blocked-run-candidate-missing.md) (2026-11-23): a run blocked
  `env_missing` keeps its worker's changed tree as the blocked attempt's
  candidate, named in its message, so `verify` and `from_candidate` find it
  (it was only exported as `candidate-final.patch`).
- [f11](f11-pricing-message-matches-toml.md) (2026-11-23): every
  unpriced-model message prints `[[pricing.models]]`, the array-of-tables
  header a person adds to machine.toml (runner, `native_unpriced`,
  fast-mode rate, `relais report`, plugin fixture); prose in docs is
  unchanged.
- [f12](f12-claim-takeover-live-session.md) (2026-11-24): the relayed
  session on 11-21 never claimed, so its handoff lapsed after 2 h. Now
  `relais programme adopt`, run by the plugin at the clear, makes it the
  successor's `work`; the board clause is not built (accepted gap).
- [f16](f16-adopt-week-count.md) (2026-11-24, open, due 2026-12-02): a
  week of relays after the plugin reinstall adopts every handoff.
- [f13](f13-lease-width-keys-shared.md) (2026-11-21, closed 2026-11-24):
  the lease env is built from `greenharness_slots::width_env`; a test pins
  its keys to `WIDTH_KEYS`. vitest/Go keys arrive with the next bump.
- [f14](f14-claim-lock-stderr-pinned.md) (2026-11-21, closed 2026-11-24):
  the claim CLI lock-timeout test asserts stderr holds `stayed held for`,
  the wording the driver's retry matches.
- [f15](f15-loop-breaker-wider-fingerprint.md) (2026-11-23, closed
  2026-11-24): no change, and no warn rung. Over 32 wall-timeout
  transcripts, Lumina's rule trips on 2 and the Bash rule reaches 3 on 2.
  Every one of them is a wait on a slow test or build. 78% of the wall time
  is inside tool calls, and no transcript has more than 140 calls.
- [f17](f17-piped-filter-polls.md) (2026-11-24, closed 2026-11-24): a
  piped filter counts only when its output shows a failure marker
  (`shows_failure`). The real wait polls went from 7 fires to 0.
- [f18](f18-timeout-wall-time-waits.md) (2026-11-24, closed 2026-11-24):
  41% of timed-out wall time passes after the worker's final answer. A
  background shell keeps the agent listed `running`, so the dispatch never
  settles. Suites take 24%, polls 16% (at most 9% wasted), model turns 14%;
  contention could not be shown to dominate. Act in stop detection (f21).
- [f19](f19-pin-row-records-call-model.md) (2026-11-24, closed 2026-11-24):
  a pin row now records the model the router infers the call ran (call
  model, else own `model:`, else the session's), and router-state serves
  `pin_sources` beside `pins`. An unknown preference is not validated: it
  cannot reach the row while the session model is known. Live check: f22.
- [f20](f20-clear-routes-on-stale-state.md) (2026-11-24, closed 2026-11-25): a
  relayed session now resets the session id at the clear, classifies its
  opening plugin prompt, waits for a pending router-state before a launch,
  and notes a failed router-state read or lost final flush.
- [f21](f21-settle-at-final-turn-with-shells.md) (2026-11-24, closed 2026-11-25):
  the plugin `TaskStop`s a worker that answered but is still listed
  `running` 5 s later, and ends the dispatch `completed` once a listing taken
  after the stop's answer shows it gone. `killed` would drop the answer.
  `TaskStop` sends SIGTERM to the whole tree, own-group children included.
  Every `TaskStop` is bounded at 30 s, and a late one may still take.
  Measure: f23.
- [f22](f22-pin-row-live-check.md) (2026-11-24, open, due 2026-12-01):
  check live that a pin row's `model` matches its subagent's step model,
  after the plugin reinstall and a relais that serves `pin_sources`.
- [f23](f23-settle-at-answer-week.md) (2026-11-25, open, due 2026-12-03):
  a week of worker stops settles within 60 s after the plugin reinstall,
  and no plugin-stopped attempt ends `TerminalResultMissing`. Also the
  live shell, process-group and slot checks.
- [f24](f24-stop-an-orphaned-worker.md) (2026-11-25, closed): `cancel` of
  a run that has ended now stops the agents its dispatches bound that still
  run, with one reply line each. The model's `TaskStop` stays denied, and
  the deny names the run to cancel, or sends the model to the person when
  the plugin no longer knows the run.
- [f25](f25-guard-fails-open-on-list-error.md) (2026-11-25, closed): the
  `SendMessage`/`TaskStop` guard reads the store before the agent list and
  catches a failed list itself: when the hook threw, the call reached the
  tool whatever its `.catch` answered (`claude plugin test`, 2.1.331).
- [f26](f26-worker-kills-spare-the-driver.md) (2026-11-25, closed): both
  changes. The run tool asks `native contract --relative`, so the driver's
  argv names no worktree. The worker rules say to kill by the recorded pid,
  never by a pattern, and to kill children by `pgrep -P`, deepest first.
- [f27](f27-next-claim-stays-in-programme.md) (2026-11-25, closed):
  `programme next --from` never picks another programme's ticket
  (ADR-0084). An exhausted `--from` parks (exit 22) and lists
  `ready elsewhere: <repo>:<slug> (<n> ready)` for the person. A busy
  `--from` lock exits 1 with the retry. The skills park and name those
  programmes.
- [f28](f28-tool-call-catch-answers.md) (2026-11-25, closed): a thrown
  registered-tool hook answers its caller with its `.catch`; five tests pin
  it (#829).
- [f29](f29-aval-launch-hint-declared-bin.md) (2026-11-25, closed): the aval
  launch-failure hint branches on the program's source. A declared `bin`
  is named as the declaration to check, with no PATH; `greentopo` from PATH
  keeps "on PATH runs, or set `bin`"; the `aval` fallback also says to
  install greentopo. One test pins each wording.
- [f30](f30-relative-fallback-shown.md) (2026-11-25, closed 2026-11-25):
  closed as not needed. The `--relative` fallback cannot fire on a live
  cwd: the root is an ancestor of the same cwd, and nothing in between
  changes it. Four probes printed the path relative.
- [f31](f31-release-commit-ci-cancelled.md) (2026-11-25, closed 2026-11-25):
  a push to main cancelled the CI of the commit before it, so a release
  tagged there failed (v0.86.0). `ci.yaml` now groups a push by its sha and
  cancels only a pull request's older run (#602).
- [f32](f32-aval-missing-repo-dir-hint.md) (2026-11-25, closed 2026-11-26):
  a missing `repo_dir` also failed at aval's spawn and got the f29 launch
  hint, which points at PATH. It is now checked before the spawn, and the
  detail names the directory.
- [f33](f33-home-drift-attribution.md) (2026-11-26, closed 2026-11-28): each
  new `home_drift` row says what caused it: a worker call that wrote the
  path, a known writer (plugin refresh, git branch tracking), or nothing
  known. The warning lists unexplained drifts first and folds known-writer
  drifts into a count line (#637, v0.93.0).
- [f34](f34-aval-unenterable-repo-dir.md) (2026-11-26, closed 2026-11-28):
  a `repo_dir` that exists but cannot be searched (mode 000 or 0400, or a
  parent that cannot be searched) is now a tool failure naming the
  directory and the permission, with no launch hint, checked before the
  spawn.
- [f08](f08-home-fingerprint-measure.md) (2026-11-20, closed 2026-11-28):
  no rollback. The drift check adds about 6 ms before a command and
  9 ms p50, 29 ms p95 after it; the whole hook's p95 is already 72 ms
  where the check never runs. Warnings are too frequent to stand out:
  relais warned on 7 of 16 runs, greenbelay 23 times in about 6 days. Nearly
  all match the known writers f33 names. relais recounts with causes
  (f47); greenbelay gets the same known writers (greenbelay t10).
- [f35](f35-land-collects-cluster-gate.md) (2026-11-25, closed 2026-11-28):
  land does not collect, and does not wait for a Workflow. Its pre-stage
  never goes detached: with `greengate.rehearse.cluster true`, or a
  Workflow still running on the tree, it handed the gate to Argo, and its
  own push found no pass (`evidence-missing`). The pre-stage now runs a
  cluster gate on the Job lane, which waits (greengate #561, unreleased).
  The greenrack live land is f49.
- [f36](f36-greentopo-ci-pin.md) (2026-11-27, closed 2026-11-29):
  the CI pin follows the machine. amont pins greentopo 3.0.1 (greengate
  #564), the version the Mac runs, and greentopo's `hook install --check`
  names a pin that differs from the running binary.
- [f53](f53-chrono-rustsec-audit.md) (2026-12-10, closed, #803): no chrono
  release clears RUSTSEC-2026-0543 (unmaintained, all versions affected);
  `.cargo/audit.toml` ignores it by id until 2027-03-10. Follow-ups: f93
  (the expiry), f94 (four yanked crates), amont f57 (the audit record key).
- [f121](f121-write-lease-import-grouping.md) (was f103; 2026-12-12, closed 2026-12-12,
  #919): `write_lease.rs` has one sorted `std` import group, like its
  sibling child modules. No behaviour change; the `.0` access is untouched.
- [f104](f104-drive-rs-functions-over-100-lines.md) (2026-12-12, closed 2026-12-13,
  #931): `pass`, `start_run` and `drive_with` in `cli/programme/drive.rs` are
  under 100 lines, by pure extraction (`skip_reason`, `next_attempt`,
  `start_failed`, `finish`). No behaviour change. Two checks were skipped and
  are filed as f139 (the disk-full warning has no test) and f123 (no byte
  comparison with the old binary).
- [f123](f123-drive-extraction-binary-comparison.md) (closed 2026-12-13, #991):
  the old and new drive binaries give the same exit code, stdout and stderr on
  16 fixture drive paths, so no fix is filed. The interrupted pass and the busy
  lock were not compared; existing tests cover both.
- [f70](f70-ticket-demand-wait-measure.md) (2026-12-13, closed, #930): the
  ticket wait cannot be measured from retained data (no per-pass capacity
  answers, no claim-time pair), so ADR-0017 stays unchanged, with no evidence
  either way. Filed f124 to record the answers and rerun the measure.
- [f73](f73-goal-anchor-and-drift-line.md) (2026-12-10, closed, #819): a
  map's optional `## Goal anchor` (G/N/S ids) and a ticket's `serves` and
  `invariant` are built; `check` refuses an open ticket of an anchored map
  that serves no goal. The drift line and the tripwire are f116 and f117;
  anchoring agents-many-nodes (homelab t25) and blue-factory (blue-factory
  follow-ups f01) wait for a release carrying f73.
- [f109](f109-herdr-pane-run-empty-answer.md) (2026-12-13, closed, #957):
  an empty herdr stdout with exit 0 reads as `Ok(Null)` in `Cli::call`, for
  every subcommand; a failing exit and non-JSON output stay errors. The live
  tick check is f138 (closed 2026-12-15: held live on 0.112.0).
- [f85](f85-catch-answers-live.md) (closed 2026-12-13, #942): on a live
  Claude Code 2.1.291 session, a thrown hook on `onboard`, `trust`,
  `trust_holdouts`, `decide` and `feedback` answers its caller with its
  `.catch`, as f28's plugin tests say; no change. Not measured: 2.1.346, and
  a throw from a real `process.run` failure (only an injected one). Its push
  ran the `greenspotter-cli-probe` gate past 600 s, filed as f160. Folding it
  met parallel folds renumbering duplicate ids into new duplicates, filed as
  f161.
- [f88](f88-size-tree-gate-on-untouched-files.md) (2026-12-12, closed, #868): waive, do not change the gate. The `size --tree` findings on main's own tree are 13 package groups, answered by `holds-until: 2027-03-31` waivers on each group's entry file; the file ratchet and staged growth are unchanged. The waiver renewal is f149 and the growth case is f150.

- [f97](f97-dispatching-session-slot-test-flake.md) (2026-12-13, closed, #926): the
  dispatching-session host-slot test raced a poll that missed the admission
  lock and announced place 0. The test now acts only on lines naming a holder;
  16 of 16 runs pass under f54's harness. Production's placeholder 0 is filed as
  f156; the greenspotter-cli-probe pre-push timeout as f157. Duplicate ids that
  `programme check` reported renumbered (the later file of each pair): f140,
  f141, f142, f143 and f144 to f151-f155.
- [f116](f116-fold-writes-drift-line.md) (2026-12-13, closed, #974): on an
  anchored map the fold's brief asks for a `drift:` line; `contradicts` appends
  `drift_contradicts` and holds the drive until a `pause` lands. The release
  command is filed as f163. The fold renumbered the duplicate f151 herdr ticket
  to f164 and dropped a second copy of f154 (retire-hidden-session-previous).
- [f127](f127-unchecked-rule-names-no-shell-case.md) (closed 2026-12-14, #998):
  `wait` stays silent for a session with no shell to write an exit status
  (`ExitRead::NoShell`); Rule 8 of `features/work-programme-tickets.md` (the
  ticket called it Rule 7) names that case, and `ExitRead::is_unchecked` (Gone,
  TimedOut) drives the warning. A missing exit file for another reason, such as
  a deleted launches directory, also reads as no-shell: left as designed. The
  size warning on `wait_command` is filed as f166.
- [f126](f126-launch-actor-flag-set-by-local-launcher.md) (2026-12-14, closed,
  #999): no change. `actor` means "the launcher is not a `claude` this host can
  see", and `RELAIS_LAUNCHER` declares that; `launch` cannot tell a local
  program from a cluster wrapper, and setting `actor` only from `--actor` would
  read a real wrapper as `dead`. A local launcher session that dies with no
  tombstone stays `unknown` until its claim expires (8 h); letting `watch` read
  the `.exit` file is filed as f165.
- [f142](f142-herdr-take-pending-loses-concurrent-entry.md) (2026-12-14, closed,
  #1027): `take_pending` renames the queue to `herdr-pending.taking.<time>.<pid>`
  before it reads it, so an entry appended meanwhile lands in a fresh queue. A
  rename, not a `LockFile`, so a viewer never blocks a launch. Another take's
  claim file is read once 5 minutes old; one that cannot be read is kept. Accepted
  gap: an append that opened the file before the rename and writes after the
  read. Two takes reading one stale leftover is filed as f175.
- [f146](f146-text-commands-quiet-stdout.md) (2026-12-14, closed, #1039): all
  nine text commands (`recipe`, `install`, `plan`, `replay`, `orchestrator`,
  `coordinator`, `learn`, `run`, `doctor`) print through `out_line!`/`out_text!`;
  none stays on `println!`. `run --protocol` needed no exception: its channel is
  `Wire::process()`. The `println!` sites in `decide`, `evidence`, `feedback`,
  `report`, `trust` and `programme launch` are filed as f178.
- [f164](f164-herdr-space-per-repo.md) (2026-12-14, closed, #1045): `open`
  splits a `<repo>/<slug>` label into the repository's workspace and the
  slug's tab; a label with no `/` stays in `relais`, and the old `relais`
  workspace is reused as relais's own space, not renamed. Pending entries keep
  the `<repo>/<slug>` label. A pane found in a legacy tab of `relais` is reused
  and stays there; the two extra herdr calls per open this costs are accepted.
  The live check is f179; the test gap on the workspace scope of that lookup
  is f180.
- [f153](f153-lint-required-status-check-on-main.md) (2026-12-14, closed, #1055):
  `main` has no branch protection and no rulesets, so `lint` is not a required
  check; f111's "fails before merge" holds only through `merge-when-green`.
  Requiring it (and whether `test` and `msrv` join) is the person's settings
  change, filed as f181. The fold renumbered that ticket from f180, which
  f164's test gap already used.
- [f162](f162-hand-driver-backs-off-tick-maps.md) (2026-12-15, closed, #1069):
  on an `approved` or `standing` map, `claim` and `launch` refuse (exit 8,
  nothing written or started) unless the drive pass sets `RELAIS_DRIVE_PASS=1`;
  an environment variable, since the drive lock reads busy to any child. A legacy,
  paused or proposed map behaves as before and a hand `drive` stays allowed.
  Accepted: the pass's other children and a shell that exports it pass. The
  herdr spawn strip is filed as f184, the release-note line as f186, the
  `--help` text as f187; ADR-0092's "holds by practice" is filed in decisions
  as f409.
- [f187](f187-help-names-drive-pass-variable.md) (2026-12-17, closed, #1134):
  `claim --help` and `launch --help` name the exit 8 refusal on a tick-driven
  map and `RELAIS_DRIVE_PASS=1`; a test in `programme_claims.rs` pins both.
  The `launch` exit-code list still omits 8, filed as f211.
- [f163](f163-drift-hold-release-command.md) (2026-12-15, closed, #1074): no
  release command. No drift hold has happened: the ledger has 0
  `drift_contradicts` and 91 `drift_missing` (all from 2026-12-15, a thin
  sample), and no `drive/*/events.json` has `drift_hold: true`. The hold clears
  on the first pass that sees any `pause`, and the `HELD … no pause seen` page
  prints the steps. Reopen (`status = "open"`) if a `drift_contradicts` with no
  `until` ever needs a hand edit to release.
- [f160](f160-cli-probe-gate-timeout-on-docs-push.md) (closed 2026-12-14, #1058):
  no change in relais. The `greenspotter-cli-probe` pre-push gate ran on a
  docs-only push because its pack line `+greenspotter.toml` has no file glob. The
  gate is greenspotter's; its fix (a file glob on that pack line, as
  `greenspotter-size-tree` has) is filed there as greenspotter f09
  (greenharness/greenspotter#98, merged 2026-12-16). A longer timeout would
  only hide the debug build.
- [f133](f133-ctrl-c-fetch-test-fails-under-load.md) (closed 2026-12-14, #1011):
  a timing bound, not a leak. The test's failure bounds (5 s for the fetch to
  start, 3 s for the group to empty) were outrun by a loaded host; they are now
  60 s and 30 s, the fetch check joins the first poll, and a drop guard SIGKILLs
  the process group on a failed assertion. 20 of 20 passed with 48 `yes`
  processes on 12 cores. Not filed: the plan's cancel-path mutation could not
  run, because relais has no SIGINT handler, so the 9 s stop check has not been
  seen to fail on a real slow stop; the ticket Resolution records that.
- [f104](f104-drive-rs-functions-over-100-lines.md) (2026-12-12, closed 2026-12-13,
  #931): `pass`, `start_run` and `drive_with` in `drive.rs` are cut under 100
  lines by pure extraction (`skip_reason`, `next_attempt`, `start_failed`,
  `finish`), order of effects unchanged. Follow-ups: f112 (the planned
  old/new binary diff was not run), f113 (no test pins the `disk_low` suffix
  of `start_failed`).
- [f88](f88-size-tree-gate-on-untouched-files.md) (2026-12-12, closed, #868):
  the `greenspotter-size-tree` gate reads the whole committed tree, so it
  printed 13 group findings on origin/main and no file finding. Those are
  answered with `holds-until: 2027-03-31` waivers on line 1 of each entry
  file, and the gate is unchanged (ADR-0089). Filed f228 for the renewal and
  f229 for the unrun over-limit push case.
- [f228](f228-size-tree-waivers-renewal.md) (2026-12-13, open): renew or
  split the 13 size-tree waivers before they lapse on 2027-03-31; the
  relais-modularise programme owns it, with no ticket there yet.
- [f229](f229-over-limit-growth-push-fails.md) (2026-12-13, open): f88 says
  a push adding lines to an over-limit file still fails. Its session did not
  run that case; check it on a throwaway staged change.
- [f157](f157-greenspotter-cli-probe-gate-times-out.md) (2026-12-15, closed, #1060):
  the `greenspotter-cli-probe` gate's timeout is probably a cold debug build
  hitting greenspotter's fixed 600 s limit (or greengate's silence clock), made
  worse by host load; no change, the gate stays advisory. CI does not run the probe; that step is filed as
  f231, and a configurable limit is greenspotter's, filed there as f10.
- [f156](f156-place-zero-on-admission-lock-miss.md) (2026-12-15, closed, #1059):
  `take` in `heavy.rs` repeats the last real place when a poll misses the
  host-slot admission lock (an empty queue, `waiting == 0`), so the pane is no
  longer told "place 0" once a real place was read. The wait tests stayed green
  under f54's harness (16 of 16 runs). Filed from its final answer: the push-gate
  status that never posted on the head as f232; the review with no brief or
  active rules as f233; the `greenspotter-size` warning on `heavy.rs` as f234.
- [f235](f235-enable-trials-for-budget-recount.md) (2026-12-15, open, hitl):
  whether this machine enables `[trials]`, which spends budget. The
  `~/.config/relais` file has no such section, so t25's trial-based measures
  have no data. The person's call.
- [f236](f236-recount-budget-stops-after-first-trial.md) (2026-12-15, open,
  blocked by f235): re-run blue-factory t25's four counts after the first trial
  that stops on its budget.
- [f166](f166-wait-command-over-size-limit.md) (closed 2026-12-15, #1078):
  `wait_command` is split at the ended-session read: the post-loop match moved
  into `ended_session`. It is 99 lines, under the size gate's 100, and `wait`
  prints the same. No waiver.
- [f165](f165-watch-reads-exit-file-for-actor.md) (2026-12-15, closed, #1075):
  no change. The `.exit` file records when the launcher program exits, not
  when the session does: a wrapper that starts a cluster actor and returns
  writes status 0 at once, and a local fake that ran to the end writes the
  same file. Freeing on status 0 would relaunch a live actor (an-t49); freeing
  on a non-zero status risks two sessions on one ticket. An actor stays
  `unknown` until its claim expires (8 h). A cluster-side exit signal needs a
  wrapper contract and is filed as f237.
- [f178](f178-remaining-println-closed-pipe.md) (2026-12-16, closed, #1111): all
  six files (`decide`, `evidence`, `feedback`, `report`, `trust`, `programme
  launch`) print through `out_line!`/`out_text!`, 14 sites; none stays on
  `println!`. The closed-pipe test covers seven commands. Two moved sites have
  no test: `trust grant` and `programme launch --detach`, filed as f241 and f242.
  The full-disk exit stays pinned by `a_full_stdout_exits_one_with_one_stderr_line`.
- [f215](f215-replay-a-recorded-answer-through-the-fold-brief.md) (2026-12-19, closed, #1208):
  `relais programme replay <slug> <result-file>` prints the `Done` fold brief of
  a recorded answer, built by the drive's `drive::brief`, and runs no model (the
  brief tells the fold to open and merge a PR, so a run is not write-free). It
  refuses error, foreign-session and `HELD` results. On homelab t65 the brief
  builds (5,330 characters, not truncated); that answer has no `left:` line, so
  the leftovers rule's live check stopped at the brief. The brief assembly shared
  with the drive is filed as f264; the scenario, end-to-end test and
  `recorded_left` as f265.
- [f217](f217-graph-viewer-key-hints.md) (2026-12-19, closed, #1217): the graph
  viewer shows a 2-second footer notice when a key cannot act ("all columns fit",
  "no worked ticket to follow"), with a unit test per case and one for the expiry.
  The slots viewer keeps its own notice field: the idea is shared, the code is
  not. Filed from its answer: a real-terminal check as f274, a retroactive
  plan-review panel on the key-hints plan as f275, and one notice mechanism for
  both viewers as f276.
- [f207](f207-drive-removes-ended-worktrees.md) (2026-12-19, closed, #1225): the
  drive pass removes an ended ticket launch's worktree (`DONE`, `HELD`, no
  report) in the pass that reads its end, with the transcript and HEAD-age waits
  waived, and a fold run's worktree (`prog/<slug>/<id>-fold[-<n>]`) once no event
  run is busy and the fold's ticket is neither running nor claimed; the other f206
  gates hold, and each removal appends `worktree_removed` to `events.jsonl`. Filed
  from its answer: `docs/fold-*` and squash-merged folds as f277, three missing
  tests as f278, `remove_lossless` at 101 lines as f279.
- [f209](f209-dirty-worktree-at-end-is-held.md) (2026-12-20, closed, #1234): an
  ended launch's worktree holding only junk (root `AGENTS.md`/`CLAUDE.md`,
  `.venv`, `__pycache__`, `.watchman-cookie-*`) is cleaned and handed to f207's
  removal; one with real edits is kept and held as `HELD dirty worktree <path>:
  <n> files`, with `ticket_held` appended once per session so the notifier pages
  once, on a page key apart from the day's model-run hold. Filed from its answer:
  a drive-level test of the once-per-session marker as f285, the `field` closure
  in `drift_page` as f286, fold-run worktrees not held on dirt as f287.
- [f132](f132-rerun-ticket-wait-measure-from-pass-log.md) (2026-12-21, closed, #1265): over 6.9 days of capacity lines (654 passes, 377 launches), the ticket wait is median 1.05 h, p90 3.94 h, with no baseline; spawn time is near zero. ADR-0017 stays. The second trigger was read off passes (38% at `free=0`), not hours. Filed from its answer: the yielded and free-zero hours as f294.
- 2026-12-22, filed from homelab t177 (held on `native_unpriced`): native runs
  ignore the built-in prices, and the 5.6 models have none
  ([f295](f295-native-runs-use-built-in-prices.md)); the machine config entries
  that unblock it now, a person's step
  ([f296](f296-price-claude-5-6-models.md)).
- [f221](f221-rearm-held-events.md) (2026-12-23, closed, #1284): `relais programme rearm <slug> --rerun --ticket <id>` marks a ticket's newest held event so the next pass with a free run judges it again. It refuses a paused map (exit 8), a live claim (exit 3) and an entry that is not held (exit 2). A relaunch that cannot launch ends its run `HELD wait: launch failed`. No leftovers were filed.

- [f192](f192-raise-changelog-check-to-block.md) (2026-12-23, closed, #1292): every host that runs the pre-push hook has amont 6.3.1 or newer (laptop greengate 6.24.0; the relais-actor image runs 6.13.0 but pushes only homelab branches; the Coder and relais-primary pods run no hook), so the `changelog` check is `block`. The v0.114.0 release run concluded `success`. Filed from its answer: the probe slot wait ([square-donkey](square-donkey-cap-the-greenspotter-cli-probe-pre-push-wait-for.md)), the manifest owner ([stable-saddle](stable-saddle-name-an-owner-for-the-greengate-conf-push-gate-m.md)), clone trust ([azure-daisy](azure-daisy-accept-the-new-greengate-conf-in-every-relais-cl.md)), and the main checkout ([hidden-chess](hidden-chess-fast-forward-the-main-relais-checkout-to-origin.md)).
- 2026-12-23, filed from fleet-orchestrator t62's answer: remove the old
  relais 0.115.0 keg once no process uses it
  ([rainy-magpie](rainy-magpie-brew-cleanup-old-relais.md)).
- [nomad-lava](nomad-lava-the-rearm-rerun-drive-test-is-flaky-under-load.md) (2026-12-24, closed, #1359): `a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun` was flaky because it asserted too much. The drive's `settle` pages a held ticket whose run is already over, and the fake rerun ended at once, so the page count depended on host load. The fake run now waits for a gate file that the test creates after the starting pass has paged nothing; the drive is unchanged. Decided by agent (ADR-0080). No leftovers were filed.
- [f273](f273-host-slot-overrun-outside-total.md) (2026-12-20, closed, #1235): a
  moving host-slot wait's overrun extends the total instead of consuming it; the
  stall rule is unchanged. Filed from its answer: a re-run implementation review
  on the merged tree
  ([novel-jester](novel-jester-re-run-the-implementation-review-on-the-merged-t.md)),
  the extended total in the `budget_exhausted (total)` detail
  ([satin-fable](satin-fable-show-the-extended-total-in-the-budget-exhausted.md)),
  the `greenspotter-cli-probe` gate on the change
  ([creamy-cliff](creamy-cliff-run-the-greenspotter-cli-probe-gate-on-the-f273.md)).
  The live checkout's move is f291, already open.
- [blue-quartz](blue-quartz-host-slot-record-names-the-check.md) (2026-12-26, closed, #1389): a relais job's host slot row names its check (`clippy`, `setup: make toolchain`, `holdout`) where it read `amont@<hash>`; the hash stays in relais's own labels, and nothing that reads the slot directory needs it. An unnamed command's first plain argument reaching the slot directory is the trade-off the plan's Decision log accepted; a profile avoids it by declaring a `name`. Decided by agent (ADR-0080). No leftovers were filed.
- [polite-pebble](polite-pebble-programme-watch-tests-collide-under-nextest.md) (2026-12-26, closed, #1390): the two `programme_watch` tests failed under nextest because each `pgrep -f` probe matched another test process's arguments. The probe's pattern now carries the pid, and every session id holds it; the file's tests fail rather than skip when `pgrep` does not work. CI's test step stays on `cargo test`: nextest's measured gain is about 30 s of 5.5 min, and a move would be its own change. Decided by agent (ADR-0080). The `actor_denials.rs` size item is obtuse-gull (open), reused rather than filed.
- 2026-12-28, filed from fleet-orchestrator unbent-moth's answer: the primary's
  name resolves on the Mac after its next restart
  ([elite-peach](elite-peach-relais-primary-resolves-on-the-mac-after-a-resta.md))
  and away from the home network
  ([supple-button](supple-button-relais-primary-resolves-on-the-mac-away-from-hom.md),
  hitl: the Mac on another network).

## Handoff

2026-12-16, f172 closed by PR #1101: `features/work-programme-tickets.md`
has the Rule that a launch brief for a branch with no plan naming the ticket
tells the session, when the ticket changes code or config, to add the plan as
the next commit and land, and that a push-preview refusal is never a hold
reason. Filed f238: the launch-brief
plan's Verification section names a check and records no result.

2026-12-11, drive stopped (nothing running; left: f83 ready, then f82, f85
ready, dated tickets). Closed
since the 2026-12-10 handoff, each by its own merged PR: f28 (#829), f67
(#831), f77 (#830), f78 (#853), f79 (#848), f80 (#851), f81 (relais #850, greengate#683:
greengate 6.15.2 on npm). f63's option (b) is done in homelab-offload: relais's `cargo test`
runs on the cluster and CI's Linux leg skips on its signature (t34, #841).

Earlier, 2026-12-10, drive stopped (nothing running; left: dated tickets,
then f28 and f77 filed ready). This drive closed 25 tickets, each by its own
merged PR: f43 (#792, no change), f44 (#795), f45 (#797), f46 (#796), f48
(#798), f50 (#800), f51 (#802), f52 (#806), f53 (#803), f54 (#805), f55
(#809), f56 (#810), f57 (#808), f58 (#812), f59 (#811), f60 (#813), f61
(#814), f62 (#817), f68 (#815), f69 (#816), f71 (#820), f72 (#818), f73
(#819), f75 (#821), f76 (#822). f49 moved its due to 2026-12-23 (#774).
f71, f75 and f76 were relaunched once: their first sessions ended with an
error when the driver's Claude Code process exited; the relaunches
continued on the existing `prog/` branches.

- Next:
  - f83 is ready: a launched ticket session ended its turn and killed its own
    relais run, twice on f82. Its session must keep waiting on its relais run
    in the foreground, because it can die the same way.
  - f85 is closed (#942): f28's five `.catch` answers hold live on the
    2.1.291 CI pin.
  - f82 waits on f83 (a merged `prog/` branch still holds its ticket; f78 was
    held by its filing branch, #832, until the driver deleted it). Its local
    branch carries the plan commit, so `frontier` shows f82 in flight, not
    blocked: do not relaunch it before f83 closes.
  - Dated, afk: f70 (2026-12-13), f64 and f65 (2026-12-16), f66 and f49
    (2026-12-23).
- Lessons:
  - A release branch whose CI passed can still conflict at merge when a PR
    lands on main meanwhile (#597 during v0.87.0): rebase, put the new
    Unreleased notes under the version heading, and land with
    `amont land --json --force`. The gate's cargo-test runs again.
  - A PR's changelog bullets can land under the last released heading
    (#594 sat under v0.86.0). Before a release, check each section's PRs
    with `git tag --contains <sha>`.
  - A release tagged on a commit that is no longer main's head fails until
    main's CI passes on that commit, and each push to main cancels it. The
    release waits up to 40 min for it (release.yaml `--wait 2400`). Let the
    newer run finish, rerun the tagged commit's run, then rerun the release
    (v0.86.0; f31); f31 fixed in #602: a push to main no
    longer cancels a main run).
  - A branch `relais` piloted against a copy of the claims
    (`RELAIS_STATE_DIR` set to a scratch dir seeded with
    `~/.local/state/relais/claims`) leaves the real ledger and claims
    alone. Its `--from` sweep reads the map from the ticket's worktree, so
    it drops a claim on a ticket closed there but not yet merged.
  - In decisions, the pre-commit gate checks the whole working tree: a new
    ADR, its HEADS row, `aval.pack` and the plan pointer land in one
    commit.
  - `zsh -c` (the worker's Bash on this machine) refuses `set -m` and
    `setopt monitor`, and macOS has no `setsid`. To stop a process tree,
    find its children with `pgrep -P <pid>` (f26).
  - A `pgrep -f "<text>"` check run inside `zsh -c '…<text>…'` matches its
    own shell: verify a kill by pid, not by pattern (seen once in f26: a
    `sleep 31` tree read as 1 left after it was gone by pid).
  - `relais::cli` lives in the binary crate (`main.rs: mod cli`): its unit
    tests run under `cargo test -p relais --bin relais`, not `--lib`
    (f26: `--lib relative_task_path` ran 0 of them, `--bin` ran 2).
  - In `claude plugin test` on 2.1.331, the guard's `tool.call` `.catch`
    did not decide the call: the hook threw and the tool ran whatever
    `.catch` returned. A guard catches its own `$` failures inside the hook
    body (f25). f28 measured the five registered-tool hooks in plugin test:
    their `.catch` answers the caller. f85 found the same live on the
    2.1.291 CI pin.
  - Until the reinstall, a worker that outlives its driver still cannot be
    stopped from the session: wait for its turn to end (watch its
    transcript for `end_turn`), then salvage the tree.
  - The plugin test runner has no per-file filter, and its 5 s limit per
    test is fixed. Drive any bound with the scripted clock
    (`engine.clock.advance`) and keep the call pending, as
    `cancel-orphans.test.ts` does. At load 70 to 100 (13 timeouts at load
    70 in f26), unrelated tests time out; rerun once the load drops and read the counts.
  - To check that new tests fail on origin/main, use a detached worktree
    (`git worktree add --detach`) with the test files copied in. Restore it
    and remove it without `--force`.
- Your steps: none.

2026-12-21: filed f293 (lift the `held:` line on f292, now that blue-factory t98 closed as option A, `afk`). Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded alpine-bakery (PR #1381). Filed woolly-yak (release, lift the orchestrator stop, check the event runs row, `afk`). The twenty-parallel-claims flake is genial-kite (closed) and the actor_denials.rs size is obtuse-gull (open); neither refiled. Nothing in Not yet specified or Out of scope changed.
2026-12-26: folded pearly-dusk (PR #1388). Filed sage-lion (compare a week of cli-probe hold times, `afk`, due 2027-01-01) and, in greenspotter, rustic-beach (stop the build's process group at the limit). Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded murky-guava (PR #1375, closed; no change to the verification profile, decided by agent per ADR-0080). Filed proud-ember (cycle gates share one host slot, `afk`). The main checkout's fast-forward is hidden-chess (open), not refiled. Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded cool-heron (PR #1412). Filed daring-beach (relaunch's wait ends on a signal without a word, `afk`) and nice-fiddle (relaunch SIGINT tests need the signal reset, `afk`); added the 2026-12-26 occurrence to hushy-mural. Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded fleet-orchestrator t68 (PR #1415). Filed wry-root (a dry-run drive's lossless reap says "removed" for "would remove", `afk`); noted the 102-line count on f279 (reused) and PR #1415's failure on hushy-mural (reused). Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded genial-kite (PR #1407). Filed lean-apron (how long a real Ctrl-C takes to stop `programme drive` on a busy claim lock, `afk`) and deft-dove (orphaned `sh` left by the clear-adopt test, `afk`). Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded polite-pebble (PR #1390). Decided the CI-runner question (stay on `cargo test`, decided-by agent, ADR-0080). The `actor_denials.rs` size item is obtuse-gull (open), reused rather than refiled. Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded timely-barn (PR #1400, ADR-0024). Filed none: woolly-yak (release relais and lift the orchestrator stop) covers the stop lift. Its release is cut from main, which carries this fix, so it must be cut after 2193f470. Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded square-donkey (closed, PR #1383; no change in relais). Its leftovers were none. Its background-rehearsal wait is past this map's Destination (greengate's rehearsal policy) and is marked out of scope; nothing filed. Nothing in Not yet specified changed.

2026-12-26: folded hollow-pillow (PR #1460, closed). Filed urban-clove (page an expired hold on a paused map), creamy-marble (read a `prog/` branch in another repository), modest-gopher (untested held_on paths), fair-marble (hold-review reason cut at 160), breezy-charm (stranded pass loses the cause's error text) and merry-cave (newtype for the released set), all `afk`. Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded docile-stork (PR #1466, closed; the ticket on origin/main reads closed). Filed late-ranch (drive test with an unwritable waits cache dir) and dark-bridle (a waiting ticket's relaunch on a full host names no place before the wait), both `afk` here, from the carried implementation-review findings. Filed alert-guitar in homelab's follow-ups map (add `waits_on` to fair-donkey once a relais release carrying the field is installed on every driving machine; homelab PR #2555), not here. Nothing in Not yet specified changed.

2026-12-26: folded jaunty-orbit (PR #1470, closed; the ticket on origin/main reads closed). Filed bold-donkey (`a_bounded_run_ends_an_orphaned_git_and_names_no_leftover` is flaky in a full run) here, `afk`. Added the four SIGINT tests the run found to nice-fiddle, which already covers the subject, rather than filing them. The wooden-kite follow-up stays open. Nothing in Not yet specified or Out of scope changed.

2026-12-26: folded dandy-coyote (PR #1498, closed; the ticket on origin/main reads closed). Its Windows failure was the `next: git -C` quoting in `fleet_claim`, fixed by the test; the lint job was already green. Filed spotty-buckle (quote the `next:` line for cmd.exe on Windows, `afk`), fit-frost (reuse `checkout_of` in the fleet_claim test setup, `afk`) and faint-flurry (`a_process_gets_to_clean_up_before_it_is_killed` flakes on Ubuntu, `afk`). The released-parked due-date flake is hushy-mural (open), reused with its new occurrence rather than refiled. Nothing in Not yet specified or Out of scope changed.

2026-12-27: folded upper-locket (PR #1512, closed; the ticket on origin/main reads closed). The red run was the released-parked due-date flake, fixed by #1508; filed none. Closed hushy-mural against #1508 (cause, fix and 50 passing runs in its plan). Nothing in Not yet specified or Out of scope changed.

2026-12-27: folded wooden-kite (PR #1517, closed; the ticket on origin/main reads closed). Filed magic-slate (an unconfirmed launch counts as demand until the next pass when a ticket is charged to a full repository, `afk`). Nothing in Not yet specified or Out of scope changed.

2026-12-27: folded loyal-gem (PR #1519, closed; the ticket on origin/main reads closed). Filed bubbly-mango (feature entry for the backoff and successor files), clever-silo (an unreadable API gate holds every Mac start without paging and blames the API) and mint-wolf (a map held by the API gate still publishes demand), all `afk`. Nothing in Not yet specified or Out of scope changed.

2026-12-27: folded wooden-sled (PR #1521, closed; the ticket on origin/main reads closed). Its answer was reading 2: checks spent the work budget, not a host-slot wait, and the wall-clock stop now names what spent it. Filed honest-hawk (no feature file owns the budget modules `policy/budgets.rs` and `policy/mod.rs`, `afk`) and stern-sword (an orphan etcd from a push gate's `pkg/bootstrap` tests, owner not identified, `afk`). Nothing in Not yet specified or Out of scope changed.
2026-12-27: folded quaint-candle (PR #1531, closed; the ticket on origin/main reads closed). The session's run ended budget_exhausted and it finished by hand; its leftovers are filed: ebony-fire (rearm --held start message and next-line order), proud-marble (digest shows the rearm command), solar-dish (finished maps' bounced records, unverified), unseen-arbor (share hold counts between hosts), modern-stone (what changed ~/.claude/settings.json), all `afk`. Nothing in Not yet specified or Out of scope changed.

2026-12-28: folded pearly-fjord (PR #1553, closed; the ticket on origin/main reads closed). Filed hearty-wigwam (remove the pearly-fjord repair worktree once its session ends, `afk`). The three size items the answer names (migrate/mod.rs, actor_denials.rs, the scripts directory) are avian-hawk (open), reused rather than refiled. Its implementation-review findings were fixed before the merge. Nothing in Not yet specified or Out of scope changed.

2026-12-28: folded quirky-kitten (PR #1579, closed; the ticket on origin/main reads closed). Filed snug-cart (cheaper owner read for held branches, the 33 s board read per pass, `afk`), sober-toad (release relais so the installed binary carries the finish owner check, `afk`) and rested-mason (split the over-limit `run_events` and a `read.rs` function, `afk`, warn-only). Nothing in Not yet specified or Out of scope changed.

2026-12-28: folded cedar-scroll (PR #1582, closed; the ticket on origin/main reads closed). Filed stable-slate (one Option<InFlight>), gifted-marble (turn::leave Result, visibility, Branch::pr_number), gentle-fort (stop check before the rebase), muddy-camp (CALL_WALL comment), damp-seal (real merge_turn.py exit codes) and fixed-lute (homelab pushes per merge after release), all `afk`. The rule was decided by agent (ADR-0080). Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded long-dome (PR #1625, closed; the ticket on origin/main reads closed). Its `fleet_claim` failure was fixed by #1498; the Windows red since 512088582 was the origins-line test, fixed by #1625. Closed avian-leaf as its duplicate. Filed sunny-hazel (lint: `set_origin_reads_wall` never used) and super-window (`hung_origin_reads_share_one_wall_across_resolutions` fails on Ubuntu), both `afk`, `repairs_main`. Added the `origins_line` `--git-dir` quoting to spotty-buckle (open), reused rather than refiled. Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded sunny-hazel (PR #1636, merged as a9fa67d664; the ticket on origin/main reads closed). Its lint cause was the unix-only callers of `set_origin_reads_wall`, now gated `cfg(all(test, unix))`. Filed savvy-fish (`hung_origin_reads_share_one_wall_across_resolutions` also fails on macOS, 9 of 20 solo runs; the super-window ticket is closed, so it is a new ticket), lively-daisy (greengate commit refused "could not set the unstaged changes aside" with a tracked `.rs` file edited) and gentle-night (remove the sunny-hazel worktree once its claim ends), all `afk`. Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded super-window (PR #1638, closed; the ticket on origin/main reads closed). Its test was a timing flake, made deterministic. Filed quirky-button (fleet_claim lease tests red since 6d0abbf1e, `afk`, `repairs_main`) and candid-pantry (`an_install_path_with_a_space` failed once on Ubuntu, `afk`). sunny-hazel already open/closed, not refiled. Nothing in Not yet specified or Out of scope changed.

2026-12-29: folded quirky-button (PR #1643, merged as e88fdcde56; the ticket on origin/main reads closed). Three `fleet_claim` tests expected pre-#1634 behaviour; the fourth caught a real regression, where a release gave back a hold its own session had just claimed again. Ubuntu and Windows pass on push run 52588435408. Filed vast-cat (time a lapsed-hold release against the 3 s `SHARED_RELEASE_DEADLINE`), navy-cub (the release warning's "ends by itself" is wrong for a lapsed hold) and tall-shadow (a verified push gate skipped #1634's Linux and Windows test legs), all `afk`. The macOS failure of the same run (`ipc` missing-endpoint test) was added to olive-reef (open), reused rather than refiled. Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded lucid-pirate (PR #1694, merged as 1dc7ce56f9; the ticket on origin/main reads closed). #1690 had fixed the three `pulls_cache` tests that expected `/` where Windows prints `\`, so this ticket changed no code. `test (windows-latest)` passed on the main pushes d2de1ebd99, 79ce6b4ac0, df238cb67d and 3b6bdf36f1. The Ubuntu `a_process_gets_to_clean_up` panic of run 52702607945 (job 163105726422, "still running after the kill: pid 205834") is a new occurrence of faint-flurry (open), reused rather than refiled. Filed grown-arrow (the sweep removes nothing when the board is slow; it kept three merged worktrees, about 16 GB) and blond-crow (remove the lucid-pirate worktree once its claim ends), both `afk`. Nothing in Not yet specified or Out of scope changed.
2026-12-30: folded nomad-cocoa (PR #1718, merged; the ticket on origin/main reads closed). A launched session now takes a host place while its process lives, and `watch` marks it `ticket closed` or `no claim` (ADR-0027). Filed tawny-leaf (`an_interrupted_worker_is_reconciled` flakes when a plugin refresh changes the real home) and swift-cobra (the unreadable-checkout warning no longer offers `--dir`), both `afk`. The live-checkout worktree removal is left to the drive. Nothing in Not yet specified or Out of scope changed.

2026-12-30: folded svelte-dingo (PR #1709, merged as 83a850557d; the ticket on origin/main reads closed). Its session ended DONE, with the restart of an ended session's ticket (`5c0ea97775`) merged. Filed normal-ark (the worktree budget charges a resumed ticket a whole new footprint, `afk`), cheery-mouse (`read_launches` is 132 lines and `launch.rs` is past the size limit, `afk`), tasty-dahlia (a ticket session cannot remove its own worktree after its claim is released, `afk`) and cyan-cloak (remove the svelte-dingo worktree once its claim ends, `afk`). The macOS occurrence of the flaky test is added to glib-mango (open), reused rather than refiled. Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded hearty-pebble (PR #1771, merged as e868f5547d; the ticket on origin/main reads closed). The ubuntu "Text file busy" flake is fixed by `copy_executable`. `main` stays red on `test (ubuntu-latest)` for a different test (`programme_drive.rs:5951`), which heavy-denim (open) already covers, so nothing was refiled. Filed super-yarn (4 `programme_merge_map` tests fail with merge-driver exit 70 as root in a `rust:latest` container, `afk`). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded murky-quill (PR #1772, merged as 5ad309ec1d; the ticket on origin/main reads closed). The Intel red was a flaky test that asked `pgrep`; t3 now records a pid no process holds. Filed noble-rocket (mark the launch-rows plan done, `afk`). The ubuntu `ci_gh` reds are eerie-coast (open; its second failing test added), the Intel `a_pending_key_with_no_process_is_retried_once` is glib-mango (open) and `quiet_watch::a_heartbeat_arrives_within_six_seconds` is marine-timber (open), reused rather than refiled. Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded light-moss (PR #1797, merged as e96296122e; the ticket on origin/main reads closed). Its answer was a duplicate of acid-bugle (#1796), which landed the same test fix first, so no code changed. `test (ubuntu-latest)` is ok on main's run 52916998814. Filed docile-ledge (remove the light-moss repair worktree once its claim ends, `afk`). Nothing in Not yet specified or Out of scope changed.

2026-12-31: folded heavy-denim (PR #1800, merged as d97664e4d4; the ticket on origin/main reads closed). Two launches of one ticket within a second were ordered by random session id; launch records now hold milliseconds, and `ci_gh`'s test scripts wait out "Text file busy". `test (ubuntu-latest)` is green on main's run 52928987011. Filed stoic-tavern (other test binaries run scripts without waiting out a busy file, `afk`) and nutmeg-fire (`watch` orders claims of one second by session id, `afk`). The new ubuntu red on `a_work_stop_counts_a_gated_workers_time_under_workers` is sober-dish (open), reused rather than refiled. The worktree removal is left to the drive. Nothing in Not yet specified or Out of scope changed.

2026-12-31: filed pale-ladder from decisions f493 (`afk`): 14 keys that greencrag's P6 surface list marks `| unmapped:` at relais `f51297b7c8` need Scenarios. Nothing in Not yet specified or Out of scope changed.

2027-01-01: folded sage-lion (PR #1870, merged; the ticket on origin/main reads closed). After the build reuse, 51% of `cli-probe` runs hold their slot under 30 s, against 0.3% before; the median fell from 219 s to 30 s. Filed normal-boot (record why each `cli-probe` run built cold, and count the causes behind the 49% of runs of 30 s or more, `afk`). Nothing in Not yet specified or Out of scope changed.

2027-01-01: folded stark-trout (PR #1898, merged as 45d38b8466; the ticket on origin/main reads closed). The Intel red was the test, not #1841: `a_pending_key_with_no_process_is_retried_once` read a slow `pgrep` as a live process; the test now stubs `pgrep` for its one session id, and `test (macos-15-intel)` is green on main's run 53123741045. The leftover to close or fold glib-mango is folded into glib-mango (open), reused rather than refiled: its note names #1898 as the likely fix. The worktree removal is left to the drive. Nothing in Not yet specified or Out of scope changed.

2027-01-01: folded long-flame (PR #1897, merged as 2330790aff; the ticket on origin/main reads closed). `test (macos-15-intel)` was already repaired by #1794, so no code changed. Filed violet-bluff (`a_second_ctrl_c_ends_the_wait_for_a_killed_read_s_output` failed on the macOS Intel job at 89a07c990 and passed at ecf282c161, `afk`). The two other Intel reds named in the answer, `a_pending_key_with_no_process_is_retried_once` and `a_probe_answers_on_a_listener_and_fails_on_a_closed_port`, are glib-mango and merry-seal (open), reused rather than refiled. Nothing in Not yet specified or Out of scope changed.


2027-01-02: folded f292 (PR #1939, merged as f9df4901fa; the ticket on origin/main reads closed). The main-red recount found no rise, so no sample read. The plan's rollback condition is met on garage-operator; the guard stays on and the jobs cache is to be fixed. Filed rare-eagle (main-red guard caches a run's jobs by run id, `afk`) and speedy-hill (check relais's main-red reports for false reds, `afk`). Nothing in Not yet specified or Out of scope changed.

## Not yet specified

None.

## Out of scope

- [Cap the greenspotter-cli-probe pre-push wait for a host slot](square-donkey-cap-the-greenspotter-cli-probe-pre-push-wait-for.md):
  no change in relais. The push path already caps the probe's slot wait at
  `warnSlotWait`. The 96-minute waits were background rehearsals, which hold no
  push; shortening them is greengate's rehearsal policy, past this map's
  Destination.
- A report-only-new-groups change to the `greenspotter-size-tree` gate
  (ADR-0089's signal, `code.size-signals`). f88 did not take it; greenspotter
  follow-up f06 records it as the person's call.
- A configurable build limit for `greenspotter cli-probe`, or reuse of an
  existing binary by the probe (f157). Both are greenspotter changes, past this
  map's Destination: `greenspotter cli-probe`'s 600 s `BUILD_DEADLINE` is set in
  greenspotter, not in `greenspotter.toml`, and the gate line is vendored from
  its pack. Filed there as greenspotter follow-up f10, not here.
- Adding `waits_on` to homelab fair-donkey: a homelab ticket, past this map's
  Destination. Filed in homelab's follow-ups map as alert-guitar, not here.
