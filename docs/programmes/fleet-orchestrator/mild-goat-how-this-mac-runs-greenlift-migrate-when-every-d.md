+++
type = "grilling"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# how this Mac runs greenlift migrate when every drive session holds a claim

## Question


fluent-ferry is held: `greenlift migrate` refuses while the orchestrator runs or a claim is held, and every
drive session holds a claim. Decide how the migration runs with no person: for example a one-shot job
outside any session (launchd) that stops the orchestrator, waits for claims and runs to end, migrates,
installs and starts it again, with `greenlift migrate --revert` on failure. The other choice is to hand it
to the person as a `hitl` ticket. The steps are in fluent-ferry's `## Handoff`.

## Answer looks like

One way chosen, and the ticket that carries it out filed.

## Resolution

gist: a one-shot launchd job outside every session drains the Mac, migrates, swaps the binary and reverts on failure; the person arms it with one command, since it installs the plugin.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/mild-goat-how-this-mac-runs-greenlift-migrate-when-every-d.md

**Decided.** The one-shot job. It is a script in this repository, built, reviewed
and merged by an afk ticket. The person starts it with one command, at any time and
with no session to close, and the job does the rest alone. Nothing was changed on
this machine by this ticket.

**Why the person arms it.** The switch needs the plugin installed again: greenlift
0.129.0 asks for `greenlift:greenlift-worker-*` agents (`native.rs`), and the
installed plugin (0.123.0) ships only the `relais-*` ones, so runs would stop
dispatching. That install also records the session-routing and learning envelopes
(`crates/greenlift/src/cli/install.rs`, `install_routing_envelope` and
`install_learning_envelope`), which the relais plugin's guard keeps for the person: it
refused this session a command naming that install. A job an agent arms would do
the same thing out of the guard's sight, so no agent arms it.

### What was found, 2026-12-30

- `greenlift migrate --dry-run` (0.129.0, on the live state) refuses for seven
  causes. Four end with a drain: the orchestrator is not stopped, one run is
  not over, 5 sessions hold claims, a coordinator answers on `relais.sock`. The
  in-place marker of `run-663d21eef0dfd-14089` belongs to that run. Two need a
  step: `~/.local/state/greenlift` holds what the rolled-back 0.129.0 wrote, and
  `kb-vision-wt-divine-canyon` is no checkout (only `.vite` is left).
- What ticks here is `~/.local/bin/relais-tick-loop`, in a herdr pane. It is not
  launchd because macOS Local Network privacy blocks what launchd starts from
  the LAN proxy (the script's own header). The job starts no model and needs no
  LAN, so launchd suits it; it must never become the tick.
- The live hooks call `/usr/local/bin/relais hook`. With the new binary in place
  before the migration, hook calls would write a fresh
  `~/.local/state/greenlift`. So the migration runs first, from a staged copy.
- Tried in a scratch `HOME` with both binaries: with the stray directory moved
  aside, `migrate` exits 0; the 0.125.0 binary then reads the same ledger through
  the symlink; `migrate --revert` exits 0 and 0.125.0 reads its state again. Both
  use ledger schema 53. The stop file moves with the state. Not tried: the
  refs of real checkouts, launchd, and the plugin install.
- `migrate --revert` warns it is safe only before greenlift's first run on the
  moved state. So the point of no return is `orchestrator start`.

### What the job does, in order

1. **Arm (the person's command).** It prints these steps, the plugin install and its
   envelopes among them, and asks. It stages the release (v0.129.0, or a newer one on
   ledger schema 53) under `~/.local/state/greenlift-cutover/`, checked against
   `SHA256SUMS`, with a copy of the installed binary beside it.
2. **Stop.** `relais orchestrator stop --reason "greenlift cutover"`. A stop
   already in force is someone else's: the job goes on and does not lift it.
3. **Drain, at most 12 hours.** Poll until no claim, no open run, and no detached
   `stranded`, `reap` or `sweep` pass is left. The tick loop keeps running, since
   it frees dead claims. The job ends no session. At the wall it lifts its own stop
   and records `drain_timeout` with the holders.
4. **Freeze the tick loop.** `SIGSTOP` the supervisor and its child, wait for a
   running tick to end, then `relais coordinator stop`. A tick between the rename
   and its symlink would make the old directory again. Every exit path sends
   `SIGCONT`.
5. **Clear.** Check that no 0.129.0 process is left, then rename
   `~/.local/state/greenlift` to `greenlift.rolled-back`, and move the
   `kb-vision-wt-divine-canyon` leftover to the staging directory. An in-place marker
   left by an ended run is moved there too when its tree is clean; a dirty tree
   fails the job and is named.
6. **Migrate** with the staged binary: `migrate --dry-run` must exit 0, then
   `migrate`. A refusal goes back to step 3 while the wall allows.
7. **Swap.** Rename the new binary into place as `/usr/local/bin/relais` and
   `/usr/local/bin/greenlift`, then install the plugin and hooks at the user level, as
   [raw-fabric](../relais-modularise/raw-fabric-this-machine-switches-to-greenlift.md)'s
   runbook does. Exit 0 and 13 pass (13: the unsorted `settings.json`).
8. **Verify, still stopped.** The version is the staged one; `doctor` names the
   greenlift directories and the same count of repository grants as before; the
   ledger's run count is not lower; a thawed tick loop finishes one pass.
9. **Start.** `greenlift orchestrator start`, only when the stop is still the
   job's own.

**On a failure in steps 5 to 8:** freeze the loop, `greenlift coordinator stop`,
`greenlift migrate --revert`, put the old binary and its plugin back, thaw the loop,
and lift the job's own stop. If the revert itself fails, the stop stays in force and
the receipt says so: a stopped fleet is safer than one split over two states.

**Shape.** A launchd agent with `RunAtLoad` and no `KeepAlive`, its plist in
`~/Library/LaunchAgents`, so a login after a reboot resumes it from a phase file. It
removes its plist when it ends. Each phase and the outcome go to
`~/.local/state/greenlift-cutover/receipt.json`. The script neither reads nor edits
`machine.toml`, and grants no trust.

### Why not the others

- **All of it by hand:** raw-fabric's runbook closes every session and is pasted block
  by block. Only the plugin install needs the person's word.
- **A job an agent arms:** see "Why the person arms it".
- **Migrate and swap, plugin later:** runs would not dispatch until the plugin came.
- **A drive session, or a child of one:** it holds the claim the migration waits
  for, and a child can end with it.

### What it costs, and what it leaves

- The Mac's drive starts nothing during the drain, up to 12 hours.
- 0.129.0 is the stock build. The installed `0.125.0+fabric.1` also carries the
  shared-primary client, and relais-fabric still pins relais v0.125.0. The Mac has
  no such client until relais-fabric moves to greenlift
  ([genial-violin](../relais-modularise/genial-violin-homelab-and-fabric-names-follow-greenlift.md),
  [jazzy-copper](../relais-modularise/jazzy-copper-fabric-bump-script-follows-the-greenlift-crate-p.md)).
  Arming refuses if this Mac's coordination is `external`.
- Interactive sessions open across the switch keep the old plugin until they
  restart.
- raw-fabric keeps the rest: Homebrew, `chezmoi apply`, the trust grant and the tap.

### The tickets that carry it out

A ticket session files nothing: the fold files these from this session's `leftovers:`.

1. afk `task`, "build the one-shot job that switches this Mac to greenlift", blocked by
   [lucid-rain](lucid-rain-stop-the-0-129-0-processes-the-rolled-back-insta.md). Done
   when the script is merged, with the switch, a revert from each of steps 5 to 8 and
   the drain wall shown on a scratch `HOME`. It does not arm the job.
2. hitl `task`, "arm the job that switches this Mac to greenlift", blocked by 1, with
   the one command.
3. [fluent-ferry](fluent-ferry-install-relais-v0-129-0-on-this-mac-the-build-th.md)
   becomes blocked by 2, and only reads the receipt and `relais --version`.
