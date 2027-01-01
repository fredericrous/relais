---
status: done
branch: prog/follow-ups/f561-greengate-land-esbuild-tarball-pruned
repos: [relais, decisions]
adrs: []
ticket: decisions:follow-ups/f561-greengate-land-esbuild-tarball-pruned
plan-id: p-01MB8J0V859BHGCHZ0QB05VE44
---
# The disk reclaim leaves the pnpm store alone

## Review panel
👉 **Decide:** none — drop the pnpm cleaner; this Mac stays exposed until upgraded.
**Changed by review:** test isolation from `/private/tmp`, narrower Goal, help text.
📍 relais, decisions · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 4 approve after fixes; 1 rejected; words 394 → 522 (×1.32), review fixes.
📄 Full reviews: [reviews](2027-01-01-reclaim-keeps-pnpm-store.reviews.md)

## Picture

```
today:  disk under floor -> reclaim -> pnpm store prune
          -> store files with one hard link are deleted
          -> next offline install: NO_OFFLINE_TARBALL

after:  disk under floor -> reclaim -> cargo, npm, go, uv, brew
          -> pnpm is not run; the store keeps what lockfiles pin
```

The reclaim used to delete files from the shared pnpm store; after this plan it never runs a pnpm cleaner.

## Goal

From the build that carries this change, the programme's disk reclaim no longer removes `esbuild` from the pnpm store. This Mac runs an older build, which can still prune under the floor until a newer one is installed. Cause, from ticket `f561-greengate-land-esbuild-tarball-pruned`: `relais programme reclaim` runs `pnpm store prune`, which deletes store files with one hard link; esbuild's postinstall leaves its `bin/esbuild` with one. The ledger `~/.local/state/relais/orchestrator/reclaimed.jsonl` shows prunes at 2026-12-22T12:50:50Z and 13:32:28Z, each before one of the two failed lands.

## Non-goals

- No change in greengate: its own snapshot install uses `--prefer-offline`; the failing step was greenrack-lexical's `greengate.snapshotPrepare pnpm install --offline`.
- No install of the fixed build on this Mac: a newer build needs the greenlift cutover, which another ticket holds.
- No replacement cleaner for the pnpm store, and no change to the other cleaners.

## Code review

- relais: backend, lang:rust, unix, tui
- decisions: none — markdown only

## Behaviour

`programme reclaim`, by hand or from the tick, never plans or runs `pnpm store prune`. The other five tool cleaners run as before. It frees less: the 108 recorded prunes freed 11.3 GB in all, median 0 MB, at most 2.0 GB. Under the floor, reclaim may reach `tmp`, `repo-output` and `repository` removals sooner.

## Phases

- [x] Phase 1 — drop the `pnpm` entry from `tool_caches` and say why in a comment: `crates/greenlift-programme/src/programme/reclaim/host.rs`; a test in `crates/greenlift/tests/programme_repos.rs` (see Verification); the `reclaim` help text says the pnpm store is never pruned: `crates/greenlift/src/cli/mod.rs`; the release note `changes/reclaim-keeps-pnpm-store.md`.

## Decision log

- 2027-01-01 — remove the cleaner rather than prune then repair, because the repair needs the network and every lockfile on the host, and greenbelay already treats a manual prune as unsafe (`pnpm-store-prune`). decided-by: agent (ADR-0080).
- 2027-01-01 — greenrack f455 concluded that only a manual prune removed these files; the tick's reclaim (since 2026-12-16) was missed there.

## Verification

- Phase 1: after `keep_off_the_machine` (its `find` stub is required: `/private/tmp` is a tmp root whatever `HOME` and `TMPDIR` say), with its `npm` and `pnpm` stubs overwritten to record their calls, `pgrep` stubbed to exit 1, and a temporary `HOME` and `TMPDIR`, `reclaim --yes` under an unreachable floor runs `npm` (positive control: the source was reached) and never `pnpm`, and prints no `pnpm store prune`. It fails before the change and passes after; the push gates pass. → 2027-01-01: fails with `host.rs` at the plan commit (rc 101), passes with the change; commit gate 33 checks passed, its `cargo test` skipped by mode rnd.
- Acceptance: in greenrack-lexical, two lands in a row run its offline `snapshotPrepare` with no `ERR_PNPM_NO_OFFLINE_TARBALL` → 2027-01-01: observed in a throwaway clone with a local bare remote (in `rnd` mode a land on the repository runs no test gate, so builds no snapshot): two `greengate land` in a row each ran `pnpm install --offline --frozen-lockfile` against the host store, 730 reused, 0 downloaded, no miss; `reclaimed.jsonl` held 216 `pnpm store prune` lines before and after. This shows the store is whole, not that the installed build stopped pruning; that check (no `pnpm store prune` in `reclaimed.jsonl` after the install) is a follow-up ticket.


## Implementation review

- approve-with-changes (implementation-review, opus): plan not yet closed; Phase 1 ticked, acceptance still open; no code defect. 90k, 63 s.
- approve: backend (53k, 56 s), lang:rust (47k, 42 s; low test-name shadow, deliberate: cosmetic), unix (51k, 28 s).
- approve-with-changes, tui: help sentence sits inside the checkout passage; deliberate: low, cosmetic. 40k, 49 s.

<!-- panel: repos=relais,decisions adds= reviewers=backend,lang:rust,tui,unix body-sha=11a11ea85902 -->
