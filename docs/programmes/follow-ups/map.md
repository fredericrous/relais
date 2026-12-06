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
- [f28](f28-tool-call-catch-answers.md) (2026-11-25, open): check that the
  plugin's other `tool.call` `.catch` answers reach the caller; f25 saw the
  guard's ignored when its hook threw.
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

## Handoff

**Paused 2026-12-05 (the person).** Start no new drive wave here until homelab agents-many-nodes an-t05 (relais runs headless in a Substrate actor) has closed. Extended 2026-12-06 by the person: an-t39 and t54, the first condition, have both merged. Extended again 2026-12-06 by the person: an-t05 closed, but no worker runs in an actor yet, so the pause held until homelab agents-many-nodes an-t41 (a worker run in an actor) closed. an-t41 closed the same day, but `relais programme launch` still starts every ticket session on the laptop, so the person extended it a third time: it now holds until homelab agents-many-nodes an-t42 (a programme ticket session launched in a cluster actor) has closed. The laptop is saturated (14 sessions, load 56 to 332), which also keeps the quiet-host tickets (blue-factory t53, relais t18) from closing. Tickets already in flight finish as usual. A driver that reads this reports `parked: paused` and stops. Lift the pause by deleting this paragraph.

2026-11-29, boundary 3 (f36 closed): greengate #564 (23296b1b) pins
greentopo 3.0.1 and refreshes the pack; its CI passed on the first push.
Earlier, 2026-11-28, boundary 3 (f35 closed): f35 merged in greengate as #561
(5e67b7e2). It is unreleased, so the greenrack live land waits on f49.
Earlier, at boundary 5 (v0.93.0 released): f33 shipped (#637). v0.93.0 also
carries an-t35 (`relais counter`), #636 (a first settle answered unknown is
logged) and #638 (`learn cycle --json`). It is installed here through brew;
the plugin runs the installed binary, so f33 is live. Filed f46 (a Windows
wall-clock flake in `timeout_rerun`). The `setup_keeps_one_slot` flake is
being worked by another session on `fix/flaky-setup-slot-poll`. Earlier:
f29 shipped in v0.87.0, f24 and f25 in v0.84.0, f27 in v0.85.0, and f26 in
v0.86.0. The plugin was reinstalled at 0.86.0 on 2026-11-25 at 22:19, so f24
to f27 are live.

- Done: f12, f13, f14, f15, f17, f18, f19, f20, f21, f24, f25, f26, f27, f29, f30, f31, f32, f33, f34, f35, f36.
- Next:
  - A greenrack land with a cluster gate lands green (f49), due
    2026-12-02, once a greengate release carrying #561 is installed.
  - Recount home drifts by cause over a week of v0.93.0 rows (f47), due
    2026-12-05. f08 closed 2026-11-28.
  - Check the plugin's other `tool.call` `.catch` answers (f28), ready.
  - Fix or widen the Windows `timeout_rerun` work budget (f46), ready.
  - A pin row's model matches the model its subagent ran (f22), due
    2026-12-01.
  - A week of relays adopts every handoff (f16), due 2026-12-02.
  - A week of worker stops settles within 60 s (f23), due 2026-12-03.
  - f16, f22 and f23 are counted from the first session after
    2026-11-25 22:19 (the reinstall).
  - Now that the plugin is reinstalled: `pgrep -fl <worktree>` during a live run lists no
    driver pid, and `pgrep -fl 'relais run'` still lists it (f26 pilot).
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
    `.catch` returned. Unverified live or for other hooks; a guard catches
    its own `$` failures inside the hook body (f25).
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
- Your steps: none. The plugin reinstall (0.86.0, 2026-11-25 22:19) is
  done.

## Not yet specified

None.

## Out of scope

None.
