---
status: done
branch: prog/follow-ups/f190-herdr-programme-map-pane
repos: [relais]
ticket: relais:follow-ups/f190-herdr-programme-map-pane
plan-id: p-01M9YAGJD6H4W3FRYZHAW7PEEC
---
# Each programme tab in herdr shows its ticket map, scrolled to the tickets being worked

## Review panel

👉 **Decide:** none — approve if the anchor being the leftmost worked ticket by graph position (not lowest id) matches "focus on t12".
📍 relais · 3 phases · 1 release · next: Phase 1 (layout + `--once`). Panel: backend, lang:rust, tui, unix, ux-research, game-ux (sonnet-5-5), codex.
**Changed by review:** `poll`-based input loop and signal flags; first follower split explicitly below the map; hidden counts show off-screen worked tickets.
**Verdicts:** 7 approve-with-changes; 16 carried into implementation; words 1697 → 2265 (×1.33, Codex and signal fixes are defect fixes); remove 0, merge 0.

📄 Full reviews: [2026-12-16-herdr-programme-map-pane.reviews.md](2026-12-16-herdr-programme-map-pane.reviews.md)

## Context

The tick opens one herdr space per repository and one tab per programme
(f164), with one follower pane per running ticket session; since this
morning (`feat/herdr-live-only`) a tab exists only while its programme has a
live session. The person sees the sessions but not where they sit in the
programme: what they unblock, what is ready next, how much is closed. Asked
by the person on 2026-12-16: a terminal view, one pane per programme tab
showing all its tickets as a graph, scrolled horizontally, the window kept
on the tickets currently worked — "if working on t12 and t21, focus on t12
unless both fit the window". Feature map: later, not in this plan.

## Picture

```
 space "relais" > tab "fleet-orchestrator"
 ┌──────────────────────────────────────────────────────────┐
 │ fleet-orchestrator ●2 working ◆3 ready ✓31 closed follow │ map
 │ ✓ t05 tick owns… ─┬─ ● t12 pause one… 14m ─┬─ · t30 dig… │ pane
 │ ✓ t06 claims ar… ─┘  ◆ t13 kill switc…     └─ · t31 spe… │
 │ ✓ t07 session s…     ● t21 rearm giv…  3m     ◆ t33 ◂t07 │
 │ ◂ 2                                                  3 ▸ │
 ├────────────────────────────┬─────────────────────────────┤
 │ t12 (follower)             │ t21 (follower)              │ ticket
 └────────────────────────────┴─────────────────────────────┘ panes
```

Columns are dependency depth, left to right.

## Decisions

- **Command.** New `relais programme graph <dir>` (the programme
  directory, like `frontier`/`show`). It runs full-screen
  until `q`, Ctrl-C or a signal only when stdin and stdout are both
  terminals; otherwise, and with `--once`, it prints one frame as plain
  text (no ANSI escapes) and exits, never prompting. `NO_COLOR` or
  `TERM=dumb` drops colour in interactive mode; status still reads from
  glyph and bold/dim. Size for `--once`: `--width`/`--height` (rejected
  without `--once`), then `COLUMNS`/`LINES`, then `TIOCGWINSZ`, then 80x24.
  Frames are written with `write_all`; a broken pipe exits 0 quietly.
  Exit codes: 0 frame printed or quit; 1 load failed (what failed, why,
  and `relais programme show <dir>` on stderr, nothing on stdout; the
  interactive first screen shows the same); 2 usage error; a signal exits
  128+n. It reads only, as `frontier_command` does
  (`crates/relais/src/cli/programme.rs:325`): `found.load` +
  `programme.standings(gate, view_store(), now)` with `Fetch::LastFetch`.
  The tick fetches origin on every pass (`Fetch::Origin`,
  `cli/programme/drive.rs:2314`), so the map is at most one tick old.
- **Worked = a live session, not a standing.** `Standing::InFlight` also
  covers branch holds and claims with no session behind them (today:
  f118, f148, f150, 1–2 days old). A ticket is *worked* when its newest
  launch record is not dead (`sessions_from_records`, `herdr.rs:699`, the
  source `reap` and the follower panes already use); its age is from
  `launched_at`. An in-flight ticket with no live session is drawn `◐`
  (held by a branch or claim), plain style, and is never focused.
- **No new dependency.** Raw mode, alternate screen, hidden cursor and
  `TIOCGWINSZ` through `libc` (already in the lock; moved from relais's
  unix dev-dependencies to its unix dependencies), plain ANSI escapes. In
  raw mode Ctrl-C is the byte `0x03` and quits like `q`. SIGINT, SIGTERM
  and SIGHUP handlers only set an `AtomicBool`, installed without
  SA_RESTART as at `greenlift-core/src/procs.rs:2576`; use `poll` with a
  250 ms timeout and VMIN=1/VTIME=0. A poll timeout means idle, not EOF;
  read only when input is ready, and handle hangup/error readiness and
  interrupted calls explicitly. Add a PTY test that sends no input for
  five seconds, asserts the viewer remains alive, then sends `q` and
  verifies terminal restoration. Terminal state
  is restored, in one `write(2)`, on `q`, Ctrl-C, SIGINT, SIGTERM and panic
  (a guard's `Drop` plus a panic hook); on SIGHUP (herdr closing the pane,
  the usual end), a write error, or a stdin read error or EOF (EIO on a
  closed pty) it exits without writing to the gone tty. All terminal code
  sits in a `#[cfg(unix)]` module, each `unsafe` with a `// SAFETY:`
  comment. On Windows the interactive mode is absent: `graph` behaves as
  `--once`.
- **Layout.** Column = longest `blocked_by` path within the programme
  (blockers in other programmes are ignored). Detect cycles before depth
  assignment; a cycle is a layout error naming the involved ticket ids,
  using the same startup/refresh error presentation as a failed load.
  Add self-cycle and two-ticket-cycle tests that terminate with a
  diagnostic, including a refresh retaining the last good frame.
  Within a column, ticket id
  order. A node is one line, 24 cells: status glyph, short id (the id up to
  its first `-`), name cut with `…`, and for a worked ticket its age
  (`format_age`, `frontier.rs:67`). A column taller than the pane's body
  spills into extra sub-columns of the same depth, so the graph grows only
  sideways.
- **Small panes.** Below 40x6 the frame is one line, `map needs 40x6;
  pane is WxH`. In narrow panes the name is cut before the id and glyph;
  every line is at most the width (golden frames at 60 and 40 columns).
- **Edges.** Drawn with box characters in a gutter between adjacent
  columns, one lane per target ticket, up to 4 lanes; an edge that skips a
  column, crosses a spilled sub-column or overflows the lanes is written
  as `◂t07` at the head of the target's name instead.
- **Styles.** worked `●` bold bright; ready (`Frontier`) `◆` cyan; held by
  a branch or claim, or `Held`, `◐` yellow; blocked `·` default; closed `✓`
  dim; out of scope `×` dim. Paused programme: the header says `paused` and
  no ticket is drawn as ready. `--ascii` (or `RELAIS_GRAPH_ASCII=1`) selects
  ASCII glyphs (`* + ~ . v x <`); they are also chosen when the locale is
  not UTF-8 or `TERM=dumb`, and the herdr map command passes `--ascii` if
  the live check finds herdr draws a glyph two cells wide. Both glyph sets
  are unit tested.
- **Focus rule.** Worked tickets are ordered by graph position (column,
  then row): the anchor is the leftmost. If all of them fit the window, the
  window centres the span that covers them. Otherwise its left edge is one
  column before the anchor and it takes the longest run of the following
  worked tickets that fits. With no worked ticket, the anchor is the
  leftmost ready ticket.
- **Scroll.** `←`/`→`/`h`/`l` move one column, `Home`/`End` go to the
  ends. Moving pauses following (the header shows `free · f to follow`);
  `f`, 30 s without a key, or a change in the set of worked tickets
  (never within 10 s of a key) follows again. No
  vertical scroll (spilling makes it unneeded). A footer `←→ scroll  f
  follow  q quit` is the first line dropped in a short pane; the `◂ N … N ▸`
  hidden-column counts also show the worked tickets they hide (`3 ▸ ●1`)
  and are part of the frame and of the golden test;
  `--help` lists the keys; the header always ends with a `? keys` hint.
- **Refresh.** Each second the command stats the repository's
  `FETCH_HEAD`, the claims directory and the launches directory, and
  reloads when one changed, or else every 60 s (Phase 1 measures one `standings` load on `follow-ups`, 175 tickets; if it is under 100 ms the stat watcher is dropped for a fixed reload); it redraws only when the
  frame changed. The size is read every 250 ms input wait, so a resize
  redraws at once. A load that fails keeps the last frame and puts the
  cause in the header.
- **Pane placement, inside `open`.** The pane is labelled `map` (constant
  `MAP_PANE` in `herdr.rs`; ticket ids never equal it). `open`
  (`herdr.rs:288`) takes an optional map command. For a `<repo>/<slug>`
  tab, once it knows the tab and has listed its panes: a `map` pane there
  is left alone (no extra call, never re-run); none and the tab is fresh →
  the root pane becomes the map and an explicit `down` split from that
  root creates the first follower. Use this bootstrap for a map-only tab
  too. Once followers exist, exclude maps from split candidates and count
  only followers: odd count splits `right`, even count splits `down`,
  giving the second and third followers the Phase 3 placement. Tabs
  without a map retain the existing split rule; none in an older
  tab → the map is split `down` off the tab's oldest pane. A missing map
  costs one rename + run (plus one split in an older tab), inside the same
  `Cli` time budget. The map step is best-effort: a failed rename, run
  or split is logged and never fails the ticket's open or queues an entry. The `sessions` tab and the legacy-pane reuse path in
  the `relais` workspace get no map. Pending entries carry the map command
  and replay through the same `open`. The command is `relais programme
  graph <repo root>/docs/programmes/<slug>`, built from the launch's
  repository root, never the session worktree (which is removed).
- **Map closes with its tab.** `reap` (`herdr.rs:585`) treats a `map`
  pane as neither keeping nor blocking the tab: a tab whose other panes are
  all reapable, or that holds only the map, is closed, map included.
  `close_up` (`herdr.rs:488`) closes the map pane, then the tab, when the
  map is all that is left. The map also closes its own pane (through the
  `close-pane` helper the follower uses) after 2 minutes with no live
  session in its programme, so an older binary's `reap` after a rollback
  still finds the tab empty. Two opens racing on one tab can make two
  maps: `reap` closes the newer.
- **Ticket.** f190 in `docs/programmes/follow-ups/` (next free id checked
  when filing), closed by this branch with a Resolution and `gist:`.

## Behaviour

- In a herdr programme tab, a `map` pane above the follower panes shows
  every ticket of the programme as a left-to-right dependency graph, with
  worked tickets highlighted and the window scrolled to the leftmost one
  and as many others as fit; the arrow keys scroll and `f` follows again.
- `relais programme graph <dir> --once` prints the same frame as text.
- When a programme's last session ends, its map pane closes with the tab.

## Features

- `features/work-programme-tickets.md`: new Scenario
  `### cli:relais programme graph` (Trigger: a person opens a programme's
  ticket graph; Outcome: every ticket is drawn by dependency depth with the
  worked ones in view). New Rules: "The graph keeps the leftmost ticket
  with a live session in view, and every other one that fits beside it.";
  "A herdr programme tab shows the programme's graph while it has a live
  session, and closes it with the tab."

## Phases

- [x] Phase 1 — pure layout and `--once`:
  `crates/relais/src/programme/graph.rs` (new; layout: depth, spill,
  lanes; focus window; frame as styled cells and as plain text),
  `crates/relais/src/cli/programme/graph.rs` (new, `--once` path),
  `crates/relais/src/cli/mod.rs` (`ProgrammeCommand::Graph`). Unit tests:
  chain and diamond depths; cross-programme blocker ignored; spill at a
  height; skip edge and lane overflow become `◂id`; focus with two worked
  that fit and that do not; branch-held never focused; none worked →
  leftmost ready; header counts; name cut. Integration test
  `crates/relais/tests/`: `graph --once --width 100 --height 12` on a
  fixture programme against a golden frame. Checkpoint: `--once` on
  `fleet-orchestrator` and `follow-ups` reads right.
- [x] Phase 2 — interactive loop in `crates/relais/src/cli/programme/graph.rs`: terminal guard (unix), input, refresh by
  stat, frame diffing; `crates/relais/Cargo.toml`: `libc` to `[target.'cfg(unix)'.dependencies]` with
  the justification comment `Cargo.toml` asks for; all terminal code sits in a `#[cfg(unix)]` module with `// SAFETY:` comments, and the gates include a Windows `cargo check`. Unix PTY integration tests (greenlift-core `testing` helpers): `q` restores termios; closing the master exits the process. Checkpoint: the live
  terminal checks below.
Unix PTY tests also cover SIGTERM (termios restored) and SIGHUP (exit,
  no write). Windows `cargo check` in the gates.
- [x] Phase 3 — herdr wiring: `herdr.rs` (`MAP_PANE`, the map step in
  `open`, `Pending` carries the map command, `reap` and `close_up` rules),
  `cli/programme/launch.rs` (`open_pane_for` passes the map command; the
  repository root through `Viewed`). Fake-`Api` tests: fresh tab gets the
  map as root and the ticket below; existing map is not re-run and costs no
  call; older tab gets the map split down; a replayed pending entry gets the
  map; reap closes a tab of map + ended panes; a live ticket keeps map and
  tab; `close_up` of the last ticket closes map and tab; `sessions` tab
  untouched; three tickets in a map tab split right then down; a tab whose
  tickets all ended splits its next ticket off a ticket pane, never the
  map; two maps → `reap` closes the newer; the map's 2-minute self-close. Then `features/work-programme-tickets.md`, `CHANGELOG.md`,
  ticket f190.

## Decision log

- 2026-12-16, Phase 1 measure: one `standings` load of `follow-ups` took 45.8 s (`frontier --all`: 38.4 s), almost all of it `branch_is_merged` on 320 `prog/` refs. Closed and out-of-scope tickets never read their branch (`analysis::standings`), so `Programme::standings` now judges only the refs of open tickets (`load.rs`, outside the named files): 5.1 s and 2.1 s, same in-flight count (4). Still over 100 ms, so the stat-triggered reload stays.
- 2026-12-16, Phase 1 checkpoint: column order was by text (`f105, f11, f111`); fixed to numeric (`id_order`, unit test).
- 2026-12-16, Phase 2 live check in herdr: the restore used `tcsetattr(TCSAFLUSH)`, which waits for the output to be read, so a viewer whose terminal nobody read never exited, through SIGTERM too (a leaked test process showed it). Now `tcflush(TCIFLUSH)` then `TCSANOW`, the leave sequence in one unretried `write(2)`, and a stop signal ends a blocked frame write; regression test added. macOS then leaves `PENDIN` set until the next read, so the PTY tests compare settings without it.
- 2026-12-16, Phase 2 live check: rows were written then cleared with `ESC[K`, which erased the last cell of a full-width row (`? key`, a missing `▸`); rows are now cleared with `ESC[2K` before they are written.
- 2026-12-16, Phase 2 commit: the repository's architecture rule allows `libc` only in `procs.rs` (`scripts/check-module-cycles.py`), so the plan's move of `libc` into relais's dependencies is replaced by safe wrappers in `greenlift-core::procs::terminal` (raw mode, restore, poll-and-read, size, stop signals); relais's `Cargo.toml` is unchanged. A Windows `cargo check` cannot run from this Mac (sqlite's C build needs MSVC); the terminal code is `#[cfg(unix)]` and the release workflow builds Windows.

- 2026-12-16, Phase 3 live check in herdr: herdr lists a fresh tab's root pane before it is named `map`, so it counted as a follower and the first ticket split right of the map; it is now dropped from the followers, and the fake test lists the root pane as herdr does. Then: map 184x28 on top, `t01` below, `t02` right of it, `t03` below `t02`.
- 2026-12-16, Phase 3 live check: `relais programme close-pane` of the three ticket panes closed the map, the tab and the space; a map started alone in a throwaway space (no worked ticket) closed itself and its space within 150 s, leaving no graph process.
- 2026-12-16, Phase 3: the `idle` header shows only on the live screen (a `Surface` argument to `frame_scrolled`), so the `--once` frames are unchanged.
- 2026-12-16, implementation review: `--width`/`--height` are refused only when the full-screen viewer would run, and honoured whenever the output is one frame (a pipe included), as the unix plan reviewer asked in round 2; the help now says they apply to `--once` output. Ctrl-C exits 130 like a real SIGINT; `q` exits 0. The open places the ticket's pane before the map, so a concurrent `reap` never sees a map-only tab mid-open (re-checked live: same layout).

## Non-goals

Feature map (later). Jumping from a node to its follower pane (herdr's
`pane focus` only moves by direction). Vertical scroll. Changing follower
panes or the space/tab placement.

## Code review

- relais: backend, lang:rust, tui, unix

## Verification

- `cargo test -p relais --lib -- graph herdr`, the `--once` golden test, and
  the other push gates via `greengate land` (clippy included).
- Live terminal, built binary, a throwaway herdr pane at 100×20 and 60×20:
  `relais programme graph docs/programmes/fleet-orchestrator` draws the
  frame; arrows scroll; `f` follows again; a resize redraws; `q` and
  Ctrl-C restore the terminal (shell prompt intact); closing the pane
  leaves no stray process; `●◆◐◂✓` take one cell each in herdr (else the
  ASCII fallback is switched on). `--once` on `follow-ups` (175 tickets,
  no edges) spills into columns.
- Live herdr placement with the built binary on a throwaway workspace:
  the map is the root pane and the ticket pane is below it; a second open
  does not re-run the map; `relais programme close-pane` of the ticket
  closes the map and the tab.
- After release (the tick runs the installed binary): the next ticket
  launch shows the map above its follower, scrolled to it; the tab closes
  when its last session ends.

## Outcome

Observed on 2026-12-16, before the push:

- Tests: `cargo test -p relais --lib -- herdr graph` → pass → 88 passed (62 herdr after the `open`/`reap` split); `--test programme_graph` (goldens) 6 passed; `--test programme_graph_tty` 6 passed (after the review fixes); launch/follow lib tests 75, `programme_session` 44, `programme_claims` 17, greenlift-core `procs` 25 passed; clippy `-D warnings`, fmt and `check-module-cycles.py` clean.
- Live terminal (herdr pane, built binary): frame drawn; → scrolls and shows `free · f to follow`; `?` overlay; `f` follows; a split resize redraws; `q` exits 0 and Ctrl-C exits 130 (live: `EXIT=130`), termios unchanged; a programme that never loaded, then `q`: the cause and `see: relais programme show …` on stderr, exit 1 (live); closing the workspace kills the viewer; `●◆◐✓…◂▸×·` one cell each, so no ASCII switch. `--once` on `follow-ups` spills into columns.
- Live herdr placement (throwaway space, real `herdr::open` three times): map 184×28 on top, `t01` below it, `t02` right of `t01`, `t03` below `t02` (after the fix in the Decision log); the second and third opens did not re-run the map; `close-pane` of the three tickets closed the map, the tab and the space.
- Self-close: a map alone in a throwaway space with no worked ticket closed itself and its space within 150 s; no graph process left.

## Implementation review

- implementation-review (opus): approve-with-changes after round 1 + 2 deltas; 11 rule findings fixed (flag enums, output params, global, catch-all arms, names, stale Outcome); deliberate: no unit test for exit 1 or the 10 s retry (checked live); 120k+87k+56k, 125+163+87 s.
- backend (sonnet): approve-with-changes; reap race (ticket pane before map), reload off the loop, stamps before load fixed; deliberate: load failure shown before the close notice; 70k+41k+21k.
- lang:rust (sonnet): approve; standings index, panic hook once, one `Loaded` fixed; deliberate: String herdr errors and `&str` kinds predate the branch, filed in the inbox; 68k+41k.
- tui (sonnet): approve; first-load failure kept on stderr, headers lead with the next step, help lists keys; 53k+40k+21k.
- unix (sonnet): approve; Ctrl-C exits 130, `q` with nothing loaded exits 1, `--width`/`--height` scope in the help (Decision log); 55k+40k+20k. Drift: `procs.rs` and `cli/mod.rs` are shared, not mapped to this feature.

<!-- panel: repos=relais adds=screen reviewers=backend,lang:rust,tui,unix,ux-research,game-ux body-sha=af068287cdc1 -->
