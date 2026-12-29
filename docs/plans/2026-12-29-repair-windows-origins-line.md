---
status: done
ticket: relais:follow-ups/long-dome-repair-red-main-test-windows-latest-since-15ead8
branch: prog/follow-ups/long-dome-repair-red-main-test-windows-latest-since-15ead8
repos: [relais]
plan-id: p-01MB148ZDTMQ3PJMM00RX40SVC
---
# Repair the Windows origins-line test

## Review panel

none — approve if the unjoined-separator expectation is the whole Windows failure.

**Changed by review:** literal quote check on the printed line; `1 passed` required.

📍 relais · 1 phase · next: read the Windows job on main. Panel: backend, rust, tui, unix (sonnet).

**Verdicts:** round 2: 4 approve.

## Picture

```
origins_line: run: git --git-dir=<shell_quote(path.join(".git"))> ...
unix     join -> /r/h1/.git   plain, unquoted   test expects this
Windows  join -> /r/h1\.git   has `\`, quoted   test fails
fix: the test builds the path with join and asks shell_quote
```

The picture shows that only the test's expectation assumes the unix separator.

## Goal

`test (windows-latest)` passes on main.

## Cause

The ticket's own failure (`fleet_claim` at line 339, run 51998076691) is
already fixed by PR #1498. Main is red on Windows again since 512088582
(PR #1614), on one test:
`cli::programme::drive::reads::tests::the_origins_line_names_both_groups_capped_and_reads_a_timed_out_one`,
panic at `crates/greenlift/src/cli/programme/drive/reads.rs:274`. The line
ends `--git-dir='/r/h1\.git'` on Windows (`Path::join` adds `\`, so
`shell_quote` quotes); the test expects `--git-dir=/r/h1/.git`. The second
assertion (`'/r/a b/.git'`) has the same flaw and would fail next.
It was read from the failed-job logs of the runs on 512088582, 945ca5ab5,
12f40003a and a2bf0791b; each reports one failed target.

## Phases

- **Phase 1** (`crates/greenlift/src/cli/programme/drive/reads.rs`): share the path and quoting with the test

In the test module of `crates/greenlift/src/cli/programme/drive/reads.rs` only: a helper
`git_dir(checkout: &str) -> String` returns
`shell_quote(&Path::new(checkout).join(".git").display().to_string())`, and
both assertions build their `--git-dir=` text from it. The second assertion
also keeps a literal `line.contains("git --git-dir='")` check on the printed line, so a
quoting regression on a path with a space still fails the test.

## Verification

`cargo test -p greenlift --bin greenlift origins_line` (expected: `1 passed`) and
`cargo fmt --check`; `make lint` through the commit gate. A temporary mutation
that drops `shell_quote` from `origins_line` makes the test fail. The Windows
result is read from the `conclusion` of `test (windows-latest)` on the
push-to-main run after merge (a PR run skips the Windows job in `rnd` mode).

## Non-goals

No change to production code. The `next:` lines' POSIX quoting under
`cmd.exe` stays with the ticket
`spotty-buckle-quote-the-next-git-line-for-cmd-exe-on-windows`. The
`git --git-dir=` command `origins_line` prints has the same flaw and is
reported as a leftover.

## Outcome

- `cargo test -p greenlift --bin greenlift origins_line`: 1 passed.
- Same with `shell_quote` dropped from `origins_line`: exit 101, failed on the
  literal quote check; restored.
- After pinning the path per OS: the test passed and
  `pre-commit-clippy` passed.
- `cargo fmt` clean; the commit gate passed 31 checks and deferred clippy to CI.

## Implementation review

- approve-with-changes (opus, 89k, 41 s): test shared production's expression; pinned per-OS literals.
- Delta: approve-with-changes (29k, 15 s): resolved; plan status set done here.

## Code review
- relais: none — a test expectation in one file; implementation-review covers it

## Full reviews (reference)

Round 1: backend approve (2 low, applied; 40k, 37 s), lang:rust approve (34k, 38 s), tui approve-with-changes (1 low: wording taken; 30k, 23 s), unix approve (29k, 20 s). Round 2: 4 approve.
codex: not run (a one-file test expectation).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=63830a3edc4f -->
