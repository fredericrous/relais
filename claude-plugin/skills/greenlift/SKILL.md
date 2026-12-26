---
name: greenlift
description: Use proactively, without being asked, for any bounded implementation or inspection task — one objective, a write scope, acceptance a command can verify. greenlift picks the model for it, runs and verifies it in its own worktree (or, in a linked git worktree, in place), escalates and accounts. Works in any repository; one that is not set up yet is set up on the first run, with the person answering.
---

# greenlift

Route a bounded task through greenlift instead of doing it yourself: greenlift
chooses the model and effort for it, runs it in its own worktree (a fork with copy-on-write dependencies) or, when you are in a linked git worktree, in that worktree itself,
verifies it with the repository's checks and reports the outcome. The
person does not have to ask for it, and the parent does not supervise
intermediate turns.

Do not route work that one Edit and one check settle: a single-file docs or
ADR edit, a fmt pass, a one-line fix, a re-verify of a candidate whose checks
passed. A worker run costs more than the change. Make it by hand in the task
worktree, run the check and commit, and say in one line that you did. The
same goes for a small finding of a review (a few lines, low or medium) and
for a `budget_exhausted` candidate that is complete except for fmt: apply it,
run the checks and commit; launch no paid successor.

When the person says to stop using greenlift, that holds for the rest of the
session: no `run`, no `decide`, no `status`, and the work is done by hand,
whatever this skill says. A run already in flight is theirs to cancel or let
finish: ask, as options. Its pending decision is left to them, never recorded
through greenlift. Say once which path each task took.

## The contract comes from you, not from the person

Write the contract from what you already have: the approved plan and the
step being worked on, or the request in front of you. Do not ask the
person for its fields.

- **Repository:** the one the task changes (its task worktree when one
  exists).
- **Objective:** one precise sentence, from the plan step or the request.
- **Write scope:** the paths the plan names, or the files the change
  plainly touches. Keep it as narrow as the work allows.
- **Acceptance:** what a command can verify. The plan's verification
  items that a command can check, and the repository's checks passing.
  Never "looks right" or a worker's own completion message.
- **Decisions:** name `architecture.keys` in the contract when the task
  depends on a decision: that is binding. The worker also sees the
  constraint index and greentopo's relevance ranking, but that is advisory
  and never blocks.
- **Task type:** declare one `task_type` (report, mechanical, pattern,
  review-fix, feature, refactor, ui or infra), the one that fits the work.
- **Verification profile:** `"default"`, unless the repository's
  `greenlift.toml` names another the work calls for.

Ask the person only when there is no task to route at all. A repository
with no `greenlift.toml` is not a reason to ask or to stop: step 3 sets it
up, and the person answers there.

## Steps

1. Work from the repository the task changes — its task worktree when
   one exists. `greenlift` finds `greenlift.toml` upward from the `cwd` you
   pass, so a subdirectory is fine, but a directory outside the
   repository is refused, never guessed.

2. Start the run with the `mcp__greenlift__run` tool: `cwd` set to the
   repository, and `task` set to the contract itself, as an object:

```json
{
  "schema_version": 1,
  "kind": "change",
  "objective": "<one precise sentence>",
  "base_ref": "HEAD",
  "write_scope": ["<paths the change may touch>"],
  "read_hints": ["<entry points>"],
  "acceptance": ["<criterion a command can verify>", "..."],
  "verification_profile": "default",
  "review": "optional"
}
```

   A bare string criterion is settled by the checks alone. To name what
   settles a criterion, declare it as an object. The field is
   `statement`; `criterion`, `text` and `description` are refused:

```json
{"acceptance": [
  "the crate builds",
  {"statement": "a regression test covers the empty input",
   "evidence": {"kind": "test", "authorship": "model_added"}},
  {"statement": "clippy is clean",
   "evidence": {"kind": "check", "name": "<check name in the profile>"}}
]}
```

   Evidence kinds: `check` {`name`}, `test` {`authorship`:
   `pre_existing`|`human_added`|`model_added`, optional `name` of one
   JUnit test}, `llm_review`, `human_sign_off`, `amont_gate` {`gate`},
   `holdout` {`name`}. There is no `report` kind. Optional fields: `id`
   and `mandatory` (default true). A `model_added` test criterion is met
   only when the checks pass AND the patch adds at least one test.

   Use `"kind": "inspect"` with evidence criteria for investigations
   that must not edit files.
   - **An existing candidate.** To verify one, use `"kind": "verify"`
     with `"candidate": {"run": "<run>"}` (and `"index"` for an attempt
     other than the latest): no worker runs, greenlift applies the candidate
     and checks it. To continue one, use `"kind": "change"` with
     `"from_candidate": {"run": "<run>"}`: the tree starts with it
     applied, and a conflict is the worker's to resolve first. Never
     write "apply this patch" or a patch path into an objective: the
     candidate is named by run, never by path.
     A run blocked on a budget or a queue with a candidate, or a
     `needs_review` whose reviewer ran out its queue wait (its text says
     "the candidate is kept" and names `candidate {run, index}`), is
     recovered with `"kind": "verify"` naming that candidate, never with
     a `change` run or `revise`.
   - **A run stopped on `scope_exceeded`.** greenlift already settles a
     test-only or one-small-file overflow itself, so what reaches you is
     yours to judge. Never widen by reflex. Read the out-of-scope paths
     and their diff (the candidate's patch in the run's artifacts
     directory, `candidate-latest.patch` for a single-worker run) against
     the objective, then answer with `mcp__greenlift__decide`:

     - the objective needs those edits: `answer: "revise"`, `widen_scope: true`;
     - the worker strayed, or the contract was wrong: `answer: "revise"`
       with a `successor_contract` you write;
     - the direction is wrong: `reject` or `abandon`.

     Do not approve: greenlift refuses it: a scope violation is
     never to be accepted (SPEC §8). The `note` names the evidence. For a
     revise, greenlift records the successor and the plugin launches it; do
     not start it yourself.

   greenlift validates the contract and saves it
   under `.greenlift/tasks/`; a refusal names the field to fix. Write no
   task file and run no `greenlift plan` yourself. The tool starts the run
   and returns at once. To replay a recorded run, call
   `mcp__greenlift__replay` with `{task, recipe, cwd}` instead.
   - **Never run `greenlift run` in Bash.** It is refused outside the
     plugin, and a run started there would not be seen, attributed or
     stopped by it.
   - The plugin starts each worker, continues it for a repair and stops
     it when the run is cancelled. Never spawn, message or stop greenlift's
     agents yourself: the plugin refuses it.
   - Do not work on the task yourself while the run is going. A worker
     finishing is not the run finishing: greenlift still verifies, and may
     review, repair or escalate.

3. If the outcome says the repository is not set up, set it up with the
   person, then go back to step 2 with the same contract:
   - `blocked (no_policy)`: call `mcp__greenlift__onboard` with the `cwd`.
     It proposes the checks found in the repository, asks the person to
     use them and to allow greenlift to run them, and commits `greenlift.toml`.
   - `blocked (missing_trust_grant)`: call `mcp__greenlift__trust` with the
     `cwd`. It shows the person the exact commands and asks.
   - `blocked (holdout_unconfirmed)`: call `mcp__greenlift__trust_holdouts` with
     the `cwd`. It shows the person each new or changed store holdout and
     asks; an attached one that is not confirmed is skipped, not blocked.
   - Both ask the person themselves, in Claude Code's own dialog. Do not
     ask the same question first, and do not answer it for them.
     In a `--dangerously-skip-permissions` session (permission mode
     `bypassPermissions`) runs are admitted per run and nothing is written:
     the trust and holdout tools answer without asking and grant or confirm
     nothing. Do not retry them and do not try to grant; call
     `mcp__greenlift__run` again. Onboarding still takes "Use these checks"
     itself; a repository with no detected check still asks for one.
   - `ready`: call `mcp__greenlift__run` again.
   - `declined (not_now)`: do the task yourself, without greenlift, and say
     so in one line. Do not route work through greenlift in that repository
     again this session unless the person mentions greenlift.
   - `declined (dismissed)`: ask the person what they want.
   - `not set up (…)`: report the reason it gives (a refused commit, a
     detached HEAD) and what it says to do.
   - **Never edit `machine.toml`, and never run `greenlift trust grant`
     yourself.** A grant is the person's decision; the plugin refuses
     both.

4. Follow it and read the outcome.
   - Wait. The outcome arrives as a message when the run ends, with the
     run id, the stop reason and what changed. Do not end your turn before
     it arrives: a run whose session ends goes with it. Do not poll
     `mcp__greenlift__status` while a run goes, and never call it just to
     learn a run id.
   - Call `mcp__greenlift__status` with `run` only when the person asks for
     progress, or the pane shows the run stalled (phases, decisions, cost
     and outcome, one line per phase). Add `output: true` only after a
     failure whose message does not say why: it returns the failing lines
     first, then the tail. Without `run` it lists a short page of this
     session's runs (10 at most, `offset` for the next page).
     The person can follow the same runs in `/greenlift-status`.
   - Read the outcome: accepted (receipt + patch), needs_decision,
     needs_review, blocked, failed, budget_exhausted or interrupted. The
     artifacts path is on every terminal state. A run refused before it
     started says `Nothing ran` and names why.

5. Answer a run that waits on a decision (needs_decision, needs_review,
   interrupted) and record it with `mcp__greenlift__decide`: approve,
   revise (`successor` names the run that carries the revision),
   review-parts (a `review_over_budget` or `review_unavailable` stop:
   greenlift re-verifies the same candidate and reviews its patch in parts;
   the tool launches the successor), reject, salvaged (`candidate` is the commit that landed it), abandon or
   decided, with a `note` naming the evidence.
   - Answer it yourself when the request or the approved plan already
     answers it. Otherwise ask the person, then record their answer with
     `on_behalf_of_person: true` and their own words, verbatim, as
     `person_quote`.
   - Never run `greenlift decide` in Bash: the tool records who answered
     and proves the call was its own. greenlift refuses what may not be
     answered (an approval with open verification gaps) and says why;
     read that answer, do not route around it.

6. When you later revert or fix a change greenlift accepted, record it with
   `mcp__greenlift__feedback` (`outcome`: reverted, regression or corrected
   with a `magnitude`; `evidence` a sha or note). Never run
   `greenlift feedback` in Bash.

## Rules

- The contract is frozen once the run starts; changing objective, scope,
  acceptance or budget is a new run.
- Acceptance criteria must be executable by the verification profile; a
  worker's completion message is never acceptance.
- If the run needs a decision, make it explicitly — do not let a model
  invent it. A decision is not made until it is recorded with
  `mcp__greenlift__decide`.
- After upgrading greenlift, and before touching a worktree a run works in
  place, read [operating.md](operating.md): the plugin and the coordinator
  are not upgraded with the CLI, and an in-place run writes its result over
  the worktree.

## Done when

- the contract was passed to `mcp__greenlift__run` as an object and greenlift
  accepted it;
- a repository that was not set up was set up through
  `mcp__greenlift__onboard` / `mcp__greenlift__trust`, with the person
  answering, or the person declined and that was reported;
- the run was started with `mcp__greenlift__run` (never `greenlift run` in
  Bash) and reached a terminal state (accepted, needs_decision,
  needs_review, blocked, failed, budget_exhausted or interrupted), and
  that state, not a worker's own summary, was read;
- a `needs_decision`, `needs_review` or `interrupted` outcome was
  answered explicitly, not guessed, and recorded with
  `mcp__greenlift__decide`;
- for `accepted`, the printed artifacts path was checked, not assumed.
