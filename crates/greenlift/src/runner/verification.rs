//! Judging a candidate: verification, settling and acceptance.

use std::collections::BTreeMap;
use std::path::Path;

use super::carry::{carried_reason, CarryPlan, CheckReuse};
use super::setup_gate;
use super::workspace_ops::SetupWithin;
use super::{
    review_record_of, AttemptContext, AttemptLabel, Budget, Candidate, Next, Observation,
    PatchBasis, PendingEvidence, Progress, Reason, RepairFailure, ReviewOutcome, ReviewRequest,
    RunEngine, RunError, RunOutcome, State, Step, Terminal, Verified, VerifyFailure,
};
use greenlift_core::acceptance::Evidence;
use greenlift_core::contract::Kind;
use greenlift_ledger::{EvidenceKind, EvidenceOrigin, IntentReview, VerificationSnapshot};
use greenlift_policy::policy::EffectiveAuthority;
use greenlift_routing::route::Recipe;
use greenlift_verify::verify::{self, amont_gaps, Receipt, VerificationReport};

/// Why a run skipped the profile's commands: the decision's reason and the
/// receipt's note.
pub(super) const CHECKS_NOT_NEEDED: &str = "the profile's checks did not run: the tree is the \
     base's and no criterion reads one";

/// What `candidate_receipt` builds a receipt from.
struct CandidateReceiptInput<'a> {
    attempt: &'a AttemptContext<'a>,
    progress: &'a Progress,
    candidate: &'a Candidate,
    verified: &'a Verified,
    verdict: Option<&'a verify::ReportVerdict>,
    outcome: State,
    review: verify::ReviewRecord,
}

/// The patch a review reads, how it is measured and the files inherited
/// from a predecessor run (carried by the basis).
struct ReviewedPatch {
    path: std::path::PathBuf,
    basis: PatchBasis,
}

impl<'a> RunEngine<'a> {
    /// Checks pass: semantic review where the risk asks for it, then a
    /// receipt bound to this candidate (SPEC §10, §12).
    pub(super) fn accept_candidate(
        &mut self,
        ctx: &AttemptContext<'_>,
        progress: &mut Progress,
        candidate: &Candidate,
        verified: Verified,
        verdict: Option<&verify::ReportVerdict>,
    ) -> Result<Step, RunError> {
        let preflight = ctx.preflight;
        // An inspection has no patch to review: its report review has
        // already run when one was asked for (`judge_inspection`), and
        // nothing, not even a `review-parts` answer, reviews its tree.
        let inspecting = self.config.contract.kind() == Kind::Inspect;
        // A `review-parts` answer asked for this review: the successor
        // reviews in parts whatever the contract's own review says.
        let in_parts = self
            .config
            .ledger
            .intent_of_run(&self.run_id)?
            .is_some_and(|intent| intent.review == Some(IntentReview::Parts));
        let shape = if in_parts {
            ReviewShape::InParts
        } else {
            ReviewShape::Whole
        };
        if (verified.review_required || in_parts) && verdict.is_none() && !inspecting {
            let reviewed = self.patch_for_review(ctx, candidate, shape)?;
            match &reviewed.basis {
                PatchBasis::Base => {}
                PatchBasis::InheritedBase { .. } => self.step(
                    "review_basis",
                    "the full patch against the base is reviewed, inherited changes included"
                        .to_string(),
                ),
                PatchBasis::Predecessor { cleared_by, .. } => self.step(
                    "review_basis",
                    format!(
                        "only the successor's own changes are reviewed; the predecessor's \
                         review {cleared_by} cleared the inherited tree"
                    ),
                ),
            }
            // A patch one reviewer cannot be given to read dispatches no
            // reviewer: the run asks a person (SPEC §10). A review in parts
            // is the answer to that question.
            if let Some(over) = super::review::over_budget(&reviewed.path).filter(|_| !in_parts) {
                let review = verify::ReviewRecord::NotRun(verify::ReviewNotRun::OverBudget {
                    patch_bytes: over.patch_bytes,
                    budget_bytes: over.budget_bytes,
                });
                return self
                    .stop_for_review(
                        &progress.budget,
                        &|engine| {
                            engine.candidate_receipt(CandidateReceiptInput {
                                attempt: ctx,
                                progress,
                                candidate,
                                verified: &verified,
                                verdict,
                                outcome: State::NeedsDecision,
                                review: review.clone(),
                            })
                        },
                        Reason::ReviewOverBudget,
                        Observation::ReviewOverBudget(over),
                    )
                    .map(Step::Ended);
            }
            let request = ReviewRequest {
                manifest: &preflight.manifest,
                authority: &preflight.authority,
                candidate_sha: &candidate.sha,
                candidate_tier: candidate.tier,
                candidate_model: &candidate.model,
                verification_inputs_changed: &verified.verification_inputs_changed,
                patch_path: reviewed.path.clone(),
                routed_by: preflight.decision.routed_by,
                covering: preflight.decision.covering.clone(),
                base_sha: &preflight.base_sha,
                holdouts: &verified.holdouts,
                candidate: Some(self.kept_candidate(preflight, candidate.index, &candidate.sha)),
                basis: reviewed.basis,
            };
            let review = if in_parts {
                self.review_candidate_in_parts(&request, &mut progress.spend)
            } else {
                self.review_candidate(&request, &mut progress.spend)
            };
            match review {
                ReviewOutcome::NoFindings => {}
                ReviewOutcome::Findings(detail) => {
                    // Only a change a worker wrote, reviewed whole, can be
                    // repaired: a `kind: verify` run and a review in parts
                    // have no worker to send findings back to, so their
                    // severities are withheld and the machine stops them.
                    // (Only a change reaches this review; a verify reports the
                    // `change` kind too, so `is_verify` is the test that matters.)
                    let repairable = !in_parts && !self.config.contract.is_verify();
                    let severities = repairable
                        .then(|| super::review::finding_severities(&detail))
                        .flatten();
                    let budget = super::spend::with_recorded_review_repairs(
                        progress.budget,
                        self.config.ledger,
                        &self.run_id,
                    )?;
                    let next = self.decide_with_snapshot(
                        &budget,
                        Observation::ReviewFindings(detail.clone(), severities),
                        &|engine| {
                            engine.candidate_receipt(CandidateReceiptInput {
                                attempt: ctx,
                                progress,
                                candidate,
                                verified: &verified,
                                verdict,
                                outcome: State::NeedsDecision,
                                review: verify::ReviewRecord::Findings {
                                    detail: detail.clone(),
                                    review: Box::new(review_record_of(
                                        engine.config.ledger,
                                        &engine.run_id,
                                    )?),
                                },
                            })
                        },
                    )?;
                    if matches!(next, Next::Attempt { .. }) {
                        progress.review_findings = Some(detail);
                    }
                    return self.proceed(ctx, progress, next);
                }
                ReviewOutcome::Unavailable(detail) => {
                    return self
                        .stop_for_review(
                            &progress.budget,
                            &|engine| {
                                engine.candidate_receipt(CandidateReceiptInput {
                                    attempt: ctx,
                                    progress,
                                    candidate,
                                    verified: &verified,
                                    verdict,
                                    outcome: State::NeedsDecision,
                                    review: engine.unavailable_review_record(&detail)?,
                                })
                            },
                            Reason::ReviewUnavailable,
                            Observation::ReviewUnavailable(detail.clone()),
                        )
                        .map(Step::Ended);
                }
            }
        }

        match self.decide(&progress.budget, Observation::ChecksAndReviewPassed)? {
            Next::Accept => {}
            other => {
                return Err(RunError::Other(format!(
                    "the machine answered {other:?} to a passing candidate"
                )))
            }
        }
        let review = review_record_of(self.config.ledger, &self.run_id)?;
        let receipt = self.candidate_receipt(CandidateReceiptInput {
            attempt: ctx,
            progress,
            candidate,
            verified: &verified,
            verdict,
            outcome: State::Accepted,
            review,
        })?;
        self.seal(
            &receipt,
            Some(candidate.attempt_id),
            Some(ctx.worktree_path),
            &candidate.sha,
        )?;
        Ok(Step::Ended(RunOutcome {
            run_id: self.run_id.clone(),
            terminal: Terminal::Accepted(Box::new(receipt)),
        }))
    }

    /// What the snapshot saved at a review that could not be had says of the
    /// review. A run that reviewed in parts lists every part with its
    /// verdict, the failing one included, so approving it seals a receipt
    /// that shows what was and was not reviewed; any other review is just
    /// unavailable, with its detail.
    fn unavailable_review_record(&self, detail: &str) -> Result<verify::ReviewRecord, RunError> {
        Ok(match review_record_of(self.config.ledger, &self.run_id)? {
            parts @ verify::ReviewRecord::Parts { .. } => parts,
            _ => verify::ReviewRecord::Unavailable {
                detail: detail.to_string(),
            },
        })
    }

    /// The receipt a candidate that passed its checks earns, `outcome` named
    /// by the caller: `accepted` for the run's own acceptance,
    /// `needs_decision` for the snapshot a run keeps when it stops for a
    /// review it could not have.
    fn candidate_receipt(&self, input: CandidateReceiptInput<'_>) -> Result<Receipt, RunError> {
        let CandidateReceiptInput {
            attempt,
            progress,
            candidate,
            verified,
            verdict,
            outcome,
            review,
        } = input;
        let preflight = attempt.preflight;
        let mut notes = verified.notes.clone();
        notes.extend(self.guidance_note(&preflight.manifest));
        let report = VerificationReport {
            notes,
            ..verification_report(
                attempt,
                candidate,
                verified,
                self.base_failures(attempt.baseline),
            )
        };
        let patch_adds_test = self.patch_adds_test(attempt, &candidate.sha)?;
        let (criteria, mandatory_evidence_independence) = self.settle(
            attempt,
            &report,
            &verified.gate_coverage,
            &verified.holdouts,
            patch_adds_test,
            verdict,
        )?;
        Ok(Receipt {
            run_id: self.run_id.as_str().to_string(),
            candidate_sha: candidate.sha.clone(),
            base_sha: preflight.base_sha.clone(),
            contract_hash: preflight.contract_hash.clone(),
            policy_hash: preflight.authority.authority_hash.clone(),
            outcome: outcome.as_str().to_string(),
            verification: report,
            kind: self.config.contract.kind(),
            candidate: preflight
                .candidate
                .as_ref()
                .map(|prepared| prepared.resolved.clone()),
            predecessor: preflight.predecessor.clone(),
            models_used: progress.models_used.clone(),
            attempts: candidate.index,
            cost_completeness: progress.spend.completeness,
            cost: progress.spend.total,
            criteria,
            mandatory_evidence_independence,
            recipe: greenlift_policy::policy::RecipeRecord::of(
                preflight
                    .decision
                    .covering
                    .as_ref()
                    .map(Recipe::covering_identity),
            ),
            verification_profile_hash: preflight.authority.verification_profile.hash(),
            review,
            review_level: Some(preflight.decision.review),
            ladder: verify::LadderRecord::Single(preflight.decision.ladder.rungs().to_vec()),
            efforts_used: self.config.ledger.efforts_used(&self.run_id)?,
            candidates: self.candidates_record(&candidate.sha),
            holdouts: verified.holdouts.clone(),
        })
    }

    /// The patch a reviewer reads, and what it is told of inherited changes.
    ///
    /// A run continued with `from_candidate` has the predecessor's changes
    /// in its tree. The reviewer reads only the successor's own changes
    /// (from the inherited tree) when the ledger holds a review of the
    /// predecessor that found nothing in exactly that tree under the
    /// current rules. A missing, failed or unavailable review, a merge
    /// that changed the inherited tree, or a conflicted merge reviews the
    /// full patch against the base, so an inherited violation in an
    /// unreviewed predecessor still reaches a reviewer. Either way the
    /// reviewer is given the files the predecessor changed. What is
    /// verified and kept is the full patch.
    fn patch_for_review(
        &self,
        attempt: &AttemptContext<'_>,
        candidate: &Candidate,
        shape: ReviewShape,
    ) -> Result<ReviewedPatch, RunError> {
        let whole = || ReviewedPatch {
            path: candidate.latest_patch.clone(),
            basis: PatchBasis::Base,
        };
        let preflight = attempt.preflight;
        let Some(prepared) = preflight.candidate.as_ref() else {
            return Ok(whole());
        };
        if self.config.contract.from_candidate().is_none() {
            return Ok(whole());
        }
        let inherited_files = attempt
            .worktree
            .changed_paths_from(&preflight.base_sha, &prepared.tree)?;
        let inherited = |files: Vec<String>| ReviewedPatch {
            path: candidate.latest_patch.clone(),
            basis: PatchBasis::InheritedBase {
                inherited_files: files,
            },
        };
        // A review in parts reads the full patch against the base: its
        // parts are cut from one patch, and the receipt names their hashes.
        if prepared.conflicts.is_some()
            || inherited_files.is_empty()
            || shape == ReviewShape::InParts
        {
            return Ok(inherited(inherited_files));
        }
        match self.successor_patch(attempt, candidate, prepared) {
            Ok(Some((path, cleared_by))) => Ok(ReviewedPatch {
                path,
                basis: PatchBasis::Predecessor {
                    cleared_by,
                    inherited_files,
                },
            }),
            Ok(None) => Ok(inherited(inherited_files)),
            Err(e) => {
                self.events
                    .emit(greenlift_core::protocol::Event::EnvironmentWarning {
                        what: "review_successor_patch_unavailable".to_string(),
                        detail: format!(
                            "the successor's own patch could not be prepared, so the full patch \
                         against the base is reviewed: {e}"
                        ),
                    });
                Ok(inherited(inherited_files))
            }
        }
    }

    /// The successor's own changes on top of a predecessor tree that a
    /// review already cleared, or `None` when no such review is on record
    /// or the successor changed nothing of its own. Otherwise the path of
    /// the successor's patch and the review dispatch that cleared the tree.
    fn successor_patch(
        &self,
        attempt: &AttemptContext<'_>,
        candidate: &Candidate,
        prepared: &super::types::PreparedCandidate,
    ) -> Result<Option<(std::path::PathBuf, String)>, RunError> {
        let preflight = attempt.preflight;
        let Ok(tree) = greenlift_admission::workspace::tree_of(
            self.config.repo_dir,
            &prepared.resolved.candidate_commit,
        ) else {
            return Ok(None);
        };
        if tree != prepared.tree {
            return Ok(None);
        }
        let Some(cleared_by) = self.config.ledger.review_cleared(
            &greenlift_core::ids::RunId::from_stored(prepared.resolved.source_run.clone()),
            &tree,
            &super::review::rules_sha256(&preflight.manifest.guidance),
        )?
        else {
            return Ok(None);
        };
        let own = greenlift_admission::workspace::derive_patch(
            attempt.worktree_path,
            &prepared.tree,
            &candidate.sha,
        )?;
        if own.trim().is_empty() {
            return Ok(None);
        }
        greenlift_core::storage_full::at(greenlift_core::storage_full::Site::Patch)?;
        let path = self
            .artifacts
            .join(format!("candidate-{}.successor.patch", candidate.index));
        std::fs::write(&path, own.as_bytes())?;
        Ok(Some((path, cleared_by)))
    }

    /// Save the snapshot a receipt would be sealed from, then stop the run
    /// on `observation`: the snapshot is durable before the run waits on a
    /// person, so an approval never has to recompute verification.
    pub(super) fn stop_for_review(
        &mut self,
        budget: &Budget,
        build: &dyn Fn(&Self) -> Result<Receipt, RunError>,
        reason: Reason,
        observation: Observation,
    ) -> Result<RunOutcome, RunError> {
        self.save_review_snapshot(build, reason);
        self.stop(budget, observation)
    }

    /// The snapshot half of a stop for review.
    pub(super) fn save_review_snapshot(
        &mut self,
        build: &dyn Fn(&Self) -> Result<Receipt, RunError>,
        reason: Reason,
    ) {
        // Best effort: the stop is the run's outcome, the snapshot only
        // lets an approval seal a receipt. Building the receipt is inside the
        // same block, so a failure there is a step, never the run's end.
        // Without a snapshot, approve is refused by name (a change) or
        // resolves only (an older run), never invented.
        let saved = build(self).map_err(|e| e.to_string()).and_then(|receipt| {
            self.config
                .ledger
                .save_verification_snapshot(
                    &self.run_id,
                    &VerificationSnapshot {
                        candidate_sha: receipt.candidate_sha.clone(),
                        base_sha: receipt.base_sha.clone(),
                        contract_hash: receipt.contract_hash.clone(),
                        policy_hash: receipt.policy_hash.clone(),
                        stop_reason: reason.as_str().to_string(),
                        receipt: serde_json::to_value(&receipt).expect("a receipt serializes"),
                    },
                )
                .map_err(|e| e.to_string())
        });
        if let Err(e) = saved {
            self.step(
                "verification_snapshot_failed",
                format!("the verification snapshot could not be saved: {e}"),
            );
        }
    }

    /// Settle the contract's criteria against a report, reading the
    /// sign-offs the ledger holds. `verdict` is an inspection's report
    /// review; a change has none. An inspection routed below `review:
    /// required` has no report review either: its report criteria are
    /// met by the report existing (ADR-0013).
    pub(super) fn settle(
        &self,
        ctx: &AttemptContext<'_>,
        report: &VerificationReport,
        gate_coverage: &BTreeMap<String, Result<bool, verify::AttestError>>,
        holdouts: &[verify::HoldoutRun],
        patch_adds_test: verify::PatchAddsTest,
        verdict: Option<&verify::ReportVerdict>,
    ) -> Result<
        (
            Vec<verify::CriterionOutcome>,
            Option<verify::IndependenceSummary>,
        ),
        RunError,
    > {
        let signoffs = self
            .config
            .ledger
            .human_signoffs(&self.run_id)?
            .into_iter()
            .map(|(criterion_id, _actor)| criterion_id)
            .collect();
        let kind = self.config.contract.kind();
        let judgment = if kind == Kind::Inspect && !ctx.preflight.decision.review.is_required() {
            verify::ReportJudgment::Exists
        } else {
            verify::ReportJudgment::from(verdict)
        };
        Ok(verify::settle_acceptance(
            &self.effective_acceptance()?,
            &ctx.preflight.authority.verification_profile,
            report,
            verify::Attestations {
                signoffs: &signoffs,
                gate_coverage,
                holdouts,
            },
            kind,
            patch_adds_test,
            judgment,
        ))
    }

    /// Whether `candidate_sha` adds a test, measured from the run's lower
    /// bound: the merged parent tree under `from_candidate`, else the
    /// base. A verify-only contract and an inspection have no worker patch
    /// to judge. A diff that cannot be read is an error, never a pass.
    pub(super) fn patch_adds_test(
        &self,
        ctx: &AttemptContext<'_>,
        candidate_sha: &str,
    ) -> Result<verify::PatchAddsTest, RunError> {
        if self.config.contract.is_verify() || self.config.contract.kind() == Kind::Inspect {
            return Ok(verify::PatchAddsTest::NotJudged);
        }
        let lower_bound = ctx
            .preflight
            .candidate
            .as_ref()
            .map_or(ctx.preflight.base_sha.as_str(), |prepared| {
                prepared.tree.as_str()
            });
        let patch = greenlift_admission::workspace::derive_patch(
            ctx.worktree_path,
            lower_bound,
            candidate_sha,
        )?;
        Ok(verify::PatchAddsTest::of_patch(&patch))
    }

    /// The gaps a change's declared-test criteria carry because its patch
    /// adds no test; empty when it adds one or none is declared.
    pub(super) fn missing_test_gaps(
        &self,
        ctx: &AttemptContext<'_>,
        candidate_sha: &str,
    ) -> Result<Vec<String>, RunError> {
        let adds = self.patch_adds_test(ctx, candidate_sha)?;
        Ok(verify::missing_test_gaps(
            &self.effective_acceptance()?,
            adds,
        ))
    }

    /// An inspection is judged by its report (SPEC §10): the checks and
    /// their gaps were already read as information. Under `review:
    /// required` one read-only review of the report settles the criteria
    /// no check names; below it no review runs, and the report existing
    /// meets them (ADR-0013). In
    /// order, the first that holds decides: a red check criterion fails
    /// the run, an unmet report criterion is repaired once, a pending
    /// sign-off is a person's, and anything else is accepted.
    pub(super) fn judge_inspection(
        &mut self,
        ctx: &AttemptContext<'_>,
        progress: &mut Progress,
        candidate: &Candidate,
        mut verified: Verified,
    ) -> Result<Step, RunError> {
        let preflight = ctx.preflight;
        let verdict = if preflight.decision.review.is_required() {
            match self.report_verdict(ctx, progress, candidate, &verified)? {
                Ok(verdict) => Some(verdict),
                Err(ended) => return Ok(Step::Ended(ended)),
            }
        } else {
            verified.notes.push(
                "no review was asked for (`review` below `required`): no report review ran, \
                 and the criteria no check names are met by the report existing"
                    .into(),
            );
            None
        };
        let report =
            verification_report(ctx, candidate, &verified, self.base_failures(ctx.baseline));
        let (criteria, _) = self.settle(
            ctx,
            &report,
            &verified.gate_coverage,
            &verified.holdouts,
            verify::PatchAddsTest::NotJudged,
            verdict.as_ref(),
        )?;
        let unmet: Vec<(usize, &verify::CriterionOutcome)> = criteria
            .iter()
            .enumerate()
            .filter(|(_, criterion)| criterion.mandatory && !criterion.met)
            .collect();
        let by_checks: Vec<String> = unmet
            .iter()
            .filter(|(_, criterion)| match criterion.settled_via {
                Some(verify::SettledVia::ProfileChecks | verify::SettledVia::DeclaredEvidence) => {
                    true
                }
                Some(
                    verify::SettledVia::ReportReview
                    | verify::SettledVia::ReportExists
                    | verify::SettledVia::HumanSignOff,
                )
                | None => false,
            })
            .map(|(_, criterion)| {
                format!(
                    "criterion `{}` is not met: {}",
                    criterion.id,
                    unmet_evidence(criterion.evidence.as_ref())
                )
            })
            .collect();
        if !by_checks.is_empty() {
            return self.follow(ctx, progress, Observation::CheckCriteriaUnmet(by_checks));
        }
        // Only a report review leaves a report criterion unmet: one met by
        // the report existing is met.
        let by_report: Vec<String> = unmet
            .iter()
            .filter(|(_, criterion)| {
                criterion.settled_via == Some(verify::SettledVia::ReportReview)
            })
            .map(|(at, criterion)| {
                let why = verdict.as_ref().map_or_else(
                    || "no report review answered".to_string(),
                    |verdict| verdict.of(*at).reason().to_string(),
                );
                format!("[{}] {}: {why}", at + 1, criterion.statement)
            })
            .collect();
        if !by_report.is_empty() {
            progress.last_candidate = Some(candidate.sha.clone());
            progress.last_failures = Some(
                by_report
                    .iter()
                    .cloned()
                    .map(RepairFailure::Check)
                    .collect(),
            );
            return self.follow(ctx, progress, Observation::CriteriaUnmet(by_report));
        }
        if !unmet.is_empty() {
            // What is left is a sign-off no one has recorded: the gaps
            // listed are those alone, never the profile's.
            self.store_pending_receipt(
                ctx,
                progress,
                candidate,
                PendingEvidence {
                    checks: verified.checks,
                    gaps: verified.gaps.clone(),
                    gaps_not_judged: verified.gaps_not_judged,
                    notes: verified.notes,
                    gate_coverage: verified.gate_coverage,
                    holdouts: verified.holdouts,
                    verdict,
                },
            )?;
            return Ok(Step::Ended(self.stop(
                &progress.budget,
                Observation::VerificationGap(verified.gaps),
            )?));
        }
        self.accept_candidate(ctx, progress, candidate, verified, verdict.as_ref())
    }

    /// The report review of an inspection run under `review: required`:
    /// its verdict, or the run ended `needs_decision` with the snapshot
    /// kept when no review could be had.
    fn report_verdict(
        &mut self,
        ctx: &AttemptContext<'_>,
        progress: &mut Progress,
        candidate: &Candidate,
        verified: &Verified,
    ) -> Result<Result<verify::ReportVerdict, RunOutcome>, RunError> {
        let preflight = ctx.preflight;
        let request = ReviewRequest {
            manifest: &preflight.manifest,
            authority: &preflight.authority,
            candidate_sha: &candidate.sha,
            candidate_tier: candidate.tier,
            candidate_model: &candidate.model,
            verification_inputs_changed: &[],
            patch_path: candidate.latest_patch.clone(),
            routed_by: preflight.decision.routed_by,
            covering: preflight.decision.covering.clone(),
            base_sha: &preflight.base_sha,
            holdouts: &verified.holdouts,
            candidate: Some(self.kept_candidate(preflight, candidate.index, &candidate.sha)),
            basis: PatchBasis::Base,
        };
        // Not fatal: without the listing the reviewer works as it did before,
        // and the prompt says so.
        let tree = ctx.worktree.tracked_tree_in(&candidate.sha).ok();
        match self.review_report(
            &request,
            candidate,
            ctx.worktree_path,
            tree.as_ref(),
            &mut progress.spend,
        ) {
            Ok(verdict) => Ok(Ok(verdict)),
            Err(detail) => Ok(Err(self.stop_for_review(
                &progress.budget,
                &|engine| {
                    engine.candidate_receipt(CandidateReceiptInput {
                        attempt: ctx,
                        progress,
                        candidate,
                        verified,
                        verdict: None,
                        outcome: State::NeedsDecision,
                        review: verify::ReviewRecord::Unavailable {
                            detail: detail.clone(),
                        },
                    })
                },
                Reason::ReviewUnavailable,
                Observation::ReviewUnavailable(detail.clone()),
            )?)),
        }
    }

    /// The outcomes of a carrying verification in profile order: the
    /// commands that ran again, then the passes carried from the attempt
    /// that ran them. Each carried pass is announced once, after the last
    /// check that ran has ended, and the decision says what ran and what
    /// did not.
    fn merge_carried(
        &self,
        mut fresh: Vec<verify::CheckOutcome>,
        plan: &CarryPlan<'_>,
    ) -> Vec<verify::CheckOutcome> {
        let carried: Vec<verify::CheckOutcome> = plan
            .outcomes
            .iter()
            .skip(plan.rerun)
            .cloned()
            .map(|outcome| outcome.carried(plan.from))
            .collect();
        for outcome in &carried {
            self.events
                .emit(greenlift_core::protocol::Event::CheckCarried {
                    label: outcome.label.clone(),
                    from: outcome
                        .carried_from
                        .clone()
                        .unwrap_or_else(|| plan.from.to_owned()),
                });
        }
        if let Some(origin) = carried
            .first()
            .and_then(|first| first.carried_from.as_deref())
        {
            let carried_labels: Vec<&str> = carried
                .iter()
                .map(|outcome| outcome.label.as_str())
                .collect();
            let rerun_labels: Vec<&str> =
                fresh.iter().map(|outcome| outcome.label.as_str()).collect();
            self.events.emit(greenlift_core::protocol::Event::Decision {
                what: "checks_carried".to_string(),
                reason: carried_reason(origin, &carried_labels, &rerun_labels),
            });
        }
        fresh.extend(carried);
        fresh
    }

    /// The verification of a candidate nothing needs to run on: no setup,
    /// no command, no worktree, no host slot, and amont is asked nothing.
    /// The only gaps are those the criteria leave by themselves, an
    /// unrecorded sign-off (SPEC §10).
    pub(super) fn verify_nothing(
        &self,
        authority: &EffectiveAuthority,
    ) -> Result<verify::Verified, RunError> {
        let signoffs = self
            .config
            .ledger
            .human_signoffs(&self.run_id)?
            .into_iter()
            .map(|(criterion_id, _actor)| criterion_id)
            .collect();
        let acceptance_gaps = verify::acceptance_gaps(
            &self.effective_acceptance()?,
            &authority.verification_profile,
            &[],
            &signoffs,
            &BTreeMap::new(),
            &[],
        );
        self.events.emit(greenlift_core::protocol::Event::Decision {
            what: "checks_not_needed".to_string(),
            reason: CHECKS_NOT_NEEDED.to_string(),
        });
        Ok(verify::Verified {
            gaps: acceptance_gaps
                .iter()
                .map(verify::AcceptanceGap::message)
                .collect(),
            acceptance_gaps,
            ..Default::default()
        })
    }

    /// Verify the immutable candidate copy: a throwaway worktree at the
    /// candidate SHA, profile commands with logged, hashed evidence, and
    /// amont's inventory when the integration is on.
    pub(crate) fn verify_candidate(
        &self,
        candidate_sha: &str,
        authority: &EffectiveAuthority,
        logs_dir: &Path,
        label: AttemptLabel,
        reuse: CheckReuse<'_>,
        resolved_holdouts: &[greenlift_admission::holdout::ResolvedHoldout],
    ) -> Result<verify::Verified, VerifyFailure> {
        // amont's effective inventory (SPEC §10): consulted whenever the
        // integration is on, for the bypasses and downgrades it declares
        // and for the gaps among the checks this profile requires.
        let amont_on = self
            .config
            .repo_policy
            .integrations
            .amont
            .as_ref()
            .is_some_and(|dependency| {
                dependency.mode() != greenlift_policy::policy::DependencyMode::Off
            })
            && greenlift_policy::tooling::integration_available("amont");
        // Every distinct gate a declared criterion names as its
        // evidence: asked through `amont attest covered`, on the
        // candidate's own tree, whenever there is at least one (SPEC
        // §10, §18).
        let acceptance = self.effective_acceptance().map_err(|e| e.to_string())?;
        let gate_names = verify::amont_gate_names(&acceptance);
        // The inventory is read INSIDE the immutable copy the receipt
        // binds to, never in the user's checkout — a hook the candidate
        // adds or removes must be seen as the candidate has it, and the
        // checkout can change under the run (audit V11). Gate coverage is
        // asked the same way, against the same tree, for the same
        // reason. So the throwaway worktree is created whenever the
        // checks, the inventory or a named gate needs it.
        let needs_tree = match reuse {
            CheckReuse::Base(_) => amont_on || !gate_names.is_empty(),
            // A carry still reads the set-up tree: amont's inventory, stamp
            // and gate answers, and the holdouts, are about this candidate's
            // own tree, whatever the commands there did or did not run.
            CheckReuse::None | CheckReuse::Carry(_) => true,
        };
        let mut holder = match needs_tree {
            false => None,
            true => {
                let verify_path = self
                    .verify_dir
                    .join(format!("verify-{}", label.worktree_suffix()));
                Some(
                    verify::verification_worktree(
                        self.config.git,
                        self.config.repo_dir,
                        candidate_sha,
                        &verify_path,
                    )
                    .map_err(VerifyFailure::from)?,
                )
            }
        };
        let mut setup_gap: Option<String> = None;
        let mut setup_cut = false;
        let checks = match (&reuse, holder.as_ref()) {
            // The candidate is the base tree: the baseline's outcomes are
            // its outcomes, by identity — and the base's setup already
            // proved the setup, so it is not spent again either.
            (CheckReuse::Base(outcomes), _) => outcomes
                .iter()
                .cloned()
                .map(verify::CheckOutcome::reused)
                .collect(),
            (CheckReuse::None | CheckReuse::Carry(_), Some(holder)) => {
                let setup = self
                    .while_watching_cancel(|cancel| {
                        self.setup_tree(
                            holder.path(),
                            self.task_tree()
                                .as_deref()
                                .map(|path| setup_gate::SeedSource {
                                    path,
                                    wait: setup_gate::SeedWait::WritersEnded,
                                }),
                            &authority.verification_profile,
                            logs_dir,
                            &label.log_prefix(),
                            SetupWithin {
                                cancel,
                                budgets: &self.budgets,
                            },
                        )
                    })
                    .map_err(VerifyFailure::from)?;
                self.record_logs(None, EvidenceKind::SetupLog, &setup)
                    .and_then(|()| {
                        self.record_check_timings(&format!("{}-setup", label.log_prefix()), &setup)
                    })
                    .map_err(|e| {
                        VerifyFailure::Unavailable(format!(
                            "the ledger refused a setup-log or setup-timing row: {e}"
                        ))
                    })?;
                match verify::setup_failure(&setup) {
                    // A setup that did not complete at the candidate is a
                    // gap, not a failure: no check ran, so nothing was
                    // tested, and no stronger model installs
                    // dependencies (SPEC §10). If the candidate changed
                    // the lockfile, that is reported on its own. A step the
                    // run's budget cut is still that gap (the integration
                    // path stops on it), and the attempt path reads
                    // `setup_cut_by_budget` first to end on the budget with
                    // the candidate kept.
                    Some(failed) => {
                        setup_cut = failed.ended.recorded()
                            == Some(greenlift_core::procs::Ended::TimedOut)
                            && self.budgets.exhausted().is_some();
                        self.events.emit(greenlift_core::protocol::Event::Decision {
                            what: "verification_setup_gap".to_string(),
                            reason: format!(
                                "setup step {} did not complete ({})",
                                failed.label,
                                failed.ended.describe()
                            ),
                        });
                        setup_gap = Some(format!(
                            "verification setup did not complete: {} ({}); the profile's \
                             commands did not run — see {}",
                            failed.label,
                            failed.ended.describe(),
                            failed.log_path
                        ));
                        Vec::new()
                    }
                    None => {
                        let rerun = match &reuse {
                            CheckReuse::Carry(plan) => plan.rerun,
                            CheckReuse::None | CheckReuse::Base(_) => usize::MAX,
                        };
                        let commands = authority
                            .verification_profile
                            .commands
                            .iter()
                            .enumerate()
                            .take(rerun);
                        let fresh = self
                            .while_watching_cancel(|cancel| {
                                verify::run_indexed_within(
                                    holder.path(),
                                    commands,
                                    logs_dir,
                                    &label.log_prefix(),
                                    &self.events,
                                    cancel,
                                    &self.heavy(),
                                )
                            })
                            .map_err(VerifyFailure::from)?;
                        match &reuse {
                            CheckReuse::Carry(plan) => self.merge_carried(fresh, plan),
                            CheckReuse::None | CheckReuse::Base(_) => fresh,
                        }
                    }
                }
            }
            (CheckReuse::None | CheckReuse::Carry(_), None) => {
                return Err(VerifyFailure::Unavailable(
                    "a candidate to verify but no worktree to verify it in".to_string(),
                ))
            }
        };
        if setup_gap.is_some() {
            if let Some(holder) = holder.as_mut() {
                if let Err(e) = holder.release() {
                    eprintln!("greenlift: {e}");
                }
            }
            return Ok(verify::Verified {
                gaps: setup_gap.into_iter().collect(),
                setup_cut_by_budget: setup_cut,
                ..Default::default()
            });
        }
        // A check log the ledger cannot point at is a check nobody can
        // audit, and acceptance rests on these (X5).
        for check in &checks {
            self.config
                .ledger
                .record_evidence(
                    &self.run_id,
                    None,
                    EvidenceKind::CheckLog,
                    Path::new(&check.log_path),
                    Some(&check.log_sha256),
                )
                .map_err(|e| format!("the ledger refused a check-log evidence row: {e}"))?;
            // A reused baseline outcome's report was already recorded when
            // the baseline ran, and a carried one's when the attempt that
            // ran it did; recording either again would add an identical
            // row the ledger has no constraint against.
            if !matches!(reuse, CheckReuse::Base(_)) && check.carried_from.is_none() {
                self.record_junit_report(check)
                    .map_err(|e| format!("the ledger refused a junit-report evidence row: {e}"))?;
            }
        }
        self.record_check_timings(&label.log_prefix(), &checks)
            .map_err(|e| format!("the ledger refused a check-timing row: {e}"))?;
        let inventory = match (amont_on, holder.as_ref()) {
            (true, Some(holder)) => self.config.hooks.list(holder.path(), verify::Stage::Local),
            _ => Err(verify::InventoryError::NotAsked),
        };
        // A profile that names no checks is not a profile that depends
        // on none: what it depends on is whatever amont is enforcing,
        // so the in-force blocking checks are the default required set
        // (audit B10).
        let required = if authority.verification_profile.amont_checks.is_empty() {
            // No inventory means no default required set to derive; the
            // failure itself is reported by `amont_waiver_gaps` below
            // and by the profile's own named checks when it has any.
            inventory
                .as_ref()
                .map(verify::default_required_checks)
                .unwrap_or_default()
        } else {
            authority.verification_profile.amont_checks.clone()
        };
        let mut gaps = if required.is_empty() {
            Vec::new()
        } else {
            amont_gaps(inventory.as_ref(), &required)
        };
        // A bypass or a downgrade is amont saying a check cannot fail.
        // That is a gap on this candidate unless policy waived it
        // ahead of the run — acceptance must not depend on a check that
        // was not enforcing (SPEC §10, audit B10).
        gaps.extend(verify::amont_waiver_gaps(
            inventory.as_ref(),
            &authority.verification_profile.amont_waivers,
        ));
        // A profile that runs its gates through `amont run --stamp` relies
        // on amont recording the verdict on this tree, so the person's
        // commit and push skip the suite. A gate amont reports deferred or
        // absent, or no answer at all, is a gap: never a silent pass
        // (decisions programme "one verdict per tree", t03).
        // Only gates whose command passed: a failed one is a failed check,
        // repaired like any other, not a gap (#397).
        let stamp_gates = verify::stamps::gates_to_ask(
            verify::stamps::profile_gates(&authority.verification_profile),
            &checks,
        );
        if let (true, false, Some(holder)) = (amont_on, stamp_gates.is_empty(), holder.as_ref()) {
            let answer = self.config.hooks.stamps(holder.path(), None, &stamp_gates);
            gaps.extend(verify::stamps::stamp_gaps(
                &stamp_gates,
                &answer,
                &verify::stamps::warn_passed_ids(&checks),
            ));
        }
        // amont was asked and would not answer, and the profile names no
        // check for `amont_gaps` to hang the reason on. Reported anyway:
        // a run must never read "no inventory" as "nothing to enforce"
        // (SPEC §10).
        if let Err(e) = &inventory {
            if required.is_empty() && !matches!(e, verify::InventoryError::NotAsked) {
                gaps.push(format!("amont inventory: {e}"));
            }
        }
        // A mandatory criterion whose named check produced no evidence
        // is a gap here too — the same mechanism that already refuses a
        // gap, not a second acceptance path (SPEC §10). A human sign-off
        // this run already carries (recorded by an earlier `greenlift
        // decide --answer approve --criterion <id>`) is not a gap either.
        let signoffs = self
            .config
            .ledger
            .human_signoffs(&self.run_id)
            .map_err(|e| format!("the ledger refused to read this run's sign-offs: {e}"))?
            .into_iter()
            .map(|(criterion_id, _actor)| criterion_id)
            .collect();
        // amont's answer about every gate a declared criterion names,
        // asked once per gate against the candidate's own tree. `None`
        // holder with gates named means the checks were reused from the
        // baseline and no worktree was made for this candidate: greenlift
        // still asked nothing about THIS tree, so that is a gap naming
        // why, never a silent pass.
        let gate_coverage: BTreeMap<String, Result<bool, verify::AttestError>> =
            if gate_names.is_empty() {
                BTreeMap::new()
            } else {
                match holder.as_ref() {
                    Some(holder) => {
                        verify::amont_gate_coverage(&gate_names, self.config.attest, holder.path())
                    }
                    None => gate_names
                        .iter()
                        .cloned()
                        .map(|gate| {
                            (
                                gate,
                                Err(verify::AttestError::NotRun {
                                    detail: "no verification worktree was available to ask \
                                             amont about this candidate's tree"
                                        .to_string(),
                                }),
                            )
                        })
                        .collect(),
                }
            };
        // A gate amont reports as covered is amont's own verdict about
        // this candidate: recorded as external attestation evidence,
        // against the run and the criterion it answers, so the receipt
        // and `greenlift explain` show what settled it and where it came
        // from (SPEC §10, §12).
        for entry in &acceptance {
            if let Some(greenlift_core::acceptance::Evidence::AmontGate { gate }) = entry.evidence()
            {
                if matches!(gate_coverage.get(gate), Some(Ok(true))) {
                    let criterion_id = entry.id();
                    self.config
                        .ledger
                        .attach_evidence(
                            &self.run_id,
                            Path::new(&format!("amont:attest:{gate}")),
                            None,
                            EvidenceOrigin {
                                tool: Some("amont"),
                                external_id: Some(gate),
                                subject: Some(candidate_sha),
                                criterion_id: Some(&criterion_id),
                            },
                        )
                        .map_err(|e| {
                            format!("the ledger refused an external-attestation evidence row: {e}")
                        })?;
                }
            }
        }
        // Holdouts run in a second copy made now that the profile's
        // commands have finished (ADR-0045). Their logs are not check logs.
        let holdouts = self.run_holdouts(candidate_sha, authority, label, resolved_holdouts)?;
        // An attached holdout skipped just now has left the ledger.
        let acceptance = self.effective_acceptance().map_err(|e| e.to_string())?;
        for entry in &acceptance {
            if let Some(greenlift_core::acceptance::Evidence::Holdout { name }) = entry.evidence() {
                let passed = holdouts
                    .iter()
                    .find(|run| run.name == *name && run.outcome == verify::HoldoutVerdict::Passed);
                if let Some(run) = passed {
                    let criterion_id = entry.id();
                    let external_id = format!("{}@{}", run.name, run.sha);
                    self.config
                        .ledger
                        .attach_evidence(
                            &self.run_id,
                            Path::new(&format!("greenlift-holdout:{external_id}")),
                            None,
                            EvidenceOrigin {
                                tool: Some("greenlift-holdout"),
                                external_id: Some(&external_id),
                                subject: Some(candidate_sha),
                                criterion_id: Some(&criterion_id),
                            },
                        )
                        .map_err(|e| format!("the ledger refused a holdout evidence row: {e}"))?;
                }
            }
        }
        // The profile is green when no check failed and no profile gap
        // stands (the acceptance gaps are added below, apart).
        let profile_green = gaps.is_empty() && checks.iter().all(|check| !check.failed());
        self.record_holdout_outcomes(label, &holdouts, profile_green)?;
        let acceptance_gaps = verify::acceptance_gaps(
            &acceptance,
            &authority.verification_profile,
            &checks,
            &signoffs,
            &gate_coverage,
            &holdouts,
        );
        gaps.extend(acceptance_gaps.iter().map(verify::AcceptanceGap::message));
        // The throwaway worktree has done its work. Releasing it here —
        // rather than leaving it to `Drop` — is what gives the failure
        // somewhere to be reported.
        if let Some(holder) = holder.as_mut() {
            if let Err(e) = holder.release() {
                eprintln!("greenlift: {e}");
            }
        }
        Ok(verify::Verified {
            checks,
            gaps,
            setup_cut_by_budget: false,
            acceptance_gaps,
            amont_bypasses: inventory
                .as_ref()
                .map(|inventory| inventory.bypasses.clone())
                .unwrap_or_default(),
            amont_downgrades: inventory
                .as_ref()
                .map(|inventory| inventory.downgrades.clone())
                .unwrap_or_default(),
            gate_coverage,
            holdouts,
        })
    }
}

/// The report a candidate's checks, gaps and amont findings add up to.
/// `baseline_failures` is the merged view: the baseline's, and what the
/// base checked on demand found (ADR-0013).
pub(super) fn verification_report(
    ctx: &AttemptContext<'_>,
    candidate: &Candidate,
    verified: &Verified,
    baseline_failures: Vec<String>,
) -> VerificationReport {
    let preflight = ctx.preflight;
    let flags = ctx.baseline.flags();
    VerificationReport {
        candidate_sha: candidate.sha.clone(),
        base_sha: preflight.base_sha.clone(),
        contract_hash: preflight.contract_hash.clone(),
        policy_hash: preflight.authority.authority_hash.clone(),
        checks: verified.checks.clone(),
        gaps: verified.gaps.clone(),
        gaps_not_judged: verified.gaps_not_judged.clone(),
        notes: verified.notes.clone(),
        baseline_failures,
        amont_bypasses: verified.amont_bypasses.clone(),
        amont_downgrades: verified.amont_downgrades.clone(),
        verification_inputs_changed: verified.verification_inputs_changed.clone(),
        integration_gaps: preflight.integration_gaps.clone(),
        baseline_cached: flags.cached,
        baseline_cache_refused: ctx.baseline.cache_refused.clone(),
        baseline_proven: flags.proven,
        baseline_deferred: flags.deferred,
    }
}

/// What an unmet criterion that no report can settle names as its
/// evidence, for the run's failure detail.
pub(super) fn unmet_evidence(evidence: Option<&Evidence>) -> String {
    match evidence {
        Some(Evidence::Check { name }) => format!("check `{name}` is not green"),
        Some(Evidence::Test {
            name: Some(test), ..
        }) => format!("test `{test}` did not pass"),
        Some(Evidence::AmontGate { gate }) => format!("amont gate `{gate}` is not covered"),
        Some(Evidence::Holdout { name }) => {
            format!("holdout `{name}` did not pass")
        }
        Some(Evidence::Test { name: None, .. } | Evidence::LlmReview | Evidence::HumanSignOff)
        | None => "its evidence is not met".into(),
    }
}

/// How a review reads the patch it is given.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReviewShape {
    Whole,
    InParts,
}
