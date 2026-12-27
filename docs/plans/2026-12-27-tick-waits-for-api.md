---
status: active
branch: prog/follow-ups/loyal-gem-the-tick-starts-ticket-sessions-while-the-api-is
repos: [relais]
adrs: []
ticket: relais:follow-ups/loyal-gem-the-tick-starts-ticket-sessions-while-the-api-is
plan-id: p-01MATFB6STA4TFCA7FRWZHSYX3
---
# The tick waits for the API

## Review panel

👉 **Decide:** none; a ticket agent runs it (programme approval).
📍 relais · 2 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex. 📄 Full reviews: [sidecar](2026-12-27-tick-waits-for-api.reviews.md)
**Changed by review:** old records cannot re-trip; only the probe variable reaches launchd; gate resolved before reservations.
**Verdicts:** 8 approve-with-changes, 1 approve; 10 carried; words 603 → 1000 (×1.7, fixes of undefined behaviour).

## Goal

While the API cannot be reached, a drive pass starts no ticket session and no
event run. It comes back on its own with a doubling, jittered wait, and then
starts the interrupted tickets first.

## Non-goals

- Hand `relais programme launch` / `relaunch`, and cluster launches.
- API errors that are not connection errors (429, 5xx, a proxy whose upstream is down).
- An HTTP request to the API: the probe is a DNS lookup and a TCP connect.
- Jitter on refused successor launches: they never touch the API.

## Code review

- relais: backend, lang:rust, unix (tui left out: two new pass-log lines only)

## Picture

```
a session or event run ends on ENOTFOUND
        | note(ended_at)
        v
  gate TRIPPED --(now < retry_at)--> start nothing, say so
        | now >= retry_at
        v
  probe: DNS + TCP --fails--> failures+1, wait 60*2^n, max 600, jittered
        | answers
        v
  gate CLEAR --> interrupted tickets first, then salvage, bumped, ...
```

The gate is one host-wide file: an error trips it and only a probe clears it.

## Behaviour

Decisions (`decided-by: agent (ADR-0080)`):

1. **Probe, but only after an error.** With no connection error on record a
   pass makes no network call. A launch or an event run that ended on one
   (`launch::network_down`, t36's list) trips a host-wide gate in
   `<state>/orchestrator/outage.json`. An error counts only if its result file
   changed after both the last successful probe and the newest error already
   noted, so a record read again never re-trips the gate.
2. **The file.** Every read-change-write, probe included, holds `outage.lock`;
   writes are atomic. A busy lock reads as tripped. An unreadable or
   unparseable file is warned about, read as clear and rewritten.
3. **While tripped** the walk starts nothing and no event run starts. The gate
   is resolved (the probe made when due) in each map's `prepare`, after it has
   noted its errors and before event reservations and walk eligibility; the walk
   and `run_events` then only read it. A map's interrupted ticket and its event
   retry are both eligible in the pass whose probe answers. The report and `pass.log` say `api unreachable since
   <t>: <host:port> <cause> (<n> failed probes); starting nothing, next probe
   <t>; GREENLIFT_API_PROBE=off disables this check`, never `idle: nothing to
   start`. The `network_down` budget event is written once a day, which the
   notifier already pages. The exit status is unchanged. The pass that clears
   the gate says `api reachable again (unreachable since <t>)`.
4. **Dry run** reads the gate, says the same line, and neither probes nor
   writes `outage.json`, `pass.log` or an event.
5. **Backoff.** The nth failure waits `min(60·2^(n-1), 600)` s with equal
   jitter (half fixed, half drawn). A new error within 600 s of a successful
   probe counts on from the last n, so a probe that answers while sessions
   still fail backs off too. Errors noted while tripped do not raise n.
6. **Probe target.** `GREENLIFT_API_PROBE` (`host:port`, or `off` to disable
   the gate; a malformed value is warned about and ignored), else the proxy of
   `HTTPS_PROXY`/`https_proxy`, else `ANTHROPIC_BASE_URL`, else
   `api.anthropic.com:443`. The last two are read from the `env` of
   `$CLAUDE_CONFIG_DIR/settings.json` (default `~/.claude`), then the
   environment, as a session resolves them. URL userinfo is never printed.
   DNS lookup and TCP connect share one 10 s wall: they run on a helper thread
   awaited with `recv_timeout`. `GREENLIFT_API_PROBE` alone joins the watcher's
   `KEPT_ENV`, so a launchd tick sees it after a reinstall; the proxy and base
   URL variables are not copied into the job file.
7. **Interrupted tickets.** A ticket whose newest Mac launch ended on a
   connection error makes no `ended` event, and `read_stranded` makes none for
   its parked head. It joins `ready` (its branch is resumed) in its own set,
   ranked `interrupted`, above `salvage`. `events.json` counts each such
   session once per ticket; a launch that ends otherwise resets the count. The
   25th in a row makes the `ended` event instead, as t36 does for event runs.
8. **Event retries** that died of the network wait for the gate instead of the
   fixed 600 s, and their line says `retrying once the API answers, attempts
   kept`. With the gate `off`, and for a full disk, the 600 s stays.
9. **One helper.** `greenlift_core::backoff` holds the doubling and the jitter;
   the gate and `refusal_backoff_seconds` use it.

## Phases

- [x] Phase 1 — backoff helper and gate: `crates/greenlift-core/src/backoff.rs`,
  `crates/greenlift-core/src/lib.rs`, `crates/greenlift-ledger/src/successor.rs`,
  `crates/greenlift-programme/src/programme/outage.rs`,
  `crates/greenlift-programme/src/programme/mod.rs`
- [x] Phase 2 — the drive uses it: `crates/greenlift/src/cli/programme/drive.rs`,
  `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/src/cli/programme/drive/steps.rs`,
  `crates/greenlift/src/cli/programme/drive/queue.rs`,
  `crates/greenlift/src/cli/programme/drive/events.rs`,
  `crates/greenlift/src/cli/programme/drive/runs.rs`,
  `crates/greenlift-programme/src/programme/drive/store.rs`,
  `crates/greenlift-programme/src/programme/start_order.rs`,
  `crates/greenlift/src/install/watcher.rs`,
  `crates/greenlift/tests/programme_drive.rs`; with the docs, release note and
  ticket Resolution: `claude-plugin/skills/programme/SKILL.md`,
  `changes/tick-waits-for-api.md`,
  `docs/programmes/follow-ups/loyal-gem-the-tick-starts-ticket-sessions-while-the-api-is.md`

## Decision log

- 2026-12-27 — the panel's additions grew the body past ×1.25; kept, because
  each states a behaviour the first body left undefined or had wrong
  (`decided-by: agent (ADR-0080)`).
- 2026-12-27 — decision 7 changed after review: no `interrupted` tier. A cut-off
  ticket ranks in `salvage`, first within it, so ADR-0021 stands; `--json` says
  `salvage` (`decided-by: agent (ADR-0080)`).
- 2026-12-27 — files changed beyond the phases' lists: `launch.rs`,
  `drive/api.rs` (new), `drive/prepare.rs`, `drive/main_red.rs`,
  `drive/tick.rs`, the `drive` tests' constructors, `docs/cli.md`.
- 2026-12-27 — `Gate::read` removed: every reader peeks, so two readers never
  read each other as busy; a probe under way still reads as tripped.

## Carried into implementation

Listed after the backend seat's last read; none changes a decision it approved.

- `off` also disables the interrupted relaunch (decision 7).
- Tests: no event run while tripped, an interrupted parked head, a dry run on a tripped gate, a due event retry that starts in the pass whose probe answers.
- Decision 6: `HTTPS_PROXY`/`https_proxy` and `ANTHROPIC_BASE_URL` are what is read from `settings.json`; a busy lock says `outage gate busy; starting nothing this pass`.
- The held line names the watcher reinstall command; a dry run past the retry time says `probe due`.
- Event-run errors are noted in their own step before the gate is resolved.
- The probe wait polls the interrupt flag; a cancelled probe leaves the state unchanged.
- The gate holds Mac starts and local event runs only: cluster starts and cluster launch errors are left out.

## Verification

- A pass whose last launch ended on `ENOTFOUND` less than the wait ago starts
  no session and says `api unreachable` in `pass.log` (integration test, probe
  on a closed port).
- Once the probe answers, the same ticket is launched, tier `interrupted`, and
  a second pass over the old record leaves the gate clear (integration test,
  local listener).
- With a seeded SplitMix64 the wait doubles to 600 s and each draw lies in
  `[wait/2, wait]`; a new error within 600 s of a good probe waits as n+1 (unit
  tests).
- The 25th interrupted session in a row makes an `ended` event (unit test).
- `cargo test` for the touched crates. The test `World` sets
  `GREENLIFT_API_PROBE=off`, so no test reaches the real API and the t36
  network tests keep their assertions.
- Piloted run: the built binary's `programme drive --dry-run` on this
  repository, with `outage.json` unchanged by it.

Results, 2026-12-27, after the review fixes:

- `cargo clippy --workspace --all-targets -D warnings`: clean.
- `cargo test --workspace --no-fail-fast`: exit 0.
- The four gate tests of `programme_drive` (tripped then answered, dead event
  run, 25th session, count reset): pass.
- Piloted `drive follow-ups --dry-run` with a scratch `HOME` holding a tripped
  `outage.json` and a closed probe port: `api unreachable since …; probe due`,
  nothing started, the file's sha unchanged, no lock file made.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=3d22f5b5ed8e -->

## Implementation review

Round 1 on tree `330fab393c33`, five reviewers, all `approve-with-changes`;
every finding below is fixed (the tier one by ranking inside `salvage`).

- implementation-review: the `interrupted` tier above `salvage` contradicts `programme.start-order` (ADR-0021). Recommended: rank it inside salvage, sorted first, so no record changes.
- implementation-review: warn on a result file read error other than `NotFound` and keep the count (`api.rs:104-131`); put the discard reason on `outage.rs:411`; split `covered: bool` (`api.rs:124`); rename `value` to `node` (`programme_drive.rs:4169`); assert the `pass.log` line and the unchanged bytes after a dry run; record Verification results, list the changed files in the phases.
- backend, lang:rust: set `api_held` when `note`/`resolve` fails and name the gate directory (`api.rs:198`); a busy `note` must hold; test that another ending resets the count; `Gate::read` gives a false `Busy` between two readers.
- lang:rust: `let Target::At` in place of `Target::Off => Answered`; rename `outage::Error`; make `Outage` private; drop the set clone (`api.rs:155`).
- unix: add `api_held` to `--json`; document the target precedence in `docs/cli.md`.
