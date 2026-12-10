+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `relais report` shows the salvage rate per model

## Question

The SPEC counts a contained salvage (`relais decide --answer salvaged`, the
landed code is the worker's candidate unchanged) as a positive label for the
worker, beside relais's own acceptance. `relais report` puts salvages in the
primary metric's denominator but never breaks them down by model, so the
one number that says how good a model's candidates really are (accepted +
contained salvage, against genuinely blocked) cannot be read off a report.

Measured 2026-12-01 on the ledger since 11-10: 62 salvages, 28 contained,
29 not contained, 5 unrecorded; 43 of the 62 runs had stopped for an
infrastructure reason (`admission_wait_exhausted` 25, `limit_reached` 8,
`process_crash` 5, `env_missing` 3, `disk_low` 2), 15 for the work itself
(`behavioral_failure` 9, `review_findings` 2, `verification_inputs_changed`
4). Every one of the 62 was answered by the orchestrating session, none by
the person. Joined to dispatches, sonnet reads 125 accepted, 86 blocked, of
which 33 were later salvaged. The person asked (2026-12-01) for salvage to
be the way a model is judged, as one observed repository suggested.

## Look at

- `docs/SPEC.md` §9 (salvaged) and the denominator paragraph of the
  primary metric; `learn::features` (`person_salvage_contained`,
  `orchestrator_salvage_contained`); `learn::salvage`.
- `relais report runs --json` and the `repair_outcomes` section, which is
  the nearest per-model table today.
- Ledger: `decisions.resolution = 'decision_salvaged'`, `candidate_contained`,
  `raised_reason`; `dispatches.intent_json.$.model`.

## Answer looks like

`relais report` (and `--json`, a new schema number) carries one row per
model: accepted, contained salvage, uncontained salvage, blocked for the
work, blocked for infrastructure (by `raised_reason` class), with the
contained salvages counted toward the model's success and the infrastructure
blocks kept out of its failures. Who answered the salvage (person or
orchestrator) is shown beside the count, never folded into one number.

## Resolution

gist: `relais report` carries `model_outcomes` (schema 21): one row per worker model, a contained salvage counted as success, infrastructure stops out of the rate, the salvage's actor kept apart.

Plan `docs/plans/2026-12-10-salvage-rate-by-model.md`. Each root run of the
window is counted once under the model of its last worker attempt; a
`kind: verify` run follows its candidate (the `index` it names first) to the
model that wrote it, and that source run is `other` under `superseded`. Buckets:
accepted (relais / approve), salvage contained / uncontained / unknown by
actor, stops by reason classed work / infrastructure / other (an exhaustive
match over `Reason`). Rate = (accepted + contained) / (that + uncontained +
work stops). New ledger reader `Ledger::verify_candidate`; `WorkerAttempt`
gains `index`. SPEC §11 paragraph beside the repair outcomes.

Measured on a copy of the ledger since 2026-11-10 (672 root runs, every one
in one bucket): 64 salvages, 28 contained / 30 uncontained / 6 unknown, all
answered by the orchestrator (equal to the sqlite count); sonnet 508 runs,
accepted 210 (196 relais, 14 approve), rate 80% (237/296), 76 infrastructure
stops (61 `admission_wait_exhausted`) and 107 superseded sources kept out;
haiku 95% (41/43); opus 33% (1/3); 108 runs with no worker model, 97 of them
infrastructure stops before any worker ran (`blocked_preflight` 60).
