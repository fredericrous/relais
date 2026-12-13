+++
status = "done"
approved = "2026-11-10"
+++
# relais checks once and reviews nowhere twice

## Destination

relais keeps acceptance as one interface with two adapters: through
greengate (`amont run --stamp`) when amont is present, so the push gate
reuses that verdict instead of running the checks again, and a plain command
run when it is not. relais's own semantic reviewer runs only when a contract asks for it
(implementation-review covers the rest), and a baseline runs only after a
red candidate, when greengate cannot prove the base. Decided, and running on relais and amont, with check-hours and
review spend per run measured before (t02) and after.

## Notes

- **Origin:** session of 2026-11-10. On amont since 2026-10-10, baselines took
  9.1 h (0 cache hits out of 16) against 3.6 h for every attempt's
  verification combined (`check_timings`); fleet-wide, review is 38% of
  relais's spend (t02). The amont pre-push gate and the
  worktree-task verification loop then check the same tree again, and
  implementation-review (F4b) reviews the diff that relais's reviewer already
  read.
- **The person's choice (2026-11-10):** "Delegate, stay standalone". relais
  stays usable without amont ("useful alone, better together"): its
  acceptance is what sets it apart from a model picker, and a hard
  dependency would make greengate a requirement for trying relais. An
  earlier choice, a hard removal with relais depending on amont, was
  withdrawn the same day.
- **Governing decisions:** resolve before deciding a ticket:
  `harness.tool-boundaries` (decisions ADR-0064: greengate owns gates and
  stamps, greenlift reaches them only through greengate's published
  surface), `routing.task-type-research` (ADR-0006),
  `execution.resource-budgets` (ADR-0010, a baseline budget),
  `work.implementation-review`, `work.verification-loop-before-push`.
- **Prior programme:** decisions `docs/programmes/one-verdict-per-tree`
  decided that relais verifies through amont gates (t01, t03) and skips a
  proven base (t04). This map finds why that is not in effect, and finishes
  it.
- **Neighbouring programme:** relais `docs/programmes/homelab-offload` decides
  where a heavy check runs. Its t14 verdict key must still be the one amont
  writes.
- **In flight on 2026-11-10 (board):** `fix/budget-cut-baseline-and-gate-test`
  (baseline budget) and `feat/local-model-rung` (Qwen first) touch the same
  stages; ask before closing either.
- **Cost:** research runs are read-only, through relais `inspect` or an
  Explore agent. A relais research worker has no shell, so ledger queries
  run in the session.

## Decisions so far

- [What reads relais's baseline, verification and review results today](t01-verdict-consumers.md): stamp-proven base already built; the reviewer is ~2,400 lines plus the inspect report review (inspect's only verification) and the forced review on edited tests; learner unaffected
- [How much check and review time relais spends that a later gate repeats](t02-duplicate-check-cost.md): since 10-10, 21 h of baseline, 23 h of verification, $441 of review (38% of $1,151); every check repeats at push, the review at F4b; exact share unjoined
- [What stops amont's push gate from reusing a relais candidate's verdict](t03-attempt-ends-on-amont.md): only the profiles: amont's runs `make check`, so nothing is stamped; relais's side and the stamp keying already work; split the profile per gate
- [Where review happens once relais's reviewer is removed](t05-review-leaves-relais.md): opt-in: no reviewer by default, `review: required` brings it with the inspect and edited-test guards
- [When relais runs a baseline](t08-when-a-baseline-runs.md): none when greengate proves the base; otherwise only after a red candidate, on the red checks
- [Record relais's two acceptance adapters, the reviewer's removal and the baseline rule](t07-supersede-acceptance.md): ADR-0013 accepted; SPEC and the older ADRs are amended by each build PR
- [Which repositories' relais profiles can split into amont gates](t09-profiles-per-gate.md): the six Rust repositories split cleanly (fmt, clippy, cargo-test) with a few plain leftovers; happier cannot; JS/Go/Python matches unverified

## Built (2026-11-10)

1. **Profiles split per gate** ([t09](t09-profiles-per-gate.md)): greengate#445, greenpiste#238 (amont-agent), adr-lint#57, grh#35, aval#57, fleet-lsp#38.
   - The five repositories besides amont also declare `pre-commit cargo-test` (decisions ADR-0009). Without it, `cargo-test` is a scoped pre-push gate that stamps nothing on a tree with no Rust change, and `amont run --stamp` exits 4.
   - Each push afterwards reused the stamped `cargo-test` verdict.
   - sre-agent and homelab are not split: their gate matches are unverified ([t09](t09-profiles-per-gate.md)).
2. **The reviewer runs only under `review: required`** ([t05](t05-review-leaves-relais.md)), relais#433.
3. **Proof, else lazy** ([t08](t08-when-a-baseline-runs.md)), relais#433.
   - `fix/budget-cut-baseline-and-gate-test` was not in the way: its PR #340 was closed on 10-29.
   - Plan: `docs/plans/2026-11-10-relais-reviews-on-request.md`. Released in v0.53.0.
4. **After-measure:** due 2026-11-18, a week after v0.53.0 is installed. Rerun decisions `docs/programmes/one-verdict-per-tree/t11-measure.py` and t02's queries.
   - It passes if base seconds per run fall below 0.74 × the full-baseline seconds, and review spend falls to the opt-in share.
   - Then the destination is reached.

## Not yet specified

- What the plugin pane and the `decide` flow show once `review_findings` and
  the reviewer's `needs_review` are gone.
- Whether Anthropic's advisor tool replaces the repair and escalation ladder
  for Claude workers, and what stays for local Qwen workers.

## Out of scope

- [What the router learns from once the verdict comes from amont](t04-router-learning-label.md): relais keeps its verdict, from either adapter, so the label does not change
- [What relais's documented interface to amont must specify](t06-amont-interface.md): without amont, relais runs its checks itself; there is no interface for a user to implement
