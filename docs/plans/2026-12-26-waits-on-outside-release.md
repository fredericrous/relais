---
status: done
branch: prog/follow-ups/docile-stork-blocked-by-waits-on-an-outside-release
repos: [relais]
adrs: []
ticket: relais:follow-ups/docile-stork-blocked-by-waits-on-an-outside-release
plan-id: p-01MAR79N9TC6Y2S8HM7GWNW5Y5
---
# A ticket can wait on an outside release

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 PR · next: plan commit, then implementation. Panel: architect, backend, lang:rust, po, tui, unix (sonnet), codex.
**Changed by review:** a malformed wait never reads ready; the pane learns `waiting`; per-condition cache files under a lock, paginated reads, retries filtered too.
**Verdicts:** 6 approve-with-changes after round 2, codex approve-with-changes (3 high applied); 12 carried; words 998 → 1790 (×1.79, kept by agent decision in a drive).

## Picture

```
ticket                     state dir                 readers, no network
waits_on = ["github-  -->  programme/waits/   <--  standings():
 release:o/r>=v1.2.3"]     one file per cond:         Blocked > Review
                           state, latest, reason,     > Waiting > Held
                                                      > Frontier
                           checked_unix
                               ^                     frontier, show,
                               |                     pane, drive
   gh api .../releases --------+-- drive pass (stale entries only)
                               +-- relais programme waits refresh
```

The ticket names the condition, a refresh writes the forge's answer to
the cache, and every standing reads only the cache.

## Decisions (decided-by: agent, ADR-0080)

1. **Shape: a new `waits_on` list beside `blocked_by`.** `blocked_by` keeps
   meaning "a ticket of this map", which `check`, `relations`, the graph and
   the dependents list read as ids. A prefixed entry in `blocked_by` would
   make every one of those readers tell ids and conditions apart.
   Example: `waits_on = ["github-release:authelia/authelia>=v4.39.29"]`.
   It is allowed on every ticket type.
2. **Kinds, first cut: `github-release:<owner>/<repo>>=<version>` only.**
   A merged PR and a closed issue wait until a ticket needs them. The
   parser names the one known kind in its refusal, so adding one is a new
   match arm.
3. **Where the network read lives: a cache file, refreshed outside the
   standings.** One file per condition under `<state>/programme/waits/`,
   named by a hash of the condition, holds
   `{condition, state, latest, reason, checked_unix}`. Two writers (a drive
   pass, `waits refresh`) then never drop each other's entries.
   - `standings` reads it only.
   - `relais programme waits refresh [<dir> | --all]` refreshes it, ignoring
     the TTL except for `met`. stdout has one `<condition>\t<state>\t<latest>`
     row per condition. Reasons and, on a terminal, the condition being read
     go to stderr, then `N met, N unmet, N unknown`. Exit 0 when every
     condition got an answer (or there are none, which it says), 1 when any is
     unknown or the cache cannot be written, 2 on usage.
   - The drive pass refreshes it too, before it reads the frontier, but
     only for the conditions of open tickets on the maps it drives whose
     entry is older than the TTL. Under `--dry-run` (drive and tick) it neither calls `gh` nor
     writes the cache.
   - TTL: 1 hour for a met or unmet answer, 10 minutes for an unknown one.
   - A met answer is never refetched: satisfaction is latched. Fetch outside
     the lock, then acquire a per-condition sibling lock and hold it across
     re-reading the cache and `write_atomic`; never replace a `met` answer.
     Lock acquisition is bounded and interruptible; failure leaves the cache
     untouched and is reported as a cache-write failure. Add a deterministic
     two-writer test where a delayed negative result arrives after a positive
     result and assert that the persisted answer remains `met`.
4. **An unreachable forge, or no answer yet, keeps the ticket waiting.**
   It is never ready on a failed read. The cache records the reason (`gh`
   exit, timeout, unparsable JSON). `frontier` and `drive` print it. A
   condition with no cache entry reads `not checked yet`. The reason is
   flattened to one short line (step 3's formatter).
5. **Version comparison.** Strip a leading `v`. The rest must be 1 to 3
   dot-separated numeric parts, compared as a tuple padded with zeros, so
   `4.39` equals `4.39.0`. A condition whose version does not parse is a
   `check` problem.
   - A release tag that does not parse (a `-rc1` suffix, a name) is ignored.
   - Draft and prerelease releases are ignored.
   - The condition is met when any remaining release is `>=` the version.
6. **Read through `gh`.** Request `gh api
   repos/<owner>/<repo>/releases?per_page=100&page=<n>`, starting at page 1.
   Follow pages until a qualifying release proves `Met` or exhaustion proves
   `Unmet`; publication order does not imply numeric version order. Use the
   kill pattern from `ci_gh.rs` with a 10 s total deadline per condition,
   passing the remaining budget to each request. Failed or incomplete reads
   without a qualifying release yield `Unknown`, never `Unmet`. Test a
   qualifying stable release only on page two, exhaustion without a match,
   and failure or timeout after a nonmatching first page.

## Steps

1. **Model and parse** (`model.rs`, `parse.rs`, new `programme/waits.rs`):
   - `Ticket` gets `waits_on: Vec<Wait>` and `waits_on_line`.
   - `waits.rs` holds the pure parts: the `Wait` type and its parser,
     version parse and compare, the release-list judgement, and the
     `Answer` and cache types with their JSON read and write (written with
     `greenlift_core::fsutil::write_atomic`).
   - A malformed entry is a parse problem on the `waits_on` line, so `check`
     refuses it. The ticket is still built (only `type`, `mode` and `status` drop one), so a bad entry is kept as `Wait::Invalid { raw }`, never met: it must not fall to `unwrap_or_default()` and read ready. A `parse.rs` plus `standings` test asserts `Waiting`. Malformed means an unknown kind, a bad `owner/repo`, an
     operator other than `>=`, a version that does not parse, or a value
     that is not a string list.
2. **Standing** (`analysis.rs`):
   - A new `Standing::Waiting(Vec<WaitView>)`. `WaitView` is the condition
     text, its state (`Unmet { latest }`, `Unknown { reason }` or
     `NotChecked`) and `checked_unix`.
   - `standings()` takes the cached answers as a value. An open ticket with
     no branch, no claim and no open blocker is `Waiting` while any
     condition is not met.
   - `Counts` gets `waiting`, which counts toward `open`.
   - `frontier.rs` lists a claim-held ticket only if it also has no unmet wait
     (`is_unblocked` reads `blocked_by` alone today), with a test.
   - `Programme::standings` in `load.rs` takes the loaded waits cache as an
     explicit parameter. Each caller loads it from its state dir; the library
     does not look the dir up, and it does not derive it from the claim store.
     A missing or unreadable file counts as `NotChecked` for every condition.
   - Every exhaustive match on `Standing` is updated: the graph maps
     `Waiting` to blocked, the pane's `StatusView` gets `waiting`, and bump
     says why the ticket waits.
   - The plugin learns it too: `waiting` in `TicketStatus` (`hooks/map.ts`),
     in `TICKET_STATUSES` and the counts (`hooks/programme.ts`), and in the
     pane rows and count line, which show the condition and when it was last
     checked (carried per ticket in the session view). A plugin test decodes
     and renders a view with a waiting ticket.
3. **Refresh** (`crates/relais/src/cli/programme/waits.rs`, new, plus the
   drive pass):
   - `greenlift-programme`'s `programme/waits.rs` holds the `ReleaseSource`
     trait, the stale-entry selection and the refresh loop, tested with a fake.
     The CLI file holds only the `gh` implementation and the subcommand.
   - The `waits refresh` subcommand (output and exit codes in decision 3). It calls `interrupt::defer()` and polls it while `gh`
     runs. On SIGINT, SIGTERM or SIGHUP the child is killed, the interrupted read is not cached,
     no further condition is fetched, answers already received are saved, and the exit is
     `signal_outcome`.
   - The drive pass reads the conditions from the same source `frontier`
     resolves (ref or checkout), so the two see the same waits.
   - Before ranking, capacity allocation or claims, filter the assembled
     automatic start queue through the same all-waits-met predicate,
     independently of `Standing`. This includes budget retries, cluster
     fallback retries and released branch resumptions inserted directly into
     `self.ready`. Preserve retry/release state while waiting and leave
     already-running sessions alone. Test each bypass with an unresolved
     wait and then a met answer: no claim or launch before satisfaction,
     followed by the expected retry afterward.
   - The drive pass refreshes stale entries before `eligible()`, which already
     reads standings to order the maps. A failed refresh does not fail the
     pass.
   - One formatter, shared by `frontier`, `show` and `drive`, writes a
     waiting ticket's line: `<id> waits on <condition>: latest <v>, checked
     <age> ago`, `...: unknown (<reason>), checked <age> ago` or `...: not
     checked yet`. `<reason>` is the first line of the error, without control
     characters, cut as `handoff_held_line` cuts a held reason; `<age>` is
     `frontier::format_age`.
   - The drive pass adds those lines to its report's `lines`, so text mode
     prints them on stdout and `--format json` stays valid JSON.
   - `waits refresh --json` prints one array of `{condition, state, latest,
     reason, checked_unix}`, `[]` when no open ticket waits.
   - `launch`, and so `relaunch`, read the same cache before the claim
     moves: an unmet wait starts nothing, says each condition, gives the
     claim back, exits 8 and names `waits refresh <dir>` (or `check <dir>`
     for an invalid entry). A ticket only waiting tickets block is said as
     `<id> is blocked behind <blocker>, which waits on an outside release`.
   - The pass summary, idle or not, ends with `; N waiting on an outside
     release` when N > 0, from a field distinct from `Report.waiting` (ready
     tickets not started), which is not reused.
4. **Render** (`crates/relais/src/cli/programme/render.rs`):
   - `frontier` prints each waiting ticket's line on stderr, as it does a
     held one. The empty-frontier summary counts the waiting tickets. When any
     is `NotChecked` or `Unknown`, `frontier` and `show` print
     `next: relais programme waits refresh <dir>` on stderr.
   - `show` adds `waiting N` to its counts line and `waiting` to `counts_json`,
     and lists them in text and in JSON (`"waiting": [{id, name,
     waits_on: [{condition, state, latest, reason, checked_unix}]}]`).
5. **Docs** (`claude-plugin/skills/programme/SKILL.md`): the programme skill's ticket format gains `waits_on`, with one
   paragraph on the cache and `waits refresh`.

## Verification

Observed on 2026-12-26 (input → expected → actual):

- `cargo test -p greenlift-programme` (waits parsing, version order, drafts
  and prereleases ignored, TTLs, met never replaced, unreachable forge cached
  unknown, interrupted refresh caches nothing, a non-UTF-8 cache file written
  over; analysis released / unreleased / unreachable / not checked / blocked
  wins, `blocked_behind`) → pass → pass.
- `cargo test -p greenlift --test programme_waits` (9 tests: refresh exit 0
  on answers and 1 on an unknown, `--json`, `frontier` lines, the `check`
  hint for an invalid entry, a drive pass refreshing before the frontier and
  saying `<id> waits on <condition>: latest v1.0, checked 0m ago`, a ticket
  blocked behind a wait starting no drained run, relaunch refused with exit
  8 then started once the release is out, SIGTERM during a refresh exits
  143 within 5 s caching nothing) → pass → pass.
- `cargo test -p greenlift --bin greenlift programme`, `--lib hook::`,
  `--test programme_drive`, `programme_relaunch`, `programme_launch`,
  `programme_session`, and `make plugin` → pass → pass.
- `cargo clippy -p greenlift-programme -p greenlift --all-targets -- -D
  warnings` and `cargo fmt --check` → clean → clean.
- Live, scratch map, built binary, real GitHub: tickets on
  `authelia/authelia>=v4.39.28` and `>=v999.0.0`. Before refresh, both
  `not checked yet`; `waits refresh` (4.7 s) → `met v4.39.28`, `unmet
  v4.39.28`, exit 0; then `frontier` lists the first and says the second
  `latest v4.39.28, checked 0m ago`. With a failing `gh` shim → both
  `unknown (error connecting to api.github.com)`, exit 1, both stay waiting.
  A malformed entry → `check` exits 2 naming its line; its ticket stays
  waiting.
- The full workspace `cargo test` was not run locally; CI runs it.

## Non-goals

- Adding `waits_on` to homelab fair-donkey happens in the homelab repo,
  once a relais release carries the field. An older relais reports the
  unknown key but still treats the ticket as ready, so it comes after every
  machine that drives that map runs the release. It is listed as a leftover
  for the fold to file, done when `relais programme frontier` in homelab
  shows fair-donkey waiting on `github-release:authelia/authelia>=v4.39.29`
  (or ready, once that release has shipped).
- PR and issue condition kinds (decision 2).

## Code review

- relais: backend, lang:rust, unix, tui, architect

## Full reviews (reference)

Round 1 (sonnet, all approve-with-changes): architect 5 findings (55k,
57 s), backend 6 (53k, 74 s), lang:rust 5 (58k, 70 s), po 3 (35k, 38 s),
tui 5 (43k, 32 s), unix 6 (43k, 48 s). 25 accepted, 5 rejected as
duplicates (po#2, backend#1, backend#3, lang:rust#2, lang:rust#4).

Round 2 (sonnet): every round-1 finding resolved; all approve-with-changes.
Carried into implementation:
- Verification expects the `<id> waits on <condition>` line, not `waiting:`
  (backend, po, architect, lang:rust, tui).
- The Picture names the `waits/` directory (backend, lang:rust, unix).
- `Wait::Invalid` has its own `Invalid` state, says to fix the entry, and
  gives no refresh hint (backend, lang:rust).
- File names are a SHA-256 of the condition, not `DefaultHasher`
  (lang:rust).
- The `(run gh auth login)` hint is appended after the reason's cut (tui).
- `next: relais programme waits refresh <dir>` prints whenever any ticket
  waits, since an `Unmet` answer may be stale (po).
- The no-waits message of `waits refresh` goes to stderr (unix).
- An older plugin rejects `waiting`: the homelab rollout waits for the
  plugin too (architect).
- `held` is missing from the plugin's `TICKET_STATUSES` (lang:rust note).

Codex (high effort): approve-with-changes. Applied: #1 per-condition lock,
#2 pagination, #4 retry and resume paths filtered. Carried: #3 a map whose
open tickets all wait must not start a drained event run. Backend re-ran on
the final body: approve-with-changes, nothing new.

## Implementation review

- Round 1 (tree 70f4…): implementation-review, backend, lang:rust, unix, tui, architect all approve-with-changes; every finding fixed but the text prefix (kept, decided-by: agent).
- Delta (tree 9deb…): architect approve, the others approve-with-changes; relaunch hint, help exit 8, auth hint, `Option` latest, stderr for cache failures fixed.
- Rebase onto main's hold review (tree b164…): architect, unix, lang:rust approve; a due review now outranks a wait (decided-by: agent), tested; quoted `next:` dirs; invalid-entry relaunch test.
- Carried: no drive test with an unwritable cache dir; on a full host a waiting ticket's relaunch says no place first.

<!-- panel: repos=relais adds=cli reviewers=architect,backend,lang:rust,po,tui,unix,codex body-sha=f62c9e71c82c -->
