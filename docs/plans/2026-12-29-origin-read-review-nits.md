---
status: done
branch: prog/fleet-orchestrator/sacred-wigwam-origin-read-review-nits-refused-read-wording-pla
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/sacred-wigwam-origin-read-review-nits-refused-read-wording-pla
plan-id: p-01MB1X6GKW6BCP8GRF4SKE956D
---
# Origin-read review nits

## Review panel

📍 relais · 1 phase · 629 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
👉 **Decide:** none — approve if both messages offering one command is right (decided-by: agent (ADR-0080)).
**Changed by review:** no "run again"; escaped paths in the Git error too; no command for unquotable paths.
**Verdicts:** 4 approve-with-changes; Codex (1 carried); 7 carried from round 2; words 446 → 629 (×1.41).
📄 Full reviews: [reviews](2026-12-29-origin-read-review-nits.reviews.md)

## Picture

```
 origin reads share 30 s
          |
    did a read time out?
      |               |
     yes              no
      |               |
  "run: <cmd of    "run: <cmd of first
   timed out>"       not read>"
```
One rule for the next step in both messages. They follow it on the lists each
sees: a read refused before a later timeout is recorded can still name another
checkout than the drive line.

## Goal

Close the eight low findings left by the review of the shared origin reads
(greenlift PR #1614, plan `2026-12-29-origin-reads-share-one-wall.md`).

## Non-goals

- The 30 s wall, how reads are counted or remembered, and the per-checkout
  `could not read the origin of` messages are unchanged.
- No escaping of paths outside the origin line and the refused-read message.
- Output of healthy paths is unchanged, byte for byte.

## Behaviour

- Both messages pick one checkout the same way: the first timed-out path in path
  order, else the first not-read one (what the drive line does today), skipping
  a path whose command cannot be copied (a control character, or not UTF-8).
- The refused read, when a checkout timed out: `not read: the 30 s the origin
  reads of one command share were used up; <path> timed out; to see why
  (Ctrl-C if it hangs), run: git --git-dir=<quoted> remote get-url origin`
  ("first by" is dropped: path order is not time order).
- When nothing timed out it reads `not read: slow origin reads used up the 30 s
  they share in one command; to see why (Ctrl-C if it hangs), run: <same
  command as the drive line>`, not `run again` (decided-by: agent (ADR-0080):
  nothing is kept between runs and reads go in the same order, so running again
  may only repeat it).
- Only `char::is_control` characters are escaped, with `escape_default`; every
  other character is printed as before. This covers the drive line's lists, the
  refused read and the `git failed in <checkout>:` prefix of the `Git` error.
- When no path allows a command, the drive line ends after `not matched.` and
  the refused read after its first sentence, naming the first path escaped.
- `OriginsSaid::drop` writes with `writeln!` and ignores the error, so a closed
  stderr cannot panic in a `Drop`.

## Phases

- [x] Phase 1:
  - `crates/greenlift-programme/src/programme/gitgate.rs`: move the clock reads
    of `origin_read` and `OriginRead::drop` into `OriginReads::start(now)` /
    `OriginReads::end(now)`; unit tests of the busy time on chosen instants
    (overlapping reads count once, idle time not at all, `left` shrinks, a
    spent wall refuses).
  - `crates/greenlift-programme/src/programme/load/origins.rs`: `pub fn
    shown_path` and the command-target choice, with unit tests (`\n`, ESC, an
    unchanged `é '\` path); `spent_wall` built by a pure function of the wall
    and the two lists, tested with a timeout, none, and a control-character path.
  - `crates/greenlift-programme/src/programme/load.rs`: the `Git` error prefix;
    the two-spawns assert in the under-half-wall test; the new refused-read text.
  - `crates/greenlift/src/cli/programme/drive/reads.rs`: the line; a small trait
    over what `OriginsSaid` reads from the gate and a writer parameter, so a
    test drops it on an early `?` return and reads the line, and over a writer
    that returns `Err` without panicking.
  - `docs/plans/2026-12-29-origin-reads-share-one-wall.md`: the quoted
    refused-read and drive-line texts.
  - `changes/origin-read-nits.md`.

## Verification

- Nothing timed out: the refused read and the drive line end in the same command.
- A timed-out checkout: the refused read says `<path> timed out`, no `first by`.
- A timed-out path holding a newline and ESC: one output line showing `\n` and
  `\u{1b}`, and no command for that path.
- `OriginsSaid` dropped on an early `?` return writes exactly one line; over a
  failing writer it does not panic and the original error is returned.
- `cargo test -p greenlift-programme --lib`
- `cargo test -p greenlift --bin greenlift`
- `cargo test -p greenlift --test programme_drive`
- `cargo clippy --workspace --all-targets -- -D warnings`
- The push gates.

## Verification results

On the final code, rebased on main (urban-hound, PR #1662), 2026-12-30:

- Nothing timed out, one not read: unit tests pin the same command in the
  refused read and the drive line. Passed.
- Timed out: the refused read says `<path> timed out`, no `first by`. Passed.
- Control-character path: escaped, one line, no command (unit tests). Passed.
- Pass children (`inherited_detail`): same command rule, no "run again", an
  uncopyable path gives no command; past a spent wall the inherited text stays. Passed.
- `OriginsSaid` on an early `?` return writes one line; a failing writer does
  not panic and the error comes back. Passed.
- `cargo test -p greenlift-programme --lib`: 935 passed, 1 ignored (an earlier run lost the `outage` closed-port probe to load; it passed alone and on this run).
- `cargo test -p greenlift --bin greenlift`: 735 passed.
- `cargo test -p greenlift --test programme_drive`: 101 passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.

## Implementation notes

- relais run `run-663cd025f33dc-5ab1` ended `budget_exhausted` (wall clock,
  in the cargo test gate); its candidate was applied and checked by hand.
- The branch also refreshes the fleet decisions pack (worktree-task start).
- deliberate: an uncopyable timed-out path beside a copyable not-read one gives
  no command (commands come from one group only, per round 2); with nothing
  timed out and no copyable path the refused read ends `in one command`.

## Implementation review

- Rebased tree: all five approve-with-changes (inherited text outside the rules), fixed; delta: unix approve, the rest one low each (uncopyable timed-out path unnamed; another checkout's command unexplained), fixed. deliberate: left, `is_inherited_unread` membership helper (lang:rust, main's code); exit-failure command at `origins.rs` `display()` unescaped (unix, main's code, leftover).
- Brief round on the final tree: unix and tui approve; lang:rust blocking, the new spent-wall test used unix-only setters (Windows lint): setters widened to `#[cfg(test)]`, `make lint-windows`'s clippy clean on the crate; backend low, a test of the escaped `git failed in` prefix: added. deliberate: left, no test of an inherited not-read path that cannot be copied (the key is a real checkout; right by reading).
- implementation-review: approve-with-changes, then delta approve; write-error reason and plan results fixed (123k, 75 s).
- backend: approve-with-changes; no test of the escaped `Git` prefix: resolved, PR #1668 added it (`the_git_error_prefix_escapes_control_characters`); unix: approve.
- lang:rust: approve-with-changes; deliberate: no `CommandTarget` newtype, two command formatters (98k/57k).
- tui: approve-with-changes; deliberate: left, pause and frontier wrap the command in `)` (leftover); `git failed in` prefix: resolved, escaped and tested in PR #1668.
- First session held on relais run `run-663cd025f33dc-5ab1` (`budget_exhausted`); the relaunch rebased on main, resolved two conflicts with urban-hound (the inherited-unread check kept before `OriginReads::start`; `inherited_detail` first, else `spent_wall`), and its command now comes from `origin_command`.
- The re-review on the rebased tree found main's `inherited_detail` (the pass
  children's message) outside these rules: it now picks through
  `command_target` (no command for an uncopyable path, no "run again"), and a
  checkout left unread says why: `<path> timed out` (escaped, even with no
  command), else `slow origin reads used up the time they share`; the Ctrl-C hint as elsewhere; `origin_read` reads its clock under the lock. Tests: a
  control-character inherited path, and an inherited checkout past a spent wall.

## Code review

- relais: backend, lang:rust, unix, tui

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=c857ede49a74 -->
