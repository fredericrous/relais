---
canonical: decisions:docs/plans/2026-12-03-programme-map-status.md
phases: [2, 3, 4]
status: active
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
- Phase 2, piloted in a scratch root (a map per status, one bare, one
  with invalid metadata):
  - `claim` on a proposed map → exit 8, empty stdout, stderr names the
    next step → as expected
    (`prop is proposed: approve it first (programme skill, Chart step 5)`).
  - `claim` on invalid metadata → exit 8 → as expected.
  - `claim` on approved and legacy maps → exit 0 → as expected.
  - `check` on a bare map → exit 0 with the warning; on `approved` with
    no date → exit 2 with `path:line` → as expected.
- Phase 3: `cargo test -p relais --test it programme_skill` → 5 pass;
  with Chart step 5 deleted from `SKILL.md` →
  `the_approve_step_names_its_three_options` fails → as expected.
- Phase 3: `relais programme check` on each of relais's own maps →
  `follow-ups` exits 0 with no warning (`standing`); six maps exit 0
  with the missing-status warning; `dispatch-and-ledger` and
  `relais-modularise` exit 2 on ticket problems that 0.101.0 reports
  the same (unknown repos in t09, ticket status `done` in t11, t12,
  t19), so they predate this change.
