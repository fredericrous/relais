---
status: done
branch: prog/follow-ups/f359-relais-repos-origin-read-is-literal
repos: [relais]
adrs: []
ticket: decisions:follow-ups/f359-relais-repos-origin-read-is-literal
plan-id: p-01MAF3AX5XH3VEZWWJW1YZSTZJ
---
# The origin match reads through git

## Review panel

👉 **Decide:** none; the programme's approval covers this ticket.
📍 relais · 1 release · next: implement. Panel: backend, lang:rust, unix, tui (sonnet-5-5), codex.
**Changed by review:** `problems` returns a `Result`; errors reported only for unresolved names; `GIT_COMMON_DIR` removed.
**Verdicts:** 7 approve-with-changes; 8 carried into implementation; words 461 → 594 (×1.29), fixes only.

## Picture

```
 repos = ["old-name"], no directory of that name
                  |
                  v
 each checkout directly under the root
   git --git-dir=<checkout>/.git remote get-url origin
        |                  |                     |
   exit 0: URL      exit 2: no origin     other exit
   last segment     not a claimant        read error, kept
        |                                        |
        v                                        v
 exactly one claimant -> accepted      name unresolved -> map.md problem
 none or two -> ticket problem         naming the checkout and git's line
```

The picture shows that only git's answer decides a claim, and a failed read is
reported instead of being counted as no claim. A git that does not exit (spawn
failure, timeout, signal) ends the check with an error.

## Goal

`relais programme check` follows a renamed checkout whenever git itself would
report that origin, and says so when it could not read one.

## Context

The matcher (`checkout_with_origin_named`, relais#881) parses `.git/config` as
text. It misses a URL from an `include`, one rewritten by `insteadOf`, and an
uppercase `URL` key, and it counts a read error as no match.

## Decisions

decided-by: agent (ADR-0080)

- `include`, `insteadOf`, uppercase key: read through git, not accepted as
  limits. `git remote get-url origin` covers all three; `git config --get`
  would not apply `insteadOf`. The git dir is pinned to the checkout's `.git`,
  so a damaged one never answers with an enclosing repository's origin.
- Read error: reported, only when some `repos` name stays unresolved. A broken
  unrelated checkout never fails a programme that resolves.
- A match found beside an unreadable checkout stands: one broken clone must not
  break every rename.
- Ambiguous test: assert the whole stderr, remedy included.
- After relais#1273 (ticket f358) merged first: the reader sits inside its
  shape (`resolve_names`, `checkout_named`). `check`, `repos_of` and the guard
  keep a unique match beside an unread checkout; a `pause` refuses it and stays
  held, since lifting on the wrong checkout is not undone (decided-by: agent
  (ADR-0080), raised by the f358 session).

## Phases

### Phase 1

- `crates/greenlift-programme/src/programme/load.rs`: a single-component name
  (today's guard) with no directory makes `problems(&Gate)` read every origin
  once, serially, with `run_git_ended`, `git_command` and `GIT_TIMEOUT`
  (`git_stdout` would lose exit 2). `problems` returns a `Result`: a spawn
  failure, `OutOfFiles`, a timeout, a signal or an unlistable root is the error,
  as for other git reads. A git that exits other than 0 or 2 is kept, and only
  when a name stays unresolved becomes one `map.md:1` problem per checkout:
  `could not read the origin of <path>: <git's first fatal:/error: line, else its first>; a renamed checkout there is not matched; to see why, run: git --git-dir=<path>/.git remote get-url origin`
  (the path shell-quoted when it needs it).
- After relais#1273: `repos_of` takes the gate and returns a `Result`, so
  `frontier`, the claim and the main-red guard fail rather than use an old name
  as a directory; `crates/greenlift-programme/src/programme/pause.rs` holds on an
  unsure match; `docs/SPEC.md` and `features/work-programme-tickets.md` say so.
- `crates/relais/src/cli/programme/check.rs`: pass the gate; map the error
  through `programme_error`.
- `crates/greenlift-core/src/git.rs`: `git_command` also removes
  `GIT_COMMON_DIR`, which would override whose config is read.
- Unit tests in `load.rs`: origin from an `include`, from `insteadOf`, from an
  uppercase `URL`; a match beside a broken checkout stands; a broken unrelated
  checkout adds nothing when every name resolves; an empty `.git` inside a
  repository with the wanted origin is reported and claims nothing; no origin
  adds no read-error line.
- `crates/relais/tests/it/programme_cli.rs`: the two-claimants case asserts the
  whole stderr; a broken config beside an unresolved name is named.
- `changes/f359-origin-match-reads-through-git.md`: the release note.

## Verification

Observed 2026-12-22 on macOS on the final tree (rebuilt on relais#1273), the
built `relais` debug binary and `cargo test`.

| Input | Expected | Actual |
|---|---|---|
| `cargo test -p greenlift-programme` | pass | pass |
| `cargo test -p relais --bin relais cli::programme` | pass | pass |
| `cargo test -p relais --test it programme_cli`, `--test programme_claims` | pass | pass, pass |
| clippy `-D warnings`: greenlift-programme, greenlift-core, relais | clean | clean |
| `an_ambient_git_environment` with `GIT_COMMON_DIR` listed | pass | pass (before the rebuild; that file is unchanged) |
| scratch root, `insteadOf` origin, renamed name, `check` | exit 0 | exit 0 |
| same, `frontier` repos column | `new-name` | `new-name` |
| same beside a broken config, `check` | exit 0 | exit 0 |
| `pause` until a ticket in `old-name`, broken config present | held, says why | `demo is paused: … matches `new-name` by origin, but could not read the origin of …/broken: fatal: bad config line 8 …` |
| unresolved name beside a broken config | exit 2, checkout named | `map.md:1: could not read the origin of …`, then the ticket line, `2 problems` |
| 78 real checkouts linked in a scratch root, unresolved name, 3 runs | under 2 s | **5.0 to 5.4 s**, 0.6 to 0.7 s with every name resolved; load average 44 to 103 |

The 2 s expectation is not met: reads stay serial (`holds-until` on the loop),
and a timing on an idle host is a leftover for the programme fold to file.

## Non-goals

- Which readers resolve a written name (frontier, claim, guard, pause): ticket
  f358's, merged first. This ticket only changes how the origin is read.
- An alias list.

## Code review

- relais: backend, lang:rust, unix (tui left out: the existing problem format, no new layout)

## Implementation review

Before #1273: implementation approve-with-changes, backend, lang:rust, unix approve.
Rebuilt, round 1: all approve-with-changes; `repos_of` swallowed errors and unmarked serial scan fixed. opus 148k/228 s; sonnet profiles 71-90k.
Deltas: backend, lang:rust, unix approve; implementation approve-with-changes, wording only. opus 81k/59 s, confirming 57k/49 s.
deliberate: SPEC exit-1 clause also reads as covering `pause` (wording, after the Delta; a leftover). `checkout_named` keeps `String` errors, only printed.

## Full reviews (reference)

- backend round 1: approve-with-changes, 6 findings applied (52k, 80 s). Round 2: approve-with-changes (37k, 443 s), carried: state the abort cases in Decisions and Picture; bound the timing at 2 s; test `OUT_OF_FILES` and `GIT_COMMON_DIR`.
- lang:rust round 1: approve-with-changes, 5 applied (39k, 83 s). Round 2: approve-with-changes (39k, 83 s), carried: `GIT_COMMON_DIR` in `an_ambient_git_environment_cannot_redirect_a_git_call`; an `OutOfFiles` test; narrow the Picture and Decisions to git's own exits.
- unix round 1: approve-with-changes, 5 applied (46k, 86 s).
- tui round 1: approve-with-changes, 2 applied, 1 rejected (name the two claimants: beyond the ticket) (29k, 26 s).
- codex: approve-with-changes, carried: keep the existing direct-checkout predicate and test an ordinary directory at the old name; an unstattable `.git` must not drop a candidate silently.

<!-- panel: repos=relais reviewers=backend,lang:rust,unix,tui body-sha=bbc54157fdfd -->
