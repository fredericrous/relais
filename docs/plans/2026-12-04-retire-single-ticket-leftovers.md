---
status: active
branch: prog/drive-only/t14-retire-single-ticket-leftovers
repos: [relais]
adrs: [ADR-0092, ADR-0083]
ticket: relais:drive-only/t14-retire-single-ticket-leftovers
plan-id: p-01M918BMPW8WE38CNSRHSVCDC9
---
# Retire the single-ticket reservation path

## Review panel

👉 **Decide:** none — approve if no caller still needs the reservation path, the shared-state `reserve_handoff` or `programme adopt`.
📍 relais · 3 phases · 1 PR · next: Phase 1. Panel: backend, lang:rust, lang:typescript, tui, unix (sonnet); codex: not run (ticket agent).
**Changed by review:** `--claim` kept hidden with its notice; shared-state takeover branches and the plugin's adoption named in scope; verification states outputs.
**Verdicts:** round 2: 2 approve, 3 approve-with-changes; 9 carried into implementation; words 808 → 1048 (×1.30, high findings); remove 0, merge 0.
📄 Full reviews: [2026-12-04-retire-single-ticket-leftovers.reviews.md](2026-12-04-retire-single-ticket-leftovers.reviews.md)

## Picture

```
 before (relais 0.102)                    after
 ---------------------                    -----
 programme next --claim                   programme next
   | deprecated: Intent::Look only          | Intent::Look only
   x  Intent::Reserve ---+                  v
                         v                prints the drive line
   Reservations / NodeReservations
     node::reserve_handoff  --> SharedState::reserve_handoff
     node::reserve_in_empty_programme   (local, fake, decide, conformance)
     SlugLock::reserve_in_empty_programme

 /clear --> plugin --> programme adopt     /clear --> plugin reads the view
            (takes over handoff claims)               (no adopt)

 kept: Kind::Handoff + readers, SlugLock::reserve_handoff (fixtures),
       session --previous, greenbelay NAMED (size handoff)
```

Left, what goes: the reservation path behind the deprecated flag and the
adopt takeover at `/clear`. Right, what stays: `next` without a flag, and
the readers of old `handoff` claims, removed later with the kind.

## Goal

Since `933b99f5d` (2026-12-02), `next --claim` reserves nothing
(ADR-0092): the reservation path, its shared-state half and the `adopt`
takeover at `/clear` are dead. This plan deletes them, so claims have one
writer, `relais programme claim`.

## Non-goals

- **greenbelay and skills.** The clear-relay's one-ticket `NAMED` branch
  matches the size handoff's prompt (skills `worktree-task/SKILL.md:915`,
  greenbelay `src/hook.rs:497`), which the ticket keeps. skills `parts/`
  has no `--claim` and no single-ticket step.
- **The `handoff` claim kind and its readers.** These stay:
  `claim::Kind::Handoff`, `rules::own_handoff`, the `session --previous`
  view, capacity, watch and the release message. Old claim files still parse
  as this kind; all have expired (2 h hold; the last `create` in
  `claims/log.jsonl` was 2026-12-01 19:23). `SlugLock::reserve_handoff`
  stays as the readers' fixture writer. Retiring the kind changes the
  claim-file format: a follow-up.
- `session --previous` stays: an older plugin passes it.
- The `install/mod.rs` pins stay. They assert that single-ticket text is
  absent from the programme skill, which guards this removal.

## Code review

- relais: backend, lang:rust, lang:typescript, unix (tui left out: no output a person reads changes beyond a removed flag and subcommand; architect left out: a removal inside existing modules, no new contract)

## Behaviour

- `relais programme next --claim` stays accepted for one release as a hidden,
  ignored flag: exit 0, the drive line on stdout, the deprecation notice on
  stderr. A caller still passing it must not break. The flag goes with the
  `handoff` kind in the follow-up. `relais programme next` without the flag is
  unchanged.
- `relais programme adopt` no longer exists, so it exits 2. The plugin no
  longer runs it after `/clear`, and no longer shows the
  `ticket not adopted` note. An older plugin that still runs it gets exit 2,
  which already ends its adoption silently: `adoptOnce` records an event and
  draws nothing (`claude-plugin/tests/programme.test.ts`, the
  `unrecognized subcommand` case).
- These are gone from the library: `claim::Intent::Reserve`, the
  `claim::Reservations` trait, `shared_state::node::NodeReservations`,
  `node::reserve_handoff`, `node::reserve_in_empty_programme`,
  `SlugLock::reserve_in_empty_programme`, and the `SharedState` trait
  method `reserve_handoff`. Its implementations in `local.rs`, `fake.rs`
  and `cli/decide.rs` go too, along with its conformance cases, the fake's handoff-hold takeover branches in `claim_ticket`, and any helper only those reached (`ticket_request`, `ticket(..)`); after removal `git grep -n handoff -- crates/relais/src/shared_state` leaves only reader-side hits. No
  `SharedState` server outside this repository implements the method
  (checked by a grep of `~/Developer/Perso`).
- `claim::next` takes no `Reservations` argument, and `claim::Intent` has
  only `Look`, so `Intent` is removed too, in the same phase. Tests in `claim.rs` that cover a kept reader (`own_handoff`, capacity, watch) are rewritten to build their claim with `SlugLock::reserve_handoff`; only tests of the reserve path itself are deleted. These are 0.x library
  breaks, named as removed in the release note.

## Phases

All three phases land in one PR, so the plugin stops calling `adopt` in the
release that drops it.

- [x] Phase 1 — the CLI and library path: `crates/relais/src/cli/mod.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/decide.rs`, `crates/relais/src/programme/claim.rs`, `crates/relais/src/programme/claim/store.rs`, `crates/relais/src/programme/claim/rules.rs`, `crates/relais/src/shared_state/mod.rs`, `crates/relais/src/shared_state/node.rs`, `crates/relais/src/shared_state/local.rs`, `crates/relais/src/shared_state/fake.rs`, `crates/relais/src/shared_state/conformance.rs`, `crates/relais/src/hook/respond.rs`, `crates/relais/tests/programme_claims.rs`, `crates/relais/tests/programme_session.rs`
- [x] Phase 2 — the plugin's adoption (removes `memory.adopt`, `adoptPrevious`, `adoptOnce`, `adoptNote`, `OLDER_ADOPT`, `ADOPT_GIVE_UP_MS`, `READ_FLOOR_MS`, the `Adoption` type, the `adopt` event kind and the `adopt` word in `PROGRAMME_COMMAND`; keeps `memory.previous` and the `--previous` argument of the session read; the read bound becomes a flat `PROGRAMME_BOUND_MS`; new tests: after a clear no `adopt` run happens and the read still carries `--previous`, and `isProgrammeCommand` rejects `relais programme adopt`): `claude-plugin/hooks/programme.ts`, `claude-plugin/hooks/store.ts`, `claude-plugin/hooks/events.ts`, `claude-plugin/tests/programme.test.ts`, `claude-plugin/README.md`
- [x] Phase 3 — text and notes: `docs/SPEC.md` (its `programme` text and exit codes), `docs/shared-state.md`, the README's adopt paragraph replaced by one sentence (after `/clear` the plugin reads the view with `--previous`), a fragment under `changes/` (`amont changelog new`) naming `programme adopt` removed, `next --claim` hidden, and the removed `SharedState::reserve_handoff`, and the ticket's Resolution `docs/programmes/drive-only/t14-retire-single-ticket-leftovers.md`

## Decision log

- 2026-12-04 — The precondition held. A clear-relay 0.3.0 session
  (`c277c8ff`, decisions feature-map, 2026-12-04 14:38 CET) logged
  `named.tickets`. No single `ticket` line was logged after 2026-12-01.
- 2026-12-04 — The `handoff` kind stays this time, because removing it
  changes the claim-file format and every reader. The follow-up is filed
  in the inbox.
- 2026-12-04 — A grep of every repository under `~/Developer/Perso` for
  `programme adopt` and `next --claim` (plans, programmes, ADRs and
  changelogs aside) finds callers only in relais itself; the other hits are
  copies of the decisions pack.

- 2026-12-04 — `rules::own_handoff` and `SlugLock::held_ids` were removed too. Both were reached only by `Intent::Reserve` (step 0's re-pick and the reserve arm). The kept readers never called them, so "Non-goals" listed `own_handoff` among the readers by mistake.
- 2026-12-04 — F4b delta: implementation-review flagged the `deprecated_claim: bool` parameter under `functions.no-flag-arguments`. The notice now prints in the CLI's `next` arm (`warn_next_claim_deprecated`), and `next_command` takes no flag. The full `cargo test -p relais` suite runs at the push gate; locally, only the filters listed under Outcome ran.
- 2026-12-04 — F4b, round 1: all five approve-with-changes. Taken: SPEC's leftover `adopt` clause, the dead `held_ids`, stale comments, the `Reservation` enum replaced by a bool, the retry line no longer repeating `--claim`, the fixture-only note on `reserve_handoff`, the exit-code check on `programme --help`, the plugin test's dead assertion, and the README wrap. Not taken: filtering legacy `adopt` events out of the plugin's event list. The status counters skip unknown kinds, and the list scrolls them out at 200 entries.

## Verification

- The built binary, `relais programme next --claim --from relais:drive-only`
  → exit 0, the drive line on stdout, the deprecation notice on stderr only;
  `tests/programme_claims.rs` keeps its notice test → exit 22 on drive-only, whose only open ticket is t14 and held, so `parked` is printed; the stderr is only the notice that names `relais programme claim <slug> <id>`.
- `relais programme adopt --previous x` → exit 2, empty stdout, clap's
  `unrecognized subcommand` on stderr; a new `tests/programme_claims.rs` case
  asserts it → exit 2, 0 bytes of stdout, `error: unrecognized subcommand 'adopt'`; `programme_adopt_is_gone_and_exits_2_as_an_unrecognized_subcommand`.
- `relais programme --help` lists no `adopt`, and `next --help` no `--claim`
  → 0 and 0 matches.
- `relais programme next --from relais:drive-only | head -1` → exit 0,
  empty stderr → with `pipefail` and `head -c0`: exit 22 (parked, as above), 0 bytes of stderr.
- The ticket's Resolution lists each removed path with what proves nothing
  reaches it: a compile error for the library items, the exit-2 test for
  `adopt`, the plugin's no-adopt test → written in the ticket file.
- After each removal, `cargo build -p relais --all-targets --features conformance`
  with no unused warnings. This proves nothing was left behind for the
  removed code to reach. `cargo clippy -D warnings`, `cargo test -p relais`,
  and the plugin tests (`bun test` in `claude-plugin`) all pass, with the plugin's typecheck (`tsc --noEmit` or its script) clean, since bun does not check types.
- `git grep -n -E 'Intent::Reserve|NodeReservations|reserve_in_empty_programme|programme adopt|ticket not adopted|\badopt\b' -- crates claude-plugin docs/SPEC.md docs/shared-state.md`
  → hits only in the test files' negative cases and in SPEC.md's "`adopt` … is gone" sentence. `adopt` in the admission code is a different word.

## Outcome

- Phase 1 (`53f40ce43`) removed the reservation path, the shared-state `reserve_handoff` and `programme adopt`. `cargo build -p relais --all-targets --features conformance` is clean, with no warnings.
- Phase 2 (`6c404c0b5`) removed the plugin's adoption. `claude plugin validate` passes, and `scripts/plugin-test.sh` runs 598 pass, 0 fail. The plugin has no tsconfig and no typecheck script; `validate` loads the hooks module.
- After the F4b fixes, `cargo clippy -p relais --all-targets --features conformance -D warnings` is clean, and `cargo test -p relais --features conformance` passes for `programme_claims` and `programme_session` and the lib filters `programme::claim`, `shared_state`, `hook::respond` and `cli::programme`. The push gate runs the whole suite.
- Phase 3 added the docs, the fragment `changes/retire-single-ticket-leftovers.md` and the ticket's Resolution.
- The session that wrote phases 1 and 2's plan died after phase 1. A relaunched session (b77b2ed7) continued in the same worktree.

<!-- panel: repos=relais reviewers=backend,lang:rust,lang:typescript,tui,unix body-sha=b1b45fd76443 -->
