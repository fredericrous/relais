---
status: done
branch: prog/follow-ups/f79-launch-brief-names-ticket-plan
repos: [relais]
adrs: []
ticket: relais:follow-ups/f79-launch-brief-names-ticket-plan
plan-id: p-01M9JFBXB87DV1AX6FNRJAV6NA
---
# Launch brief names ticket plan

## Review panel

👉 **Decide:** none — approve if one sentence in the brief, with the ticket key filled in, is enough for a session to write its plan first.

📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.

**Changed by review:** the `ticket:` key comes from `plan_holder::ticket_key` and the launcher's `target.repo`, not from the path; the `<repo>` fallback is gone; Verification states input and expected.

**Verdicts:** round 1 3 approve-with-changes, 1 approve; round 2 4 approve; codex approve-with-changes; 6 carried; words 520 → 577 (×1.11); remove 0, merge 0.

📄 Full reviews: [2026-12-11-launch-brief-names-ticket-plan.reviews.md](2026-12-11-launch-brief-names-ticket-plan.reviews.md)

## Picture

```
 today                               after this plan
 -----                               ---------------
 brief --> session                   brief --> session
             |                         |          |
             | (skill only)            | "first commit is the plan,
             v                         |  ticket: <repo>:<slug>/<id>"
          commits, no plan             v
             |                      plan commit, then the work
             v                         |
          push guards: no ticket       v
          --> HELD                  push guards: ticket found --> DONE
```

The ticket session used to learn about the plan file only from the skill,
after this plan the launch brief itself names the plan commit and its
`ticket:` line.

## Goal

A ticket session started by `relais programme launch` reads, in its brief,
that the first commit of a code or config change is the plan
`docs/plans/<date>-<slug>.md` with `ticket: <repo>:<slug>/<id>` front matter,
and that the push guards recognise the ticket only by it. On 2026-12-11 a
session (greenrack f22) skipped that file, the push preview guard refused its
push, and it reported HELD.

## Non-goals

No change to the push guards, to the skill's protocol text, or to what a
research or grilling ticket lands (they land a Resolution with no plan).

## Code review

- relais: lang:rust (backend, unix and tui left out: one sentence added to a prompt string, no command, flag, exit code or printed output changes)

## Behaviour

`brief()` gains one sentence, in the paragraph that names the protocol:

> When the ticket changes code or config, the first commit is the plan `docs/plans/<date>-<slug>.md` with `ticket: <repo>:<slug>/<id>` in its front matter: the push guards recognise the ticket only by it.

`<repo>:<slug>/<id>` is filled with the ticket's own values, by
`plan_holder::ticket_key(repo, slug, id)`: the function `relais programme
claim` builds the key with when it asks the board which plan holds a ticket.
`repo` is a new `BriefFacts` field, the repository's name; the launcher passes
the `target.repo` it already holds (`state.repo`, the map checkout's directory
name, the value `claim` passes to the same function). So the brief for ticket
`t2` of programme `p` in repository `alpha` reads `ticket: alpha:p/t2`, and
there is no fallback placeholder. `<date>-<slug>` stays a placeholder: the
session picks the date and the plan's slug. The sentence joins the protocol
paragraph of the `format!` literal, after a space.

The sentence is the same for every ticket type. Its condition ("when the
ticket changes code or config") keeps it true for a research or grilling
ticket, which the skill lands with no plan.

## Phases

- [x] Phase 1 — the sentence and its test: `crates/relais/src/programme/launch.rs`, `crates/relais/src/cli/programme/launch.rs`, `changes/f79-launch-brief-names-ticket-plan.md`, `docs/programmes/follow-ups/f79-launch-brief-names-ticket-plan.md`

## Decision log

- 2026-12-11 — the `ticket:` value is filled in, not left as `<repo>:<slug>/<id>`, because a session that copies the line gets a key the guards match, with no step where it can pick a wrong repository name.
- 2026-12-11 — one sentence for every type, conditioned in its wording, because a branch on `kind` would have to mirror the skill's per-type list, and a prototype ticket is a code change only sometimes.

## Verification

- Phase 1: `cargo test -p relais --lib the_brief_names`, with `BriefFacts { repo: "alpha", repo_path: /r/alpha, slug: "p", id: "t2", .. }` → the brief holds each needle added to the test's existing loop (`docs/plans/<date>-<slug>.md`, `ticket: alpha:p/t2`, `the push guards recognise the ticket only by it`), and the test is red with the sentence removed → observed 2026-12-11: `the_brief_names_the_ticket_both_sessions_and_the_last_line ... ok` with the sentence; with only "the first commit is the plan" reworded, `FAILED`, the whole sentence `not in` the brief; restored, green again
- A focused test is the check: `launch` has no dry run, and a real launch starts a session.

## Outcome

Shipped: the sentence in `brief()`, the `repo` field on `BriefFacts` (both construction sites), the test, a changelog fragment and the ticket's Resolution. The test asserts the whole rendered sentence, as Codex asked, and that no unfilled `<repo>:` is left. Carried findings: 2, 3, 4, 5 and 6 are done (5 as a comment at the launcher's call site and on the field); 1 is `deliberate:` the Picture and Goal keep the placeholder form, since the reviewed body is frozen and Behaviour states the key is filled in. The skill's protocol text is unchanged.

## Implementation review

- implementation-review (opus): approve; 78k tokens, 39 s. Low, `deliberate:` no Rule in `features/work-programme-tickets.md` states that the brief names the plan commit; reported as a follow-up, outside this ticket's one sentence.
- lang:rust (sonnet): approve; 37k tokens, 12 s. Low, `deliberate:` the call-site comment names `state.repo`, which `target.repo` is cloned from; the `<repo>:` negative assertion stays as the regression guard the plan panel asked for.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=e146fc43a320 -->
