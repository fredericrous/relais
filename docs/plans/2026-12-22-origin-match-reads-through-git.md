---
status: active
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
   exit 0: URL      exit 2: no origin     anything else
   last segment     not a claimant        read error, kept
        |                                        |
        v                                        v
 exactly one claimant -> accepted      name unresolved -> map.md problem
 none or two -> ticket problem         naming the checkout and git's line
```

The picture shows that only git's answer decides a claim, and a failed read is
reported instead of being counted as no claim.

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

## Phases

### Phase 1

- `crates/greenlift-programme/src/programme/load.rs`: a single-component name
  (today's guard) with no directory makes `problems(&Gate)` read every origin
  once, serially, with `run_git_ended`, `git_command` and `GIT_TIMEOUT`
  (`git_stdout` would lose exit 2). `problems` returns a `Result`: a spawn
  failure, `OutOfFiles`, a timeout, a signal or an unlistable root is the error,
  as for other git reads. A git that exits other than 0 or 2 is kept, and only
  when a name stays unresolved becomes one `map.md:1` problem per checkout:
  `could not read the origin of <path>: <git's first fatal:/error: line, else its first>; a renamed checkout there is not matched; to see why, run: git --git-dir='<path>/.git' remote get-url origin`.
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

- `cargo test -p greenlift-programme` and `cargo test -p relais --test it programme_cli`: pass.
- The built `relais programme check` on a scratch root: a renamed checkout with
  an `insteadOf` origin exits 0; a broken config beside an unresolved name exits
  2 and names it. On the real root, one renamed name is timed.

## Non-goals

- Other readers of `repos` (pause, launch): ticket f358. It edits the same
  matcher; the second to merge rebases, leaving no `.git/config` text parser.
- An alias list.

## Code review

- relais: backend, lang:rust, unix (tui left out: the existing problem format, no new layout)

## Full reviews (reference)

- backend round 1: approve-with-changes, 6 findings applied (52k, 80 s). Round 2: approve-with-changes (37k, 443 s), carried: state the abort cases in Decisions and Picture; bound the timing at 2 s; test `OUT_OF_FILES` and `GIT_COMMON_DIR`.
- lang:rust round 1: approve-with-changes, 5 applied (39k, 83 s). Round 2: approve-with-changes (39k, 83 s), carried: `GIT_COMMON_DIR` in `an_ambient_git_environment_cannot_redirect_a_git_call`; an `OutOfFiles` test; narrow the Picture and Decisions to git's own exits.
- unix round 1: approve-with-changes, 5 applied (46k, 86 s).
- tui round 1: approve-with-changes, 2 applied, 1 rejected (name the two claimants: beyond the ticket) (29k, 26 s).
- codex: approve-with-changes, carried: keep the existing direct-checkout predicate and test an ordinary directory at the old name; an unstattable `.git` must not drop a candidate silently.

<!-- panel: repos=relais reviewers=backend,lang:rust,unix,tui body-sha=bbc54157fdfd -->
