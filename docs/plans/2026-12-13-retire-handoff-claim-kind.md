---
status: active
branch: prog/follow-ups/f84-retire-handoff-claim-kind
repos: [relais]
adrs: []
ticket: relais:follow-ups/f84-retire-handoff-claim-kind
plan-id: p-01M9PQ95K2XP77FR7C7S0WYR01
---
# Retire the handoff claim kind

## Review panel

👉 **Decide:** none — approve if no `handoff` claim needs reading beyond "expired".
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, lang:typescript, tui, unix (sonnet), codex.
**Changed by review:** old file test is literal TOML plus a 60 s negative case; takeover race kept over an old file; `next --claim` break named.
**Verdicts:** round 1: 5 approve-with-changes; round 2: 4 approve, 1 approve-with-changes; codex approve; 9 carried; words 768 → 945 (×1.23); remove 0, merge 0.
📄 Full reviews: [2026-12-13-retire-handoff-claim-kind.reviews.md](2026-12-13-retire-handoff-claim-kind.reviews.md)

## Picture

```
kind = "work"      --> Claim { Kind::Work }       --> held for 8 h
kind = "handoff"   --> Unparsed { modified_at: 0 } --> never held, swept
other bad file     --> Unparsed { mtime }         --> held 60 s
```

The retired kind is read only to be recognised as expired.

## Goal

Nothing has written a `handoff` claim since drive-only t14 (2026-12-04):
`launch` writes `work`, and `SlugLock::reserve_handoff` is only a test
fixture. The kind's readers can only meet an expired claim. Remove the
kind and everything that reads it, so `claim::Kind` has `Work` alone. A
`handoff` file still on disk reads as expired, never as an error and
never as a held ticket.

## Approach

- `programme/claim/rules.rs`: `Kind` keeps one variant, `Work`, and still
  serialises `kind = "work"`, so an older relais keeps reading the files
  this one writes. `HANDOFF_HOLD_SECS`, `Claimant`, and the `previous`
  argument of `resolve_session` go. `Resolution::Claimed` carries the
  claim alone. `held` loses its handoff arm.
- `programme/claim/store.rs`, `read_record`: a file that does not parse
  as a `Claim` is parsed again as a `toml::Table`; one whose `kind` is
  the string `"handoff"` (other fields present or not) reads as
  `ClaimRecord::Unparsed { modified_at: 0 }`, a record no clock holds
  (as an unreadable mtime already reads as 1970). It is never held,
  `in_flight` does not count it, `sweep` deletes it with `Expire`, and
  `claim_work` over it creates a fresh claim. A corrupt file of any other
  shape (not TOML, no `kind`, a non-string or other `kind`) keeps its
  60 s grace. `Claim.kind` and `Holder::Session.kind` stay on purpose:
  the field is the on-disk format older binaries read. `claims_of` skips it as it skips any
  unparsed file, so `relais programme session` answers `reason: none`
  for a session whose only claim is an old handoff file.
- `store.rs`, `claim_work`: the handoff takeover arms go;
  `Event::Takeover` and `Acquired::TookOver` go with them (no reader
  parses `"takeover"` from the claims log). `reserve_handoff` goes.
  `claims_of`, `is_work_of` and `refresh_work` drop their now-trivial
  `kind == Work` tests; the `remove_work` and `Claim.from` doc comments
  stop naming handoffs (`from` stays: a steal sets it).
- `programme/capacity.rs` `in_flight`, `programme/watch.rs`,
  `programme/analysis.rs`: the handoff arm and its test fixtures go.
- `cli/programme.rs`: `KindView::Handoff` goes; the JSON `holder` field
  stays and is always `"self"` (the plugin requires the field);
  `session_command` loses `previous`; `release`'s NotHolder text loses
  the handoff arm; the `took over` lines go.
- `cli/mod.rs`: the hidden no-op `next --claim` and
  `programme_warn_next_claim_deprecated` go; the removal is named a breaking change in the fragment (an old caller now gets clap's exit 2). `session --previous` stays
  accepted but hidden and read by nothing, because the installed plugin
  passes it after every `/clear` until `relais install` replaces it, and
  clap would refuse an unknown flag with exit 2. Its help says so, with a
  `holds-until: 2027-03-01` marker. It prints no stderr note: the plugin
  passes it after every `/clear`.
- `claude-plugin`: `programme.ts` stops passing `--previous` and stops
  accepting `kind: "handoff"` and `holder: "previous"`; `store.ts` drops
  `previous`; `map.ts` drops the `◀ next` marker; README lines 90–106
  and `tests/{programme,map}.test.ts` follow.
- Tests: `programme_claims.rs` cases calling `next --claim` (deprecation
  warning, lines ~201 and ~234) go or drop the flag; `programme_session.rs`
  `holder == "previous"` case goes and one case shows `--previous` is
  accepted and ignored. `programme_session.rs` and `programme_claims.rs` lose the
  handoff fixtures and cases (`a_handoff_of_the_previous_session…`,
  `two_concurrent_takeovers_of_one_handoff_claim…`, …; the concurrent one becomes two concurrent `claim_work` calls over an old `handoff` file, asserting exactly one `Created` and one `Refused`); the
  `claim.rs`, `hook/respond.rs` and `shared_state/fake.rs` handoff cases
  go or become `work` cases where the property they pin is not the
  handoff itself. `programme/watch.rs`'s `Unparsed { modified_at: NOW }`
  fixture stays: it pins a corrupt file, not a handoff.
- A new test in `claim.rs`: a `handoff` claim file written with
  `std::fs::write` as literal TOML (the layout `reserve_handoff` wrote,
  since the helper is gone), with a fresh mtime and no back-dating, is
  absent from `held_ids` and `holds`, is not counted by
  `capacity::in_flight`, is deleted by `sweep` with an `expire` log line,
  and `claim_work` by another session over it returns `Created`. A
  negative case: invalid TOML, and a file with `kind = "bogus"`, are
  still held for 60 s.
- `changes/retire-handoff-claim-kind.md`: the fragment.

## Phases

- [x] Phase 1: the change above, one PR. Files: `crates/relais/src/programme/claim/rules.rs`, `crates/relais/src/programme/claim/store.rs`, `crates/relais/src/programme/claim.rs`, `crates/relais/src/programme/capacity.rs`, `crates/relais/src/programme/watch.rs`, `crates/relais/src/programme/analysis.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/src/hook/respond.rs`, `crates/relais/src/shared_state/fake.rs`, `crates/relais/tests/programme_session.rs`, `crates/relais/tests/programme_claims.rs`, `claude-plugin/hooks/programme.ts`, `claude-plugin/hooks/store.ts`, `claude-plugin/hooks/map.ts`, `claude-plugin/tests/programme.test.ts`, `claude-plugin/tests/map.test.ts`, `claude-plugin/README.md`, `changes/retire-handoff-claim-kind.md`.

## Verification

- `cargo test -p relais` green; `cargo clippy -p relais --all-targets -- -D warnings` clean.
- `git grep -n 'Kind::Handoff\|reserve_handoff\|HANDOFF_HOLD_SECS\|Claimant\|TookOver\|Takeover\|KindView::Handoff'` in `crates/` prints nothing; `git grep -n 'handoff\|previous' claude-plugin/hooks` prints only the map's `Handoff` section.
- The new old-file test passes, and fails when the `read_record` branch is removed (the file then holds for 60 s).
- `sh scripts/plugin-test.sh` (through `make plugin`) green.
- Piloted: with a scratch `RELAIS_STATE_DIR`, write a `kind = "handoff"` claim file by hand; `relais programme session --session x --previous y --json` exits 0 with `reason: none`; `relais programme next --claim` exits 2 (unknown flag).

Actuals (2026-12-13, by hand on the worktree, load 20–110):

- clippy clean. `cargo test -p relais`: lib 1558 passed, bin 176 passed,
  every integration binary green except
  `programme_cli::a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock`
  (`programme list`, exit 0 for SIGINT), which this change does not touch
  and which passes alone: a load flake, reported as a follow-up in the ticket's DONE report.
- The greps print nothing in `crates/`; in `claude-plugin/hooks`, `previous`
  hits only unrelated locals and comments.
- With the `read_record` branch removed, both old-file tests fail
  (`held_ids` holds `t1`; `claim_work` returns `Refused { Unreadable }`).
- Plugin suite: 620 passed; the 5 failures are the 5000 ms timeout under
  load, in files this change does not touch, twice; `map` and `programme`
  tests pass.
- Pilot as written: `reason: none`, exit 0; `next --claim` exit 2.

Rollback: revert the PR before the tag; after the tag, a fix ships as the
next version.

## Non-goals

- The decisions text naming handoff reservations (work.programme-map,
  ADR-0095): a separate inbox line, for the decisions corpus.
- The map's `## Handoff` section, size handoffs, f106's frontier
  handoff-held, and `launch`'s handover (`TakeBack`): other concepts that
  share the word.
- Removing the hidden `session --previous` itself: a later release, once
  installed plugins no longer pass it.

## Code review
- relais: backend, lang:rust, lang:typescript (unix, tui left out: one hidden flag removed, no visible output change)

<!-- panel: repos=relais reviewers=backend,lang:rust,lang:typescript,tui,unix body-sha=207debbdef2c -->
