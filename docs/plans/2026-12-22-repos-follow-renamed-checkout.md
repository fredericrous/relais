---
status: done
branch: prog/follow-ups/f358-relais-pause-launch-resolve-repos-by-directory
repos: [relais]
adrs: []
ticket: decisions:follow-ups/f358-relais-pause-launch-resolve-repos-by-directory
plan-id: p-01MAF3C3J9ZDPYRV5HE2ZG3PPK
---
# Every reader of a ticket's repos follows a renamed checkout

## Review panel

👉 **Decide:** none — approve if one shared matcher per loaded programme is enough.
📍 relais · 5 phases · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Changed by review:** resolve each name once; drop duplicates; an unresolved pause holds without reading git.
**Verdicts:** 6 approve-with-changes; 3 carried; words 476 → 700; remove 0, merge 0. decided-by: agent (ADR-0080) for the growth.
📄 Full reviews: [sidecar](2026-12-22-repos-follow-renamed-checkout.reviews.md)

## Picture

```
ticket repos = ["old-name"]     pause until = "old-name:slug/id"
          |                                |
          +---- checkout_named(root, name) +
                1. <root>/<name> is a checkout -> <name>
                2. one origin named it         -> that directory
                3. otherwise                   -> name kept
          |            |               |              |
     check   claim board   main-red guard   pause     frontier
             --repo <dir>  <root>/<dir>    <root>/<dir>  print <dir>
```

Every place that turns a written repository name into a checkout asks one rule.

## Goal

relais#881 lets `programme check` accept a `repos` name after a checkout
rename. The other readers still join the written name to the root, so `check`
stays green while they find no repository. They use the same rule.

## Readers

| reader | today | change |
|---|---|---|
| `check` (`Programme::problems`) | matcher | same rule, through `checkout_named` |
| `claim` / `launch` board ask (`greenbelay board --repo`) | written name | `repos_of` |
| main-red guard (`<root>/<name>`) | written name | `repos_of` |
| `frontier` output (text, `--json`) | written name | `repos_of`: prints the directory |
| map `pause` `until = "<repo>:…"` | `<root>/<name>` | `checkout_named` |

`launch` itself reads a ticket's `repos` only through the claim it makes, so
it has no lookup of its own.

## Phases

### Phase 1 (one PR, relais)

- `crates/greenlift-programme/src/programme/load.rs`: replace
  `checkout_with_origin_named(root, name) -> bool` with
  `checkout_named(root, name) -> Option<String>`, holding the whole rule
  (one normal path component; the exact directory wins; else the one checkout
  whose origin has that name). The `.git/config` reading stays as it is (f359
  owns it). Each distinct written name is resolved once per loaded
  `Programme`, not once per ticket; `problems` and `repos_of` read that
  result, so f359's `&Gate` and `Result` change only where it is built.
  `repos_of` keeps the written name when nothing resolves, so the existing
  errors still name it, and drops duplicates after resolving, in first-seen
  order (`["old-name", "new-name"]` gives `["new-name"]`).
- `crates/greenlift-programme/src/programme/pause.rs`: read the `until`
  ticket only at `<root>/<resolved directory>` when `checkout_named(repo)`
  resolves. When nothing resolves, return a held pause immediately without
  calling `read_at_origin`; its `unreadable` text says that the name is
  neither a checkout nor the origin of exactly one. The printed `until`
  stays as written; when a resolved read fails, the `unreadable` text also
  names the directory read when it differs. Add a regression where the
  unresolved name is an ordinary directory beneath a repository whose
  origin contains a closed target ticket: the pause must remain held,
  without allowing Git's ancestor discovery to read that ticket.
- `crates/relais/src/cli/programme/drive/pass.rs`: move the `GuardTicket` map
  into a small function so a test can read it.
- Tests in those files, `crates/relais/tests/programme_claims.rs` and
  `crates/relais/tests/it/programme_cli.rs`; a fragment under `changes/` that
  says `frontier` now prints the checkout's directory name while the
  ticket files keep the written one.
- `docs/SPEC.md`: the same about printed `repos`, and the `check` sentence on
  `repos` entries gains the renamed-checkout rule.

## Verification

Each reader gets a test on a renamed checkout `new-name` (origin
`.../old-name.git`) and a twin that makes it fail:

| reader | renamed | twin added |
|---|---|---|
| matcher | `Some("new-name")`; an exact directory wins | `None` |
| `pause` | a closed `until` ticket lifts the pause | held, `unreadable` set |
| board ask | `--repo new-name` | `--repo old-name` |
| guard tickets | `repos == ["new-name"]` | `["old-name"]` |
| `frontier --json` | `new-name` | `old-name` |
| `frontier` text, third tab field | `new-name` | `old-name` |
| `check` | existing CLI test, unchanged | existing |

`cargo test -p greenlift-programme -p relais programme`, `cargo test -p relais
--test programme_claims` (unfiltered: its test names lack `programme`),
`cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

Observed on tree `0328d7806694` (the tests drive `new-name` with origin
`old-name.git`, then add a second claimant):

| reader | actual, renamed | actual, twin |
|---|---|---|
| matcher | `Some("new-name")`; an `old-name` directory then gives `Some("old-name")` | `None` |
| `pause` | closed `old-name:prog/t1` lifts; missing `t9` says `in `new-name`, ...` | held, "nor the origin of exactly one"; same for a plain directory inside a repository |
| board ask | `board --repo alpha --repo new-name --ticket alpha:p/t1 --json` | `--repo old-name` |
| guard tickets | `["new-name"]` | `["old-name"]` |
| `frontier` text and `--json` | `new-name` | `old-name` |
| `repos_of` dedup | `["new-name"]` | `["old-name", "new-name"]` |

`cargo test -p greenlift-programme -p relais programme`, `programme_claims`
(46 tests), clippy `--all-targets -D warnings` and `cargo fmt --check` passed.
`check` keeps its existing CLI test, which passed.

## Implementation review

- implementation-review (opus): approve-with-changes, then Delta approve-with-changes; fragment and results fixed; 113k+74k, 96 s.
- deliberate: wording, after the Delta: the f359 comment has no `holds-until:` marker; it names the ticket.
- backend (sonnet): approve-with-changes, then approve; `show --json` wording fixed; 100k, 317 s.
- lang:rust (sonnet): approve-with-changes, then approve; doc comment and `to_str` fixed; 82k, 117 s.

## Non-goals

- How an origin URL is read (f359).
- Repository names that are not a ticket's `repos` or a `pause` key: bump
  queue keys and `next --from <repo>:<slug>` still match the directory name.
- Rewriting ticket files after a rename.

## Code review

- relais: backend, lang:rust (unix left out: no new process or signal handling; tui left out: only a printed name changes)

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=733c0bbabdb2 -->
