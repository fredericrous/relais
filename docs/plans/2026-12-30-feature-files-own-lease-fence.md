---
status: done
branch: prog/fleet-orchestrator/rapt-pocket-the-feature-files-agree-with-the-takeover-and-ow
repos: [relais]
adrs: [ADR-0099, ADR-0122]
ticket: relais:fleet-orchestrator/rapt-pocket-the-feature-files-agree-with-the-takeover-and-ow
plan-id: p-01MB2DSG12QB101T38JX0YWD0S
---
# Feature files own the lease fence

## Review panel

📍 relais · 1 phase · 936 words · next: done. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
👉 **Decide:** none — approve if one test naming five paths is enough to keep the fence in the map.
**Changed by review:** the exact entry is required; one failure lists every path; one phase.
**Verdicts:** 3 approve, 1 approve-with-changes; 2 carried (codex 1); words 809 → 936 (×1.16).
📄 Full reviews: [reviews](2026-12-30-feature-files-own-lease-fence.reviews.md)

## Picture

```
 path                              owner before   owner after
 --------------------------------  -------------  ------------------------
 cli/native/lease_fence.rs         none       ->  share-state-between-nodes
 cli/native.rs:LeaseFence          none       ->  share-state-between-nodes
 hooks/lease-fence.ts              none       ->  share-state-between-nodes
 hooks/fx.ts:launchedSession       none       ->  share-state-between-nodes
 README.md:lease-fence             none       ->  share-state-between-nodes

 tests/it/feature_map.rs fails while any row above has no owner
```

The picture shows five paths of the lease fence that no feature file owns today, and the one that owns them after.

## Goal

The feature map says what a lapsed-lease takeover does since PR #1634, so a
reviewer of a later change is not told the opposite, and a change to the lease
fence brings its feature file into the review brief.

## Non-goals

- Any change to product code, `docs/shared-state.md`, `docs/cli.md` or the exit table.
- Owners for other unowned paths, or the two `code-overlap` errors and five
  `after-malformed` warnings `greencrag check` prints on main.
- Running greencrag in CI: it is not installed there.

## Code review

- relais: backend, lang:rust (unix, tui left out: no command, flag, exit code or printed line changes)

## Behaviour

No caller-visible behaviour changes: the code of PR #1634 is the authority, and
the Rules follow it (`docs/shared-state.md`, Takeover and Fence).

`crates/greenlift/tests/it/feature_map.rs` holds the five rows of the Picture and
fails when `share-state-between-nodes` lacks the exact `code:` entry of one, when its
file does not exist, or when the file does not hold the symbol the entry names. An
entry of another feature, or for another symbol of the same file, does not count. It
checks all five, then fails once with one line per problem, which names the entry, the
cause and the feature file to edit. The check is a function over the feature text and a
file reader, so a second test proves the missing-entry, missing-file and missing-symbol
failures on made-up input.

A pull request runs no `cargo test` in this repository (`rnd` mode); main's
`greensummit/main-tests` does. A later change that drops an entry is caught there.

## Features

`share-state-between-nodes`:

- `code:` gains `crates/greenlift/src/cli/native/lease_fence.rs`,
  `crates/greenlift/src/cli/native.rs:LeaseFence`,
  `claude-plugin/hooks/lease-fence.ts`, `claude-plugin/hooks/fx.ts:launchedSession`,
  `README.md:lease-fence`, `claude-plugin/tests/lease-fence.test.ts` and
  `crates/greenlift/tests/fleet_takeover.rs`.
- New Scenarios: `lapsed-ticket-takeover` (a tick finds a ticket whose session on
  another node stopped renewing) and `cli:greenlift native lease-fence` (the plugin
  asks, before a tool call, whether the session still holds its ticket). The
  Outcome of `shared-ticket-renewal` adds that a session that lost its ticket is
  stopped or warned.
- Changed Rule 5: a ticket whose row names a session another node launched does not
  start here unless that session's hold is open to takeover; a released hold never is.
- Changed Rule on a lost ticket's next step: a session that may have a terminal is to
  be ended there; else the map's drive is run on the node named.
- New Rules, takeover: when a hold opens (a tick launch at its expiry, 30 minutes after
  the last renewal; a hand launch 8 hours after it; by the primary's clock); a takeover
  is granted to one peer, and the row stops naming the old session; a refused peer
  leaves the hold as it was; an ended session's lapsed hold that nobody took is given
  back, not left open.
- New Rules, fence: a pass renews its running sessions before anything else; a session
  that lost its ticket is stopped once with SIGTERM, or only warned when it has or may
  have a terminal; a pass that cannot identify its process signals nothing and says two
  sessions may be on it; its report makes no event and its branch is not pushed; when the
  plugin asks, and what exits 0, 26, 27 and 28 do to the tool call; a hand launch is not denied for an unread primary, and one whose process is
  gone is only warned; any other answer lets the call run; a dry run names a takeover and a refused report and does neither.

`work-programme-tickets`:

- The Rule on `programme stranded` limits its rebase of a `prog/` branch to nodes
  that share no primary.
- New Rule: under a shared primary a `prog/` branch behind its base is never
  rebased or force-pushed; it needs a session, which merges the base into it.
- New Rule: a `prog/` branch whose latest session here was fenced, or whose row names
  another node's session, is left alone by the stranded pass; when that cannot be read
  it waits for a later pass.
- The Rule on one model run per session report excepts a report refused after a takeover.

## Phases

- [x] Phase 1 — the test and, in the same commit, the map it checks:
  `crates/greenlift/tests/it/feature_map.rs`, `crates/greenlift/tests/it/main.rs`,
  `features/share-state-between-nodes.md`, `features/work-programme-tickets.md`

## Verification

- `cargo test -p greenlift --test it feature_map` with the feature files as on main →
  fails once and names the five paths → exit 101, one panic with five lines, one per path.
- The same with the feature edits → passes; and with one entry's symbol misspelled →
  fails and names that entry → passed; with `fx.ts:launchedSesion`, exit 101, naming
  `claude-plugin/hooks/fx.ts:launchedSession`.
- `cargo test -p greenlift --test it` on the final head, before the merge → passes →
  exit 0 (291 s), and clippy on that target exit 0.
- `greencrag for` on the five paths → each prints `share-state-between-nodes` → all five do.
- `greencrag check` → the same two errors and five warnings as main, none new → the same.
- Each new Rule read against its code: `shared_state/tick.rs`, `shared_state/node.rs`,
  `drive/fleet.rs`, `lease_fence.rs`, `lease-fence.ts`, `stranded/pass.rs`,
  `stranded/repository.rs` → no Rule the code does not hold → five corrected after the
  implementation review (exit 26, when the plugin asks, a failed give-back, the next step
  said, an unrecorded fence).

## Rollback

Revert the pull request: it holds documentation and one test.

## Decision log

- 2026-12-30 — the fence joins `share-state-between-nodes`, not a feature of its own:
  its actor and moment are that feature's renewal. decided-by: agent (ADR-0080)
- 2026-12-30 — `fx.ts`, `native.rs` and the README are owned by symbol: many features
  use each file. decided-by: agent (ADR-0080)

## Implementation review

- implementation-review: round 1 approve-with-changes, 4 findings fixed (104k, 84 s); delta approve (48k, 32 s), its low plan wording is in Outcome.
- backend: round 1 approve-with-changes, 2 findings fixed (61k, 80 s); delta approve (40k, 34 s).
- lang:rust: round 1 approve-with-changes, 1 finding fixed (23k, 20 s); delta approve (14k, 8 s).

## Outcome

Implemented as planned, with the two carried findings: the test reads CRLF text, and both
new Scenarios have their `After` entries. The next step "end that session" is said of any
session that is only warned, one whose fence could not be recorded included, not only of
one that may have a terminal.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=944095874c1a -->
