---
canonical: decisions:docs/plans/2026-12-03-programme-map-status.md
phases: [2, 3, 4]
status: done
---
# A programme runs only once approved (pointer)

Part of [A programme runs only once approved](https://github.com/fredericrous/decisions/blob/main/docs/plans/2026-12-03-programme-map-status.md).
The plan lives in the decisions repository, which owns ADR-0095. This
repository carries Phases 2–4: the map front matter and its status in the
`relais programme` commands and the session-start listing, the programme
skill's Approve step, and the release.

## Code review

- relais: backend, lang:rust, unix, tui, architect

## Verification

Observed on this branch, before the push (driven → expected → actual):

- Phase 2, live, read-only: `relais programme list --no-fetch --json`
  over `~/Developer/Perso`, 0.101.0 against the built binary → only a
  `status` field added → 45 maps, the only difference is `"status":
  "legacy"` on each.
- Phase 2, piloted with the final binary in a scratch root (a map per
  status, one bare, one with `status = "aproved"`, `origin/main` set to
  the commit):
  - `list --json` → `proposed`, `approved`, `standing`, `abandoned`,
    `done`, `legacy`, `invalid` → as expected.
  - `claim` on proposed, abandoned and invalid → exit 8, empty stdout,
    the next step on stderr with
    `(read from origin/main; git fetch origin if the approval just merged)`
    → as expected; on done, legacy, approved and standing → exit 0.
  - `next --from` on proposed, abandoned, done → exit 22 with the next
    step; on the invalid map → exit 2 naming `relais programme check`;
    on an approved map with only a ticket due 2027-01-15, beside the
    invalid map → exit 22, `parked: next due 2027-01-15` (exit 2 before
    the delta fix).
  - `check` on the bare map → exit 0 with the warning, `--json` problems
    `[]`; on the invalid map → exit 2 at `map.md:2`.
- Phase 3: `cargo test -p relais --test it programme_skill` → 5 pass;
  with Chart step 5 deleted from `SKILL.md` →
  `the_approve_step_names_its_three_options` fails → as expected.
- Phase 3: `relais programme check` on each of relais's own maps →
  `follow-ups` exits 0 with no warning (`standing`); six maps exit 0
  with the missing-status warning; `dispatch-and-ledger` and
  `relais-modularise` exit 2 on ticket problems that 0.101.0 reports
  the same (unknown repos in t09, ticket status `done` in t11, t12,
  t19), so they predate this change; filed in the inbox.
- Live, read-only, final binary: `list --no-fetch --json` over
  `~/Developer/Perso` → 45 maps, 44 `legacy` and this branch's
  `follow-ups` `standing`, none `invalid`.

## Implementation review

- implementation-review (opus): approve-with-changes ×2, then approve-with-changes on the last delta; fixed the MapMetadata enum, adopt test, `next` exit from its own map; kept the "see above" order as a filed follow-up (41k–91k, 43–141 s).
- backend, lang:rust, unix, architect (sonnet): approve-with-changes, then approve on the delta; deliberate: bare refusal text, local tuples, dateless `done` stays invalid.
- tui (sonnet): approve-with-changes twice, then approve; per-status next steps, shorter session-start line, problem line at the first key.
- f30–f32 changed only their `## Resolution` heading: they already failed `check` on origin/main, so `standing` could not pass without them (Phase 3 `widen_scope`).

Phase 4: the v0.102.0 release commit (`Cargo.toml`, `Cargo.lock`,
`plugin.json`, `CHANGELOG.md` collected from `changes/`), with the
person's 🧑 decision: `epic-vocabulary` is `proposed`. The release
workflow and `relais --version` are recorded in the canonical plan.
