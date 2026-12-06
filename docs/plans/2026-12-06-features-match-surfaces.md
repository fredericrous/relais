---
status: active
branch: prog/feature-map/t20-relais-surface-drift
repos: [relais, decisions]
adrs: [ADR-0093]
ticket: decisions:feature-map/t20-relais-surface-drift
plan-id: p-01M950H87EEB0K0Y0M2VJK7W6Z
---
# Features match the surfaces again

## Review panel

👉 **Decide:** none — approve if one Scenario per surface, with bypass outcomes read from current `consent.ts`, is the fix.
📍 relais, decisions · 2 phases · next: Phase 1. Panel: backend (sonnet-5-5), codex.
**Changed by review:** bypass Rules follow `3ec6c0b98` (no grant written, no holdout confirmed); pre-merge re-check added.
**Verdicts:** backend approve (round 2), codex approve-with-changes (1 high applied); 2 carried; words 639 → 815 (×1.28, the high exempt); remove 0, merge 0.
📄 Full reviews: [2026-12-06-features-match-surfaces.reviews.md](2026-12-06-features-match-surfaces.reviews.md)

## Picture

```
 today (relais main)                  after this plan
 -------------------                  ---------------
 surface list --check--> 7 drift      surface list --check--> ok
   programme adopt   (gone, Scenario)   adopt Scenario removed
   launch launches wait               5 Scenarios in
   watch capacity    (no Scenario)      work-programme-tickets
   UserPromptSubmit  (no Scenario)    1 Scenario each: set-up-relais,
                                        run-a-task-verified,
                                        confirm-holdouts
```

The greencrag check of relais against its surface list goes from seven drift
findings to `ok`, because each surface gets exactly one owning Scenario.

## Goal

greencrag P6 found 7 drift findings in relais `features/` against the surface
list at relais `81714901f`: one Scenario for a removed command, six surfaces
with none. This plan brings `features/` back in line, by rubric v8, so
`greencrag check -C relais --surfaces <list>` prints `ok` on relais `main`.

## Non-goals

- No code change in relais: only `features/` and this plan.
- No change to greencrag, to rubric v8, or to the surface list's infra labels.
- No re-mapping of features beyond the 7 findings, except Rules the new
  Scenarios would otherwise contradict.

## Code review

- relais: none — docs-only change to `features/` Markdown; no code, no contract.
- decisions: none — the ticket's Resolution only.

## Behaviour

Each finding, and where rubric v8 sends it:

- `cli:relais programme adopt` (removed in relais `53f40ce43`): its Scenario
  and its line in the `After` list leave `features/work-programme-tickets.md`.
  The Rule "A cleared session's claims are handed off or dropped" stays: the
  SessionEnd hook still does it.
- `cli:relais programme launch`, `launches`, `wait`, `watch`, `capacity`:
  their code is `crates/relais/src/cli/programme/`, which
  `work-programme-tickets` owns (A2), and each is a verb of the ticket-claim
  lifecycle (B6: start, list, wait for, free a dead session's claims) or a
  display of the programme's claims (B3). Each gets one Scenario there, named
  by its key (A6), `after: -` (C2c: claims are made by the feature itself,
  C3). Two Rules join: a launched session holds the ticket's claim and keeps
  it when the launcher stops; a dead session's claims are freed only on
  request, as SessionEnd would.
- `plugin:classic.UserPromptSubmit`: the event refreshes the session's
  permission mode. Three features react (A6, one Scenario each, `after: -`):
  `set-up-relais` (`tool:onboard`), `run-a-task-verified` (`tool:trust`)
  and `confirm-holdouts` (`tool:trust_holdouts`). Describe the outcomes at
  the P6 pin and current main, after `3ec6c0b98` and `cd9cba72c` superseded
  `63b9b2491`: bypass accepts proposed onboarding checks without a dialog,
  permits runs for the session without writing a trust grant, and leaves
  unconfirmed holdouts unconfirmed. Choosing bypass is not holdout consent.

## Features

- `features/work-programme-tickets.md`: Scenario `cli:relais programme adopt`
  removed; Scenarios `cli:relais programme launch`, `launches`, `wait`,
  `watch`, `capacity` added; Rules added: "A launched ticket session holds the
  ticket's claim, and keeps it when the launcher stops waiting." and "A dead
  session's claims are freed only on request, as its SessionEnd would."
- `features/set-up-relais.md`, `features/run-a-task-verified.md`,
  `features/confirm-holdouts.md`: add one `plugin:classic.UserPromptSubmit`
  Scenario to each, triggered by a prompt refreshing the permission mode,
  with `after: -` and a feature-specific Outcome matching the Rules below.
- `features/set-up-relais.md`: bypass accepts proposed checks without a
  dialog and writes and commits the policy without creating a trust grant;
  when no checks are proposed, a command still needs to be supplied.
- `features/run-a-task-verified.md`: bypass admits runs for the session
  without creating a persistent grant; a normal session still needs one.
  Qualify the existing missing-grant Rule accordingly.
- `features/confirm-holdouts.md`: preserve "Only a person confirms a holdout".
  In bypass mode the tool returns unconfirmed without a confirmation dialog;
  unconfirmed automatic holdouts are skipped, while explicitly requested
  ones block the run with `holdout_unconfirmed`.
- Align the existing tool Scenarios with these conditional outcomes so they
  do not promise a question or grant in every permission mode. Evidence:
  `claude-plugin/hooks/consent.ts:326`, `:397`, `:474`, `:517` and `:528`.

## Phases

- [x] Phase 1 — edit the feature files: `features/work-programme-tickets.md`, `features/set-up-relais.md`, `features/run-a-task-verified.md`, `features/confirm-holdouts.md`
- [ ] Phase 2 — close the ticket in decisions: `docs/programmes/feature-map/t20-relais-surface-drift.md`

## Verification

Observed 2026-12-06, greencrag built from its `origin/main` `8c50fc6`, relais
`origin/main` `ae585a1d7` (the branch base), input → expected → actual:

- `greencrag check -C <relais worktree>` → `ok`, exit 0 → `ok`, exit 0.
- `greencrag check -C <relais worktree> --surfaces <list>`, the list being the P6 list with its `cli:` keys regenerated on relais `origin/main` by `surfaces_cli.py` (71 keys, identical to the pin's; `git diff 81714901f origin/main` touches one docs file only) → `ok`, exit 0 → `ok`, exit 0 on the reviewed tree `f688a054`.
- Same check before the edit → the 7 findings, exit 1 → exactly the 7, exit 1.
- The three bypass outcomes against current code → each holds: onboarding takes the proposed checks without a dialog and commits the policy with no grant (`consent.ts:205`, `:517-530`), and with no proposed check the dialog still opens (`:553-556`); trust writes no grant (`:326-327`, `bypassReady` `:193`); holdouts stay unconfirmed, an automatic one skipped and a named one blocking (`:397-398`, `crates/relais/src/runner/preflight.rs:748`).
- The programme Rules → backed by `relais programme launch --help` (the session keeps its claim when the waiting stops), `watch --help` (`--end-dead` frees dead claims as SessionEnd would) and `launches --help` (`--prune` deletes finished records only).

The merge-time re-check on the then-current relais `origin/main` is a pull-request step, in its body.

## Implementation review

- implementation-review (opus): approve-with-changes, round 1 then Delta; fixed the ambiguous refusal Rule (`7d31ca503`); Verification and Phase 1 recorded here. 58k + 19k tokens, 34 s + 17 s.

## Decision log

- 2026-12-06 — `plugin:classic.UserPromptSubmit` gets Scenarios, not an
  `infra:` label, because the ticket names it as a surface with none, and the
  session permission mode changes caller-visible onboarding, run admission
  and holdout-confirmation outcomes.

<!-- panel: repos=relais,decisions reviewers=backend,codex body-sha=dc874d6f9f05 -->
