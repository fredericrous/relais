---
status: done
ticket: relais:fleet-orchestrator/nutty-fawn-say-refused-says-its-line-once-across-drive-pass
branch: prog/fleet-orchestrator/nutty-fawn-say-refused-says-its-line-once-across-drive-pass
repos: [relais]
adrs: [ADR-0122]
plan-id: p-01MB2BMZMMHZ47330TYN4D9FGP
---
# say-refused says its line once

## Review panel

📍 relais · 1 phase · 1 release · 497 words · next: implement phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6); codex (gpt-6-astra).
**Verdicts:** 3 approve-with-changes, 1 approve; 4 carried (1 codex); words 387 → 497 (×1.28).
👉 **Decide:** none — approve if one marker file per refused session is acceptable.
**Changed by review:** the marker keeps the node; an unwritable marker is tested; dry and hand runs are tested apart.

## Picture

```
 today                          after this plan
 pass 1 --> report refused      pass 1 --> report refused + marker
 pass 2 --> report refused      pass 2 --> (marker there: silent)
 pass 3 --> report refused      pass 3 --> (marker there: silent)
```

The tick says a refused report on the first pass and leaves a marker, so later passes stay silent.

## Goal

From jade-grouse (PR #1634): an ended session whose lease was taken over stays
the ticket's newest launch on this node, so `say_refused` prints
`report of <session> refused: …` on every tick, once a minute. It should print
it once per session.

## Behaviour

- A tick pass says the line the first time and writes
  `<programme dir>/refused-<session>`. Later tick passes that find the file say
  nothing. The report is still refused on every pass: no event, no push.
- The marker holds the node the line named, or nothing when it could only say
  `another holder`. Such a line is said once more when the row first names the
  node, since `lease lost` is said only of a session found running. Once a node
  was named, later ticks stay silent, whatever node the row names, also for a
  refusal that lapses and comes back.
- A drive run by hand still says it each time, as `lease lost` does, since the
  person asked for that pass. It writes the marker too.
- A dry run always says `would refuse report of …` and writes nothing.
- When the marker cannot be written, the pass warns with its path and the line
  is said again next pass, as for `lease lost`.

## Non-goals

What is refused and when; the `lease lost` lines; removing old markers
(`fenced-<session>` is kept the same way).

## Code review
- relais: none — one function and its test; implementation-review covers it

## Phases

- [x] Phase 1 — the marker in `say_refused` in
  `crates/greenlift/src/cli/programme/drive/fleet.rs`; tests through
  `read_launches` in `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`;
  the line's description in `docs/cli.md` and `docs/shared-state.md`; the
  release note `changes/refused-report-said-once.md`.

## Verification

- `cargo test -p greenlift --bin greenlift drive::fleet`: a new test runs two
  tick passes over an ended session whose row names another node: the line on
  the first, nothing on the second, and no event on either; a hand drive says it
  again; a dry run says it with the marker there, and on a fresh scene writes
  none; a hand drive on a fresh scene writes it, so the next tick is silent.
- A line that named no node is said again when the node is known, then no more.
- With the pass's own directory made a file, each of two tick passes says the
  line and puts a warning with the marker's path in the pass report.
- The new test fails with the marker check taken out, then passes restored.
- `cargo fmt --check` and `cargo clippy -p greenlift --all-targets -- -D warnings` exit 0.

## Decision log

- 2026-12-30 — `features/share-state-between-nodes.md` states the once-per-session rule too: it reached main during this work.
- 2026-12-30 — a marker that exists but cannot be read is warned about and left alone, and the line is said again (implementation review).
- 2026-12-30 — the failure test puts a directory at `.refused-s1.partial` (write) and at `refused-s1` (read), since a file as the pass's own directory now fails the read first.

## Outcome

- Two tick passes, row on `homelab` → one line, then none, no event → as expected (`a_tick_says_a_refused_report_once`), with the hand drive and the dry run saying it after the marker.
- Fresh scene: dry run, hand drive, tick → no marker, marker, silence → as expected.
- Unnamed or this-node row, then `homelab`, then `third` → said, said, silent; a hand line naming this node leaves `homelab` in the marker → as expected.
- Unwritable or unreadable marker, two ticks → the line and a warning with the marker's path on each → as expected.
- `cargo test -p greenlift --bin greenlift drive::fleet`: 37 passed, 0 failed. With the marker check taken out: exit 101, 3 of the new tests fail; restored.
- `cargo fmt --check` exit 0; `cargo clippy -p greenlift --all-targets -- -D warnings` exit 0 (again in the commit gate). Implemented by relais run-663d0881ab11c-167cf, accepted.

## Implementation review

- Round 1 approve-with-changes (98k, 48 s): marker read errors swallowed, fixed; plan open and feature file unnamed, fixed here.
- Delta approve-with-changes (34k, 29 s): read error resolved; the rest is this plan's text, fixed here.

## Full reviews (reference)

Round 1: backend approve-with-changes (2 medium: false "refused for good" reason, unwritable marker untested; 37k, 39 s), lang:rust approve-with-changes (1 medium: untested paths, 1 low: same reason; 35k, 40 s), tui approve-with-changes (1 medium: the marker hides the node, accepted; 1 low: a `next:` line, rejected as outside the ticket; 19k, 20 s), unix approve-with-changes (2 low, same as backend; 27k, 29 s).

Round 2: every round-1 finding resolved. unix approve (14k, 9 s). Carried into implementation:

- backend, low (26k, 30 s): a line that names no node never empties a marker that names one.
- lang:rust, low (34k, 28 s): test that a third node stays silent.
- tui, low (16k, 16 s): a line naming this node counts as naming none.
- codex, medium: write the marker to a temporary file and rename it, as `fence` does.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=f99e63085d18 -->
