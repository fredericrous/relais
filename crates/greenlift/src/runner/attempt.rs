//! The attempt loop: dispatch, snapshot, verify and judge each attempt.

use super::carry::{
    decide_carry, profile_fingerprint, Carry, CarryQuery, CheckReuse, LastVerified, Placement,
};
use super::holdouts::split_holdout_gaps;
use super::loop_text;
use super::{
    build_prompt, build_review_repair_prompt, conflict_block, effort_str, fresh_progress,
    spend_limit, split_profile_gaps, unpriced_native_model, verify, workspace, AgentKind,
    AttemptContext, AttemptKind, AttemptLabel, Attempted, BlockCode, Candidate, Ceiling,
    Dispatched, Duration, Ended, EvidenceKind, FloorKind, Instant, LaunchSpec, Limit,
    ManagedDispatch, Next, Observation, PathBuf, PendingEvidence, Phase, Progress, Reason,
    RepairFailure, RunEngine, RunError, RunOutcome, Snapshot, State, Step, Terminal, UsageEvent,
    Verified, VerifyFailure, WorkspaceError,
};
use greenlift_policy::backend::{LoopedWorker, Repeated};

impl<'a> RunEngine<'a> {
    /// The bounded sequence of attempts the runner — not a model — owns
    /// (SPEC §9): ceilings first, then one dispatch, its candidate, and
    /// the machine's verdict on it.
    pub(super) fn attempt_loop(
        &mut self,
        ctx: &AttemptContext<'_>,
    ) -> Result<RunOutcome, RunError> {
        let mut progress = fresh_progress(ctx.preflight);

        loop {
            if let Some(outcome) = self.end_if_cancelled()? {
                return Ok(outcome);
            }
            if let Some(outcome) = self.ceiling_reached(ctx, &progress)? {
                return Ok(outcome);
            }
            let mut dispatched = match self.dispatch_attempt(ctx, &mut progress)? {
                Phase::Ended(outcome) => return Ok(outcome),
                Phase::Ready(dispatched) => dispatched,
            };
            // A lost worker wins over a loop: its tree is fenced and goes
            // through the snapshot, which reports it.
            let judged = match (
                &dispatched.result.lost_worker,
                dispatched.result.looped.take(),
            ) {
                (None, Some(looped)) => {
                    self.end_looped_attempt(ctx, &mut progress, dispatched, looped)?
                }
                (Some(_), _) | (None, None) => {
                    match self.snapshot_attempt(ctx, &progress, dispatched)? {
                        Snapshot::Ended(outcome) => return Ok(outcome),
                        Snapshot::Ready(candidate) => {
                            self.judge_candidate(ctx, &mut progress, candidate)?
                        }
                        Snapshot::Unresolved { attempt_id, paths } => {
                            self.fail_unresolved(ctx, &mut progress, attempt_id, &paths)?
                        }
                    }
                }
            };
            match judged {
                Step::Ended(outcome) => return Ok(outcome),
                // The attempt is booked and judged; only a further dispatch
                // is replaced by the block.
                Step::Again => {
                    if let Some(model) = progress.unpriced_model.take() {
                        let machine_toml = greenlift_core::paths::machine_settings_path()
                            .unwrap_or_else(|_| PathBuf::from("machine.toml")); // detail only names the file
                        return self.block(
                            Reason::BlockedPreflight,
                            BlockCode::NativeUnpriced,
                            crate::native_pricing::backstop_detail(&model, &machine_toml),
                        );
                    }
                }
            }
        }
    }

    /// A `kind: verify` run after its tree is built: no worker, no repair
    /// and no escalation. The applied tree is snapshotted as the run's one
    /// attempt and goes through the pipeline a worker's candidate goes
    /// through: scope check, verification, review. A failed check ends the
    /// run `failed`, with the evidence.
    pub(super) fn verify_applied(
        &mut self,
        ctx: &AttemptContext<'_>,
    ) -> Result<RunOutcome, RunError> {
        if let Some(outcome) = self.end_if_cancelled()? {
            return Ok(outcome);
        }
        let mut progress = fresh_progress(ctx.preflight);
        progress.budget.attempts_used = 1;
        let tier = ctx.preflight.decision.tier;
        let attempt_id = self.config.ledger.insert_attempt(
            &self.run_id,
            ctx.preflight.revision_id,
            1,
            tier.as_str(),
            self.attempt_phase(AttemptKind::Initial),
        )?;
        let candidate = match self.snapshot_tree(
            ctx,
            &progress,
            Attempted {
                attempt_id,
                index: 1,
                tier,
                // No model wrote this candidate here: the reviewer, when
                // one is required, is independent of every worker.
                model: "greenlift-verify".to_string(),
            },
            None,
        )? {
            Snapshot::Ended(outcome) => return Ok(outcome),
            Snapshot::Ready(candidate) => candidate,
            // A verify is refused in preflight when the merge conflicts.
            Snapshot::Unresolved { .. } => return Err(RunError::Other(
                "a verify run has an unresolved conflict: it is refused before its tree is built"
                    .into(),
            )),
        };
        match self.judge_candidate(ctx, &mut progress, candidate)? {
            Step::Ended(outcome) => Ok(outcome),
            Step::Again => Err(RunError::Other(
                "a verify run was offered another attempt: it has no worker to repair with".into(),
            )),
        }
    }

    /// An attempt whose worker was stopped for repeating one failing
    /// command has no candidate: verification is skipped, the worktree is
    /// kept, and the machine picks the next rung.
    fn end_looped_attempt(
        &mut self,
        context: &AttemptContext<'_>,
        progress: &mut Progress,
        dispatched: Dispatched,
        looped: LoopedWorker,
    ) -> Result<Step, RunError> {
        let attempt_id = dispatched.attempt_id;
        let held_worktree = context.worktree_path.to_string_lossy().into_owned();
        self.config
            .ledger
            .finish_attempt(attempt_id, State::Failed, Some(&held_worktree), None)?;
        let command = loop_text::redacted_one_line(&looped.command);
        let error_line = match &looped.evidence {
            Repeated::ErrorLine(line) => Some(loop_text::redacted_one_line(line)),
            Repeated::SameOutput => None,
        };
        // The loop replaces the failures of any earlier attempt: the next
        // prompt must not claim a candidate failed checks it never reached.
        progress.last_failures = Some(vec![RepairFailure::Loop {
            command: command.clone(),
            error_line,
            count: looped.count,
        }]);
        let attempt = progress.budget.attempts_used;
        let count = looped.count;
        let shown = loop_text::shown(&command);
        let next = self.decide(
            &progress.budget,
            Observation::WorkerLooped { command, count },
        )?;
        let rung = match &next {
            Next::Attempt { rung, .. } => context
                .preflight
                .decision
                .ladder
                .rung(*rung)
                .map_or_else(|| format!("rung {}", rung.get()), |at| at.model.clone()),
            Next::Accept | Next::Stop(_) => "none (run failed: worker_looped)".to_string(),
        };
        let phrase = match looped.evidence {
            Repeated::ErrorLine(_) => loop_text::failing_phrase(&shown, count),
            Repeated::SameOutput => loop_text::same_output_phrase(&shown, count),
        };
        eprintln!("greenlift: attempt {attempt} stopped: worker {phrase}; next: {rung}");
        self.proceed(context, progress, next)
    }

    /// Budget ceilings are checked BEFORE admitting more work (SPEC §9,
    /// §11). `Some(outcome)` means one was reached and the run ended.
    fn ceiling_reached(
        &mut self,
        context: &AttemptContext<'_>,
        progress: &Progress,
    ) -> Result<Option<RunOutcome>, RunError> {
        if progress.budget.attempts_used >= progress.budget.max_attempts {
            if let (Some(holdout), Some(failures)) = (
                progress.holdout_stop.clone(),
                progress.last_failures.as_deref().map(RepairFailure::texts),
            ) {
                return Ok(Some(self.stop(
                    &progress.budget,
                    Observation::HoldoutsOutOfAttempts { failures, holdout },
                )?));
            }
            return Ok(Some(
                self.stop(
                    &progress.budget,
                    Observation::LimitReached(Limit::Attempts {
                        max: progress.budget.max_attempts,
                        last_failures: progress
                            .last_failures
                            .as_deref()
                            .map(RepairFailure::texts)
                            .unwrap_or_default(),
                    }),
                )?,
            ));
        }
        // A repair or escalation is owed its wall-time floor, paid from
        // the total: the work budget alone no longer stops it, but the
        // wait budgets and the total still do.
        let exhausted = if let Some((floor_kind, floor)) =
            wall_floor(&context.preflight.authority, progress.kind)
        {
            let total_left = self.budgets.total_remaining();
            if total_left < floor {
                let kept = progress.last_candidate.as_deref().map(|sha| {
                    self.kept_candidate(context.preflight, progress.budget.attempts_used, sha)
                });
                return Ok(Some(self.end_on_repair_floor(
                    Limit::RepairFloor {
                        kind: floor_kind,
                        floor_s: floor.as_secs(),
                        total_left_s: total_left.as_secs(),
                    },
                    &progress.budget,
                    kept.as_ref(),
                )?));
            }
            self.budgets.exhausted_except_work()
        } else {
            self.budgets.exhausted()
        };
        if let Some(exhausted) = exhausted {
            return Ok(Some(self.end_on_exhausted(
                exhausted,
                &progress.budget,
                None,
            )?));
        }
        if let Some(ceiling) = self.config.machine.spending.per_run_micros {
            if progress.spend.total >= ceiling {
                return Ok(Some(self.stop(
                    &progress.budget,
                    Observation::LimitReached(spend_limit(
                        progress.spend.total,
                        ceiling,
                        Ceiling::PerRun,
                    )),
                )?));
            }
        }
        // The machine's day, not this run's (SPEC §11: stop admitting
        // work once the dollar control is exhausted). Every settled
        // attempt of this run is already a usage row, so the day's
        // recorded spend includes it — adding the run's own total
        // again would count it twice.
        if let Some(ceiling) = self.config.machine.spending.per_day_micros {
            let today = self.spent_today(self.config.ledger)?;
            if today >= ceiling {
                return Ok(Some(self.stop(
                    &progress.budget,
                    Observation::LimitReached(spend_limit(today, ceiling, Ceiling::PerDay)),
                )?));
            }
        }
        Ok(None)
    }

    /// One attempt: its ledger row, its prompt, its managed dispatch and
    /// the accounting that follows — usage, cost and the model the
    /// harness actually ran (SPEC §6, §11, §12).
    fn dispatch_attempt(
        &mut self,
        ctx: &AttemptContext<'_>,
        progress: &mut Progress,
    ) -> Result<Phase<Dispatched>, RunError> {
        let ledger = self.config.ledger;
        let authority = &ctx.preflight.authority;
        progress.budget.attempts_used += 1;
        progress.holdout_stop = None;
        let index = progress.budget.attempts_used;
        let rung_index = progress.budget.rung;
        let rung = ctx
            .preflight
            .decision
            .ladder
            .rung(rung_index)
            .ok_or_else(|| {
                RunError::Other(format!(
                    "internal error: the ladder has no rung {} for attempt {index}",
                    rung_index.get()
                ))
            })?;
        let tier = rung.tier;
        let kind = progress.kind;
        let attempt_id = ledger.insert_attempt(
            &self.run_id,
            ctx.preflight.revision_id,
            index as i64,
            tier.as_str(),
            self.attempt_phase(kind),
        )?;

        // The ladder's rung at the index the machine named, exactly as
        // `route()` resolved and validated it: tier, model and effort.
        let model_profile = rung.profile();
        // Findings are quoted once, to the repair they caused.
        let (mut prompt, code_rules_gap) = match progress.review_findings.take() {
            Some(findings) => build_review_repair_prompt(
                self.config.contract,
                &ctx.preflight.manifest,
                authority.verification_profile.commands.len(),
                &findings,
            ),
            None => build_prompt(
                self.config.contract,
                &ctx.preflight.manifest,
                authority.verification_profile.commands.len(),
                progress.last_failures.as_deref(),
                kind,
            ),
        };
        if let Some(gap) = &code_rules_gap {
            self.emit_guidance_gap(gap);
        }
        // The run's record of the code rules the worker got as one line
        // each (ADR-0096): the ids the budget kept, as the prompt shows them.
        let indexed = super::prompt::indexed_ids(&ctx.preflight.manifest.guidance);
        let indexed: Vec<&str> = indexed.iter().map(String::as_str).collect();
        self.emit_index_lines(super::prompt::IndexedFor::Worker, &indexed);
        // Like `reviewer_gap`, this gap lives outside the manifest: the
        // manifest is built before the prompt, so the receipt reads it from here.
        self.worker_code_rules_gap = code_rules_gap;
        // A continued candidate that conflicted: what is still open is the
        // worker's first job (plan A4). A path it already resolved is not
        // listed again.
        let conflicted = ctx.preflight.conflicted_paths();
        let open = ctx
            .worktree
            .unresolved_conflicts(conflicted)
            .unwrap_or_else(|_| conflicted.to_vec());
        prompt.push_str(&conflict_block(&open));

        // Dispatch intent is persisted BEFORE the process exists
        // (SPEC §12), keyed so retries cannot duplicate agents.
        let dispatch_id = self.config.ids.dispatch_id()?;
        // The whole resolved ladder rides on the run's first worker
        // dispatch, so the intent alone says what every later rung was.
        let ladder = (index == 1).then_some(&ctx.preflight.decision.ladder);
        ledger.record_dispatch_intent(
            &dispatch_id,
            &self.run_id,
            Some(attempt_id),
            &serde_json::json!({
                "model": model_profile.id,
                "effort": model_profile.effort,
                "harness": self.harness,
                "tier": tier.as_str(),
                "rung": rung_index,
                "ladder": ladder,
                "kind": kind.as_str(),
                "prompt_bytes": prompt.len(),
                "recipe_id": ctx.preflight.decision.covering.as_ref().map(|r| &r.recipe_id),
                "recipe_name": ctx.preflight.decision.covering.as_ref().map(|r| &r.name),
                "recipe_revision": ctx.preflight.decision.covering.as_ref().map(|r| r.revision),
                "task_type_draw": ctx.preflight.decision.type_draw,
            }),
            0,
            ctx.preflight.decision.routed_by,
        )?;
        // The row says what the coordinator is told (`NativeRun`) from the
        // moment it exists, so the two never disagree during the wait, and
        // a launch that fails before any agent binds keeps the right kind.
        self.record_native_row(&dispatch_id, None)?;
        ledger.record_features(
            &dispatch_id,
            &serde_json::json!({
                "attempt_index": index,
                "tier": tier.as_str(),
                "model": model_profile.id,
                "kind": kind.as_str(),
            }),
        )?;

        // Every worker dispatch is a transition into `running`, whatever
        // kind of attempt it is (SPEC §9): the chain used to skip
        // straight from `prepared` to `verifying`, so a run ten minutes
        // into its first attempt still read as not yet started.
        // A repair or escalation starts with at least its floor: the work
        // budget is extended by the shortfall, and the extension is recorded.
        let floor = wall_floor(authority, kind);
        let floor_wall = floor.map_or(Duration::ZERO, |(_, wall)| wall);
        let shortfall = floor_wall.saturating_sub(self.budgets.work_remaining());
        let mut dispatched_detail = serde_json::json!({
            "dispatch_id": dispatch_id.as_str(),
            "attempt_index": index,
            "tier": tier.as_str(),
            "kind": kind.as_str(),
        });
        if let Some((floor_kind, _)) = floor.filter(|_| !shortfall.is_zero()) {
            self.budgets.extend_work(shortfall);
            let extended_s =
                u64::try_from(shortfall.as_millis().div_ceil(1000)).unwrap_or(u64::MAX);
            let key = floor_kind.key();
            dispatched_detail["work_extended_s"] = serde_json::json!(extended_s);
            dispatched_detail["detail"] = serde_json::json!(format!(
                "{} was extended by {extended_s} s to its {} s floor (`[execution] {key}`), \
                 paid from the total budget",
                floor_kind.with_article(),
                floor_wall.as_secs()
            ));
        }
        self.transition(State::Running, Reason::WorkerDispatched, dispatched_detail)?;
        // Re-taken after `transition(&mut self)`: the shared reference the
        // function opened with cannot outlive that mutable call.
        let ledger = self.config.ledger;

        let remaining_wall = self
            .budgets
            .remaining()
            .max(floor_wall.min(self.budgets.total_remaining()))
            .max(Duration::from_secs(1));
        // What this attempt may still spend, not the whole ceiling
        // again: the budget is the run's, not the attempt's.
        // Saturating: a wrapped remainder would read as a budget
        // nothing bounds (P7).
        let remaining_budget = self
            .config
            .machine
            .spending
            .per_run_micros
            .map(|ceiling| ceiling.remaining_after(progress.spend.total).to_micros());
        let spec = LaunchSpec {
            dispatch_id: dispatch_id.as_str().to_string(),
            prompt,
            model: model_profile.id.clone(),
            effort: model_profile.effort.clone(),
            max_turns: None,
            budget_micros: remaining_budget,
            disallowed_tools: authority.disallowed_tools.clone(),
            work_dir: ctx.worktree_path.to_path_buf(),
            wall_timeout: remaining_wall,
            cancel: None,
            agent: AgentKind::Worker,
            loop_guard: authority.loop_guard,
            attempt: index,
        };

        let requested_model = model_profile.id.clone();
        let requested_effort = effort_str(model_profile.effort.as_ref());
        // Around the launch, monotonic: the dispatch's own elapsed time,
        // never derived from the `at` timestamps `record_usage` stamps.
        let dispatch_start = Instant::now();
        let result = match self.managed_launch(ManagedDispatch {
            candidate: None,
            spec,
            attempt: Some(index),
            depth: 0,
            parent: None,
            reserve_micros: remaining_budget.unwrap_or(0),
            budget: &progress.budget,
            write_lease: Some(ctx.worktree_path),
        })? {
            Ok(result) => result,
            Err(outcome) => {
                ledger.finish_dispatch(&dispatch_id, "launch_failed")?;
                ledger.finish_attempt(attempt_id, outcome.state(), None, None)?;
                return Ok(Phase::Ended(outcome));
            }
        };
        let duration_ms = dispatch_start.elapsed().as_millis() as i64;
        ledger.finish_dispatch(&dispatch_id, "completed")?;
        ledger.record_native_dispatch(&dispatch_id, result.session_id.as_deref())?;
        // What the backend says it did differently from what was asked is
        // evidence of the attempt.
        if !result.stderr.is_empty() {
            let note_path = self
                .artifacts
                .join(format!("attempt-{index}-native-note.txt"));
            self.record_artifact(
                Some(attempt_id),
                EvidenceKind::NativeNote,
                &note_path,
                &result.stderr,
            )?;
        }

        // Usage is recorded even when the attempt went nowhere: all
        // recorded cost, failed runs included (SPEC §11).
        let usage = &result.usage;
        let event = UsageEvent {
            event_id: dispatch_id.as_str().to_string(),
            run_id: self.run_id.clone(),
            attempt_id: Some(attempt_id),
            parent_event_id: None,
            model: result.effective_model.clone(),
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_read_tokens: usage.cache_read_tokens,
            cache_write_tokens: usage.cache_write_tokens,
            cost: usage.cost.micros(),
            // An attempt's cost is always tokens times the price table,
            // known or not: an unpriced one is still an estimate that could
            // not be made, never API spend somebody reported.
            cost_kind: self.usage_cost_kind(),
            completeness: usage.cost.completeness(),
            inclusive: usage.cost.inclusive(),
            at: self.config.ledger.now(),
            phase: Some(self.attempt_phase(kind)),
            duration_ms: Some(duration_ms),
            requested_model: Some(requested_model.clone()),
            requested_effort,
            harness: self.harness.clone(),
        };
        self.book_usage(&event, &result)?;
        progress.spend.fold(event.cost, usage.cost.completeness());
        progress.unpriced_model = unpriced_native_model(&result);

        if let Some(model) = &result.effective_model {
            if !progress.models_used.contains(model) {
                progress.models_used.push(model.clone());
            }
        }

        // An unapproved substitution stops further dispatch and
        // invalidates any claim that the requested route was tested
        // (SPEC §6). A harness that named NO model leaves the
        // question open, which is a recorded gap and stops dispatch
        // just the same: the run cannot say the route was tested
        // (audit V3). A substitution `machine.toml` approved in advance
        // is neither: dispatch carries on exactly as a match would — the
        // usage event just recorded above already carries both the
        // requested model and the effective one that ran, so the money
        // is attributed to the model that actually ran and the route's
        // own request is not lost.
        match greenlift_policy::backend::verify_model(
            &requested_model,
            result.effective_model.as_deref(),
            &self.config.machine.routing.approved_substitutions,
        ) {
            greenlift_policy::backend::ModelVerification::Matches => {}
            // Recorded, not waved through. The usage event above already
            // carries both identities, so the money is attributed
            // correctly either way — but that pair is two columns a
            // reader would have to compare deliberately, and nothing in
            // the run's own story would say a substitution happened.
            // This is a same-state transition, the idiom this runner
            // already uses for a fact that changes no state.
            greenlift_policy::backend::ModelVerification::Approved {
                requested,
                effective,
            } => {
                let state = self.state;
                self.transition(
                    state,
                    Reason::ModelSubstitutionApproved,
                    serde_json::json!({
                        "requested": requested,
                        "effective": effective,
                        "dispatch": dispatch_id.as_str(),
                    }),
                )?;
            }
            greenlift_policy::backend::ModelVerification::Substituted {
                requested,
                effective,
            } => {
                return Ok(Phase::Ended(self.stop(
                    &progress.budget,
                    Observation::UnapprovedSubstitution {
                        requested,
                        effective,
                    },
                )?));
            }
            // A dispatch that produced no terminal result — killed by
            // the wall clock, cancelled, crashed — could not have
            // reported a model either. The interruption below is the
            // outcome; calling it an unverified model would hide it.
            greenlift_policy::backend::ModelVerification::Unverified { .. }
                if result.terminal_result_missing() => {}
            greenlift_policy::backend::ModelVerification::Unverified { requested } => {
                return Ok(Phase::Ended(self.block(
                    Reason::UnapprovedSubstitution,
                    BlockCode::ModelUnverified,
                    format!(
                        "the harness reported no effective model, so nothing establishes that \
                         `{requested}` ran; dispatch stops rather than assume it"
                    ),
                )?));
            }
        }
        Ok(Phase::Ready(Dispatched {
            attempt_id,
            index,
            tier,
            model: model_profile.id.clone(),
            result,
        }))
    }

    /// What the worker left behind, turned into a candidate: the
    /// immutable snapshot, its name, its patch and its scope (SPEC §8).
    /// The ways an attempt ends before verification — cancelled,
    /// interrupted, blocked (its changed tree kept as the candidate), a tree
    /// still being written, a scope violation — end the run here.
    fn snapshot_attempt(
        &mut self,
        ctx: &AttemptContext<'_>,
        progress: &Progress,
        dispatched: Dispatched,
    ) -> Result<Snapshot, RunError> {
        let ledger = self.config.ledger;
        let Dispatched {
            attempt_id,
            index,
            tier,
            model,
            result,
        } = dispatched;
        let worktree_path = ctx.worktree_path;
        let held_worktree = worktree_path.to_string_lossy().into_owned();

        // Cancelled through the coordinator: the worktree and
        // evidence stay; nothing else is dispatched (SPEC §23).
        if result.ended == Ended::Cancelled {
            ledger.finish_attempt(attempt_id, State::Cancelled, Some(&held_worktree), None)?;
            return Ok(Snapshot::Ended(self.stop(
                &progress.budget,
                Observation::Cancelled(
                    "the dispatch was cancelled through the coordinator; what the worker wrote \
                     is archived partial work, not a registered candidate"
                        .into(),
                ),
            )?));
        }

        // Missing terminal result = interrupted, not failed (SPEC §9).
        if result.terminal_result_missing() {
            let timed_out = result.ended == Ended::TimedOut;
            let (candidate, note) = if timed_out && result.timed_out_stop.is_some() {
                match self.snapshot_stopped(ctx, attempt_id, index, State::Interrupted)? {
                    StoppedTree::Candidate(sha, note) => (Some(sha), note),
                    StoppedTree::NoCandidate(note) => (None, note),
                }
            } else {
                (None, None)
            };
            let detail = with_note(result.failure_detail.clone().unwrap_or_default(), note);
            if candidate.is_none() {
                ledger.finish_attempt(
                    attempt_id,
                    State::Interrupted,
                    Some(&held_worktree),
                    None,
                )?;
            }
            return Ok(Snapshot::Ended(self.stop(
                &progress.budget,
                Observation::TerminalResultMissing {
                    timed_out,
                    detail,
                    candidate,
                },
            )?));
        }

        // The worker's answer is evidence — for an inspect task it is
        // the whole deliverable (SPEC §4) — recorded before anything
        // is judged about it.
        if let Some(text) = result.result_text.as_deref() {
            let result_path = self.artifacts.join(format!("attempt-{index}-result.txt"));
            self.record_artifact(
                Some(attempt_id),
                EvidenceKind::WorkerResult,
                &result_path,
                text,
            )?;
            if !text.trim().is_empty() {
                self.last_report = Some(result_path);
            }
        }

        // A worker blockage proposal is recorded as evidence and the
        // runner assigns blocked — the environment is never escalated
        // to a stronger model (SPEC §9). The tree it left is kept as the
        // blocked attempt's candidate, as a timed-out worker's is, so a
        // `kind: verify` run can check it once the environment is back.
        let claimed_blockage = result.worker_claims_blockage;
        if claimed_blockage {
            let mut claim = result.result_text.unwrap_or_default();
            let candidate = match self.snapshot_stopped(ctx, attempt_id, index, State::Blocked)? {
                StoppedTree::Candidate(sha, note) => {
                    claim = with_note(claim, note);
                    Some(super::KeptCandidate {
                        run: self.run_id.as_str().to_string(),
                        index,
                        sha,
                    })
                }
                StoppedTree::NoCandidate(note) => {
                    claim = with_note(claim, note);
                    ledger.finish_attempt(attempt_id, State::Blocked, None, None)?;
                    None
                }
            };
            return Ok(Snapshot::Ended(self.stop(
                &progress.budget,
                Observation::WorkerBlockage { claim, candidate },
            )?));
        }

        // Nothing is snapshotted from a tree still being written: the
        // worker's own lease went back when its process ended, so
        // any holder here is a straggler another tab or run owns
        // (SPEC §23).
        if let Some(holder) = self.wait_for_writers(worktree_path)? {
            ledger.finish_attempt(attempt_id, State::Interrupted, Some(&held_worktree), None)?;
            return Ok(Snapshot::Ended(
                self.stop_on_held_lease(worktree_path, &holder)?,
            ));
        }

        self.snapshot_tree(
            ctx,
            progress,
            Attempted {
                attempt_id,
                index,
                tier,
                model,
            },
            result.result_text,
        )
    }

    /// The tree a worker left after its wall time, once its stop is
    /// confirmed, or after it claimed a blockage: published as the attempt's
    /// candidate, ending it `end`, when it differs from its floor and
    /// nothing else holds it. It runs no scope
    /// check, holdout collision or verification: the verify successor does,
    /// from the base. A full disk propagates; a held tree, an unresolved conflict,
    /// an unchanged tree and any other failure end with no candidate, and the
    /// failures say why.
    fn snapshot_stopped(
        &mut self,
        ctx: &AttemptContext<'_>,
        attempt_id: i64,
        index: u32,
        end: State,
    ) -> Result<StoppedTree, RunError> {
        let worktree_path = ctx.worktree_path;
        if let Some(holder) = self.wait_for_writers(worktree_path)? {
            return Ok(StoppedTree::NoCandidate(Some(format!(
                "no candidate: the tree was still held by {holder:?}"
            ))));
        }
        let sha = match ctx.worktree.snapshot_resolved(
            &format!("run {} attempt {index}", self.run_id),
            ctx.preflight.conflicted_paths(),
        ) {
            Ok(sha) => sha,
            Err(WorkspaceError::UnresolvedConflict(paths)) => {
                return Ok(StoppedTree::NoCandidate(Some(format!(
                    "no candidate: an unresolved conflict at snapshot ({})",
                    paths.join(", ")
                ))));
            }
            Err(e) if e.is_storage_full() => return Err(e.into()),
            Err(e) => {
                return Ok(StoppedTree::NoCandidate(Some(format!(
                    "the tree could not be snapshotted ({e})"
                ))));
            }
        };
        let floor = workspace::ScopeFloor::of_run(
            ctx.preflight
                .candidate
                .as_ref()
                .map(|prepared| prepared.tree.as_str()),
            self.config.contract,
        );
        match ctx
            .worktree
            .changed_paths_from(floor.revision(ctx.worktree), &sha)
        {
            Ok(changed) if changed.is_empty() => return Ok(StoppedTree::NoCandidate(None)),
            Ok(_) => {}
            Err(e) if e.is_storage_full() => return Err(e.into()),
            Err(e) => {
                return Ok(StoppedTree::NoCandidate(Some(format!(
                    "the tree could not be compared with its floor ({e})"
                ))));
            }
        }
        match self.publish_snapshot(ctx, attempt_id, index, end, &sha) {
            Ok(_) => Ok(StoppedTree::Candidate(sha, None)),
            Err(e) if e.is_storage_full() => Err(e),
            // The ledger already holds the candidate when only the latest
            // patch could not be written: the detail says so too.
            Err(e) if self.last_snapshot.as_ref() == Some(&(index, sha.clone())) => {
                Ok(StoppedTree::Candidate(
                    sha,
                    Some(format!("candidate-latest.patch could not be written ({e})")),
                ))
            }
            Err(e) => Ok(StoppedTree::NoCandidate(Some(format!(
                "the candidate could not be published ({e})"
            )))),
        }
    }

    /// Names the snapshot, writes its artifact files whole, and only then
    /// publishes it: the attempt's end state, its `candidate_sha` and the
    /// patch evidence in one ledger transaction, and the run's
    /// `last_snapshot`; `candidate-latest.patch` follows. A failure before the
    /// publication leaves nothing selectable. Returns the path of `candidate-latest.patch`.
    fn publish_snapshot(
        &mut self,
        attempt_context: &AttemptContext<'_>,
        attempt_id: i64,
        index: u32,
        end: State,
        sha: &str,
    ) -> Result<PathBuf, RunError> {
        // `commit-tree` leaves a dangling object: the candidate the
        // receipt names, the patch's other side and the worktree's
        // history would all go in the next `git gc`. A ref under
        // `refs/greenlift/candidates/` keeps it reachable without
        // putting a branch in the user's namespace (audit B15).
        // Best effort: a ref that could not be written is not fatal —
        // the object exists and this run verifies it from the object —
        // and the retirement at the run's end names the tree `…/final`
        // itself when no ref holds it, so nothing is lost either way.
        // A full disk is the one failure of it that is not shrugged off:
        // greenlift's own write failing stops the run (SPEC §10).
        let named = greenlift_core::storage_full::at(greenlift_core::storage_full::Site::Ref)
            .map_err(WorkspaceError::Io)
            .and_then(|()| {
                workspace::name_candidate(self.config.repo_dir, self.run_id.as_str(), index, sha)
            });
        if let Err(e) = named {
            if e.is_storage_full() {
                // Before any artifact file: the storage-full handler gives
                // the ref the snapshot could not get from this one.
                self.last_snapshot = Some((index, sha.to_string()));
                return Err(e.into());
            }
        }
        greenlift_core::storage_full::at(greenlift_core::storage_full::Site::Snapshot)?;
        let sha_path = self.artifacts.join(format!("candidate-{index}.sha"));
        write_whole(&sha_path, sha.as_bytes())?;
        let patch_path = self.artifacts.join(format!("candidate-{index}.patch"));
        let partial = patch_path.with_extension("patch.partial");
        let exported = (|| -> Result<Vec<u8>, RunError> {
            attempt_context.worktree.export_patch(sha, &partial)?;
            let patch = std::fs::read(&partial)?;
            // Windows refuses to flush a handle opened read-only.
            std::fs::OpenOptions::new()
                .write(true)
                .open(&partial)?
                .sync_all()?;
            std::fs::rename(&partial, &patch_path)?;
            Ok(patch)
        })();
        let patch = match exported {
            Ok(patch) => patch,
            Err(e) => {
                // Nothing was published: leave no half-made candidate files.
                // A file already gone, or never made, leaves nothing to clean.
                let _ = std::fs::remove_file(&partial); // cleanup only: the error that matters is `e`
                let _ = std::fs::remove_file(&sha_path); // cleanup only: the error that matters is `e`
                return Err(e);
            }
        };
        let held_worktree = attempt_context.worktree_path.to_string_lossy().into_owned();
        self.config
            .ledger
            .publish_candidate(&greenlift_ledger::CandidatePublication {
                run_id: &self.run_id,
                attempt_id,
                state: end,
                worktree: Some(&held_worktree),
                candidate_sha: sha,
                patch_path: &patch_path,
                patch_sha256: &workspace::sha256_file(&patch_path)?,
            })?;
        self.last_snapshot = Some((index, sha.to_string()));
        // The reviewer's prompt names `candidate-latest.patch`, so the
        // copy is part of producing the candidate, not a convenience:
        // a failure here stops the run instead of handing a reviewer a
        // path that is not there (R4). It follows the publication so a
        // failed one leaves the earlier attempt's latest patch in place.
        let latest_patch = self.artifacts.join("candidate-latest.patch");
        write_whole(&latest_patch, &patch)?;
        Ok(latest_patch)
    }

    /// Snapshot the worktree as attempt `index`'s candidate, name it,
    /// export its patch and judge its scope. Shared by a worker's attempt
    /// and a verify run's applied tree: both go through the same
    /// pipeline.
    fn snapshot_tree(
        &mut self,
        attempt_context: &AttemptContext<'_>,
        progress: &Progress,
        attempted: Attempted,
        result_text: Option<String>,
    ) -> Result<Snapshot, RunError> {
        let ledger = self.config.ledger;
        let Attempted {
            attempt_id,
            index,
            tier,
            model,
        } = attempted;
        // The candidate snapshot is recorded outside model control,
        // added files included (SPEC §8).
        let sha = match attempt_context.worktree.snapshot_resolved(
            &format!("run {} attempt {index}", self.run_id),
            attempt_context.preflight.conflicted_paths(),
        ) {
            Ok(sha) => sha,
            Err(WorkspaceError::UnresolvedConflict(paths)) => {
                return Ok(Snapshot::Unresolved { attempt_id, paths });
            }
            Err(e) => {
                ledger.finish_attempt(attempt_id, State::Interrupted, None, None)?;
                return Ok(Snapshot::Ended(
                    self.fail_preflight(BlockCode::SnapshotFailed, e.to_string())?,
                ));
            }
        };
        let latest_patch =
            self.publish_snapshot(attempt_context, attempt_id, index, State::Verifying, &sha)?;

        // Write scope is checked on the actual diff; a violation can
        // never be accepted (SPEC §8, §9).
        // A `from_candidate` run is measured from the merged candidate
        // tree it began from; a verify applies its candidate as its own
        // change, so it stays measured from the base (SPEC §8).
        let floor = workspace::ScopeFloor::of_run(
            attempt_context
                .preflight
                .candidate
                .as_ref()
                .map(|prepared| prepared.tree.as_str()),
            self.config.contract,
        );
        // A holdout's overlay path is the holdout's: a candidate that
        // wrote it ends the run, before any scope answer that could offer
        // to widen to it, and with nothing for a repair prompt to carry.
        let written = match attempt_context
            .worktree
            .changed_paths_from(floor.revision(attempt_context.worktree), &sha)
        {
            Ok(written) => written,
            Err(e) => {
                return Ok(Snapshot::Ended(
                    self.fail_preflight(BlockCode::ScopeCheckFailed, e.to_string())?,
                ));
            }
        };
        if let Some((holdout, overlay)) = greenlift_admission::holdout::overlay_collision(
            &attempt_context.preflight.holdouts,
            &written,
        ) {
            ledger.finish_attempt(attempt_id, State::Failed, None, Some(&sha))?;
            let detail = format!(
                "the candidate wrote `{overlay}`, the overlay path of holdout `{}`; a holdout's \
                 overlay is reserved, so the run ends without a repair",
                holdout.name
            );
            return Ok(Snapshot::Ended(self.finish(
                Reason::HoldoutOverlayCollision,
                serde_json::json!({
                    "holdout": holdout.name,
                    "overlay": overlay,
                    "candidate": sha,
                }),
                Terminal::Failed { detail },
            )?));
        }
        match workspace::check_scope_from(
            attempt_context.worktree,
            &sha,
            self.config.contract,
            floor,
        ) {
            Ok(_) => {}
            Err(WorkspaceError::ScopeViolation(paths)) => {
                ledger.finish_attempt(attempt_id, State::NeedsDecision, None, Some(&sha))?;
                return Ok(Snapshot::Ended(self.stop(
                    &progress.budget,
                    Observation::ScopeViolation(workspace::out_of_scope(
                        self.config.repo_dir,
                        floor.revision(attempt_context.worktree),
                        &sha,
                        paths,
                    )),
                )?));
            }
            Err(e) => {
                return Ok(Snapshot::Ended(
                    self.fail_preflight(BlockCode::ScopeCheckFailed, e.to_string())?,
                ));
            }
        }

        Ok(Snapshot::Ready(Candidate {
            attempt_id,
            index,
            tier,
            model,
            sha,
            latest_patch,
            result_text,
        }))
    }

    /// The attempt left a conflicted path unresolved: it produced no
    /// candidate, so it fails like a red check does (SPEC §9): a repair,
    /// then an escalation, then the attempt ceiling.
    fn fail_unresolved(
        &mut self,
        ctx: &AttemptContext<'_>,
        progress: &mut Progress,
        attempt_id: i64,
        paths: &[String],
    ) -> Result<Step, RunError> {
        self.config
            .ledger
            .finish_attempt(attempt_id, State::Failed, None, None)?;
        let failures = vec![format!("unresolved_conflict: {}", paths.join(", "))];
        let repair_failures: Vec<RepairFailure> =
            failures.iter().cloned().map(RepairFailure::Check).collect();
        let same_failures = progress.last_failures.as_deref() == Some(repair_failures.as_slice());
        progress.last_failures = Some(repair_failures);
        self.follow(
            ctx,
            progress,
            Observation::VerificationFailed {
                failures,
                unchanged_candidate: false,
                same_failures,
                all_preexisting: false,
                holdout_only: None,
            },
        )
    }

    /// Judge one candidate (SPEC §9, §10): what it changes about
    /// verification, whether the worker could act at all, the profile's
    /// checks, and what the machine says about the failures.
    fn judge_candidate(
        &mut self,
        ctx: &AttemptContext<'_>,
        progress: &mut Progress,
        candidate: Candidate,
    ) -> Result<Step, RunError> {
        let ledger = self.config.ledger;
        let authority = &ctx.preflight.authority;
        let worktree_path = ctx.worktree_path;
        progress.holdout_stop = None;
        let held_worktree = worktree_path.to_string_lossy().into_owned();

        // A candidate that changes what verification IS gets neither
        // a silent pass nor one uniform answer (SPEC §9, §10).
        // Editing the profile's own inputs — build manifests,
        // lockfiles, the commands' programs — is "changes protected
        // verification": §9's table sends that to the user as
        // `needs_decision`, because no reviewer can decide on the
        // user's behalf that a loosened build is what was wanted.
        // Editing the TEST TREE is work §10 explicitly invites: it is
        // recorded, and reviewed only under `review: required`
        // (ADR-0013).
        let touched_inputs = verify::classify_with_holdout_inputs(
            &authority.verification_profile,
            &greenlift_admission::holdout::protected_inputs(&ctx.preflight.holdouts),
            &ctx.worktree.changed_paths_in(&candidate.sha)?,
        )?;
        if !touched_inputs.policy.is_empty() {
            let detail = format!(
                "the candidate changes what verification is: {}; these are the profile's own \
                 inputs, so passing its checks would not mean what the policy says it means. \
                 It is not a reviewer's to decide — the candidate and its patch are \
                 preserved",
                touched_inputs.policy.join(", ")
            );
            ledger.finish_attempt(
                candidate.attempt_id,
                State::NeedsDecision,
                Some(&held_worktree),
                Some(&candidate.sha),
            )?;
            return Ok(Step::Ended(self.finish(
                Reason::VerificationInputsChanged,
                serde_json::json!({
                    "paths": touched_inputs.policy,
                    "candidate": candidate.sha,
                }),
                Terminal::NeedsDecision {
                    reason: Reason::VerificationInputsChanged,
                    detail,
                },
            )?));
        }
        let verification_inputs_changed = touched_inputs.tests;
        // Editing the test tree no longer forces a review (ADR-0013): the
        // paths ride on the receipt, and the reviewer's prompt names them
        // when the routed level asks for one.
        let review_required = ctx.preflight.decision.review.is_required();

        // A candidate that carries the base tree has the baseline's
        // results by identity: the commands are not spent again, and
        // the receipt says so.
        let identical = match ctx.worktree.same_tree_as_base(&candidate.sha) {
            Ok(same) => same,
            Err(e) => {
                return Ok(Step::Ended(
                    self.fail_preflight(BlockCode::SnapshotFailed, e.to_string())?,
                ));
            }
        };
        // An unchanged candidate is measured against the attempt before it
        // once there is one: from attempt 2 the previous attempt's work is
        // already in the tree, so comparing to the BASE says every repair
        // worker produced something (R2).
        //
        // An inspection's tree is always unchanged: what it produces is
        // its final message, and only an empty one is nothing.
        let inspecting = self.config.contract.kind() == greenlift_core::contract::Kind::Inspect;
        let unchanged = match progress.last_candidate.as_deref() {
            Some(previous) => previous == candidate.sha,
            None => identical,
        };
        let empty_report = inspecting
            && candidate
                .result_text
                .as_deref()
                .is_none_or(|text| text.trim().is_empty());
        // Verification against an immutable copy of the candidate
        // (SPEC §10). Entering `verifying` is a transition like every
        // other: assigned straight to the field, the ledger never
        // showed the state it then recorded as the next row's origin
        // (R7).
        self.transition(
            State::Verifying,
            Reason::VerificationStarted,
            serde_json::json!({ "candidate": candidate.sha, "attempt": candidate.index }),
        )?;
        let profile = &authority.verification_profile;
        let reuse = if identical {
            self.transition(
                State::Verifying,
                Reason::CandidateIdenticalToBase,
                serde_json::json!({ "candidate": candidate.sha }),
            )?;
            ctx.baseline
                .checks()
                .map_or(CheckReuse::None, CheckReuse::Base)
        } else {
            let placement = if self.inplace.is_some() {
                Placement::InPlace
            } else {
                Placement::Isolated
            };
            match decide_carry(
                progress.last_verified.as_ref(),
                &CarryQuery {
                    candidate_sha: &candidate.sha,
                    placement,
                    profile,
                    inputs_changed: &verification_inputs_changed,
                },
            ) {
                Carry::Plan(plan) => CheckReuse::Carry(plan),
                Carry::Refused(why) => {
                    self.events.emit(greenlift_core::protocol::Event::Decision {
                        what: "checks_not_carried".to_string(),
                        reason: why.reason(),
                    });
                    CheckReuse::None
                }
                Carry::Nothing => CheckReuse::None,
            }
        };
        // An inspection of the base's own tree, with no outcomes to reuse
        // and no criterion that reads one, has nothing a run could change.
        let unread = inspecting
            && identical
            && ctx.baseline.checks().is_none()
            && !verify::any_criterion_reads_a_run(&self.effective_acceptance()?);
        let ran_commands = !unread && !matches!(reuse, CheckReuse::Base(_));

        let verification = if unread {
            Ok(self.verify_nothing(authority)?)
        } else {
            self.verify_candidate(
                &candidate.sha,
                authority,
                &ctx.baseline.logs_dir,
                AttemptLabel::Attempt(candidate.index),
                reuse,
                &ctx.preflight.holdouts,
            )
        };
        let verify::Verified {
            checks,
            mut gaps,
            mut acceptance_gaps,
            amont_bypasses,
            amont_downgrades,
            gate_coverage,
            holdouts,
            setup_cut_by_budget,
        } = match verification {
            Ok(result) => result,
            Err(VerifyFailure::Lease(stop)) => {
                let state = if matches!(stop, verify::LeaseStop::Cancelled) {
                    State::Cancelled
                } else {
                    State::Blocked
                };
                ledger.finish_attempt(
                    candidate.attempt_id,
                    state,
                    Some(&held_worktree),
                    Some(&candidate.sha),
                )?;
                let kept = self.kept_candidate(ctx.preflight, candidate.index, &candidate.sha);
                return Ok(Step::Ended(self.end_on_lease_stop(
                    stop,
                    &progress.budget,
                    Some(&kept),
                )?));
            }
            Err(VerifyFailure::Unavailable(e)) => {
                return Ok(Step::Ended(
                    self.fail_preflight(BlockCode::VerificationUnavailable, e)?,
                ));
            }
            Err(VerifyFailure::HoldoutUnfetchable(e)) => {
                return Ok(Step::Ended(
                    self.fail_preflight(BlockCode::HoldoutUnfetchable, e)?,
                ));
            }
            Err(VerifyFailure::Full(e)) => return Err(e),
        };
        if let Some(outcome) = self.end_if_cancelled()? {
            return Ok(Step::Ended(outcome));
        }
        // What this verification ran, for the next one on this candidate: a
        // setup gap, a lease stop or a cancel ran no commands and leaves
        // nothing to carry.
        if ran_commands && !checks.is_empty() && checks.len() == profile.commands.len() {
            progress.last_verified = Some(LastVerified {
                sha: candidate.sha.clone(),
                phase: AttemptLabel::Attempt(candidate.index).log_prefix(),
                fingerprint: profile_fingerprint(profile),
                inputs_changed: verification_inputs_changed.clone(),
                outcomes: checks.clone(),
            });
        }
        // A setup step the clock cut ran no check: the run ends on the
        // budget with the candidate kept, not as a verification gap.
        if setup_cut_by_budget {
            if let Some(exhausted) = self.budgets.exhausted() {
                ledger.finish_attempt(
                    candidate.attempt_id,
                    State::Blocked,
                    Some(&held_worktree),
                    Some(&candidate.sha),
                )?;
                let kept = self.kept_candidate(ctx.preflight, candidate.index, &candidate.sha);
                return Ok(Step::Ended(self.end_on_exhausted(
                    exhausted,
                    &progress.budget,
                    Some(&kept),
                )?));
            }
        }
        // A check that timed out because a budget ran out under it says
        // nothing about the code: the run ends on the budget (ADR-0010),
        // with the candidate kept, rather than repairing a clock.
        if checks
            .iter()
            .any(|check| matches!(check.ended.recorded(), Some(Ended::TimedOut)))
            || holdouts
                .iter()
                .any(|holdout| holdout.outcome == verify::HoldoutVerdict::TimedOut)
        {
            if let Some(exhausted) = self.budgets.exhausted() {
                ledger.finish_attempt(
                    candidate.attempt_id,
                    State::Blocked,
                    Some(&held_worktree),
                    Some(&candidate.sha),
                )?;
                let kept = self.kept_candidate(ctx.preflight, candidate.index, &candidate.sha);
                return Ok(Step::Ended(self.end_on_exhausted(
                    exhausted,
                    &progress.budget,
                    Some(&kept),
                )?));
            }
        }
        // A failed check that shows a full disk or no memory is evidence
        // for a person: no repair, no escalation, the candidate kept.
        if let Some(exhausted) = self.exhaustion_in(&checks) {
            return Ok(Step::Ended(
                self.end_on_candidate_exhaustion(ctx, &candidate, exhausted)?,
            ));
        }
        // A holdout that failed is a failure the worker may repair, not a
        // gap: what it is told is the criterion and the failing test ids.
        // Only when no other gap stands beside it: a run that stops on a
        // gap names the failed holdout in it.
        let mut holdout_gaps = Vec::new();
        if !inspecting && !self.config.contract.is_verify() {
            let split = split_holdout_gaps(gaps.clone(), acceptance_gaps.clone());
            if split.gaps.is_empty() {
                gaps = split.gaps;
                acceptance_gaps = split.acceptance_gaps;
                holdout_gaps = split.holdout;
            }
        }
        // An inspection judges its report: a gap about the profile's own
        // checks is recorded, not a stop. The acceptance-evidence gaps
        // keep their handling below.
        let mut gaps_not_judged = Vec::new();
        if inspecting {
            (gaps, gaps_not_judged) = split_profile_gaps(gaps, &acceptance_gaps);
        }
        let sign_off_only = !acceptance_gaps.is_empty()
            && acceptance_gaps.len() == gaps.len()
            && acceptance_gaps
                .iter()
                .all(|gap| gap.missing == verify::MissingEvidence::SignOffUnrecorded);
        // An inspection with only sign-offs open is judged first: its
        // report may still be unmet, which a person's answer cannot fix.
        let judged_first = inspecting && sign_off_only;
        if !gaps.is_empty() && !judged_first {
            // Every other gap here is either unfixable from `greenlift
            // decide` (a missing/undefined check) or already a second
            // problem alongside one; a human-sign-off gap is the one
            // kind a person's OWN later answer can clear (SPEC §10). When
            // that is the only kind present, the checks, tests and review
            // this attempt already ran are worth keeping: store the
            // receipt they would have produced now, `needs_decision`,
            // rather than losing that work and making the eventual
            // approval re-derive it from nothing.
            if sign_off_only {
                self.store_pending_receipt(
                    ctx,
                    progress,
                    &candidate,
                    PendingEvidence {
                        checks: checks.clone(),
                        gaps: gaps.clone(),
                        gaps_not_judged: gaps_not_judged.clone(),
                        notes: Vec::new(),
                        gate_coverage: gate_coverage.clone(),
                        holdouts: holdouts.clone(),
                        verdict: None,
                    },
                )?;
            }
            return Ok(Step::Ended(
                self.stop(&progress.budget, Observation::VerificationGap(gaps))?,
            ));
        }
        // Proof, else lazy (ADR-0013): a base that was neither cached nor
        // proven is checked now, on this candidate's red checks only. A
        // candidate carrying the base tree is the base: its own red checks
        // are the base's failures, and nothing runs again. A `kind: verify`
        // change fails on any red check whatever the base says, so the
        // base is not run for it.
        let red: Vec<String> = checks
            .iter()
            .filter(|check| check.failed())
            .map(|check| check.label.clone())
            .collect();
        let base_decides = inspecting || !self.config.contract.is_verify();
        if ctx.baseline.is_deferred() && !red.is_empty() && base_decides {
            if identical {
                self.base_is_candidate(&checks);
            } else if let Some(outcome) =
                self.base_on_demand(ctx, &candidate, &red, &progress.budget)?
            {
                return Ok(Step::Ended(outcome));
            }
        }
        let base_failures = self.base_failures(ctx.baseline);
        // An inspection changes nothing, so a check already failing at
        // the base is not its to repair (SPEC §10).
        //
        // An inspection whose tree is the base's cannot repair a check that
        // ended with no verdict (a timeout, a kill): it is not in the base's
        // failures either, yet nothing the worker does changes the tree it
        // ran on. The report stands, and the red check rides on the receipt.
        // A check that exited non-zero is still a new failure against a
        // green base.
        let mut failures: Vec<String> = if inspecting {
            verify::new_failure_labels(&checks, &base_failures)
                .into_iter()
                .filter(|label| {
                    !identical
                        || checks.iter().any(|check| {
                            check.label == *label
                                && matches!(
                                    check.ended.recorded(),
                                    Some(greenlift_core::procs::Ended::Exited(_))
                                )
                        })
                })
                .collect()
        } else {
            red
        };
        let check_count = failures.len();
        let acceptance = self.effective_acceptance()?;
        let holdout_failures = self.holdout_failures(&holdout_gaps)?;
        failures.extend(holdout_failures.iter().cloned());
        // An inspection's deliverable is its report: an empty one is a
        // failure the worker may repair once, as an empty candidate is
        // for a change.
        if empty_report {
            failures.push("empty_report".into());
        }
        // A change task whose candidate changes nothing has not met
        // its objective, whatever the baseline says: a behavioural
        // failure the worker can repair, never an acceptance.
        if identical
            && self.config.contract.kind() == greenlift_core::contract::Kind::Change
            && !self.config.contract.is_verify()
        {
            failures.push("empty_candidate".into());
        }

        if !failures.is_empty() && self.config.contract.is_verify() {
            // No repair and no escalation: the candidate was verified and
            // it failed.
            let detail = format!(
                "the verified candidate fails: {}; no worker was dispatched and nothing was \
                 repaired",
                failures.join(", ")
            );
            return Ok(Step::Ended(self.finish(
                Reason::BehavioralFailure,
                serde_json::json!({ "failures": failures, "candidate": candidate.sha }),
                Terminal::Failed { detail },
            )?));
        }
        if !failures.is_empty() {
            let holdout_range = check_count..check_count + holdout_failures.len();
            let repair_failures: Vec<RepairFailure> = failures
                .iter()
                .enumerate()
                .map(|(at, failure)| {
                    if holdout_range.contains(&at) {
                        RepairFailure::Holdout(failure.clone())
                    } else {
                        RepairFailure::Check(failure.clone())
                    }
                })
                .collect();
            let same_failures =
                progress.last_failures.as_deref() == Some(repair_failures.as_slice());
            progress.last_candidate = Some(candidate.sha.clone());
            let all_preexisting = failures.iter().all(|label| base_failures.contains(label));
            progress.last_failures = Some(repair_failures);
            // Plan C1: complete JUnit on both sides says every failing
            // test already fails at the base and nothing targets it. A
            // cached base keeps no failing checks, so it never applies.
            let holdout_only =
                if !holdout_failures.is_empty() && failures.len() == holdout_failures.len() {
                    Some(self.holdout_stop(&holdout_gaps, &holdouts)?)
                } else {
                    None
                };
            progress.holdout_stop = holdout_only.clone();
            if let Some(tests) = self
                .base_checks(ctx.baseline)
                .filter(|_| holdout_failures.is_empty())
                .and_then(|base| {
                    verify::guarded_preexisting(
                        &failures,
                        base,
                        &checks,
                        &ctx.preflight.authority.verification_profile,
                        &acceptance,
                    )
                })
            {
                return self.follow(
                    ctx,
                    progress,
                    Observation::PreexistingTestFailures { failures, tests },
                );
            }
            return self.follow(
                ctx,
                progress,
                Observation::VerificationFailed {
                    failures,
                    unchanged_candidate: unchanged,
                    same_failures,
                    all_preexisting,
                    holdout_only,
                },
            );
        }

        let verified = Verified {
            checks,
            gaps,
            gaps_not_judged,
            notes: unread
                .then(|| super::verification::CHECKS_NOT_NEEDED.to_string())
                .into_iter()
                .collect(),
            amont_bypasses,
            amont_downgrades,
            verification_inputs_changed,
            review_required,
            gate_coverage,
            holdouts,
        };
        if inspecting {
            return self.judge_inspection(ctx, progress, &candidate, verified);
        }
        // Criteria are settled before acceptance: declared test evidence
        // that the patch never wrote is a gap the worker repairs (SPEC §10).
        let missing_tests = self.missing_test_gaps(ctx, &candidate.sha)?;
        if !missing_tests.is_empty() {
            progress.last_candidate = Some(candidate.sha.clone());
            progress.last_failures = Some(
                missing_tests
                    .iter()
                    .cloned()
                    .map(RepairFailure::Check)
                    .collect(),
            );
            return self.follow(ctx, progress, Observation::CriteriaUnmet(missing_tests));
        }
        self.accept_candidate(ctx, progress, &candidate, verified, None)
    }

    /// Record the machine's decision on an observation and follow it:
    /// another attempt, or the end of the run.
    pub(super) fn follow(
        &mut self,
        ctx: &AttemptContext<'_>,
        progress: &mut Progress,
        observation: Observation,
    ) -> Result<Step, RunError> {
        let next = self.decide(&progress.budget, observation)?;
        self.proceed(ctx, progress, next)
    }

    /// Carry out the step the machine named: another attempt, or the end
    /// of the run.
    pub(super) fn proceed(
        &mut self,
        ctx: &AttemptContext<'_>,
        progress: &mut Progress,
        next: Next,
    ) -> Result<Step, RunError> {
        match next {
            Next::Attempt { kind, rung } => {
                if kind == AttemptKind::Repair {
                    progress.budget.repairs_used += 1;
                }
                progress.kind = kind;
                progress.budget.rung = rung;
                // The ladder is read again at dispatch; the tier the
                // budget carries is only the rung's, kept for the
                // limits that name it.
                // A rung the ladder lacks is never substituted: the
                // attempt ceiling ends the run before dispatch, and
                // dispatch refuses an index out of the ladder.
                if let Some(at) = ctx.preflight.decision.ladder.rung(rung) {
                    progress.budget.tier = at.tier;
                }
                Ok(Step::Again)
            }
            Next::Accept => Err(RunError::Other(
                "the machine accepted a failing candidate".into(),
            )),
            Next::Stop(terminal) => Ok(Step::Ended(RunOutcome {
                run_id: self.run_id.clone(),
                terminal,
            })),
        }
    }
}

/// What a stopped worker's tree came to: timed out, or blocked.
enum StoppedTree {
    /// The published candidate, and a note when part of its publication
    /// failed after the ledger already held it.
    Candidate(String, Option<String>),
    /// No candidate; the note says why when it is not the ordinary case.
    NoCandidate(Option<String>),
}

/// An attempt's detail with `note` after it, `; `-separated.
fn with_note(detail: String, note: Option<String>) -> String {
    match note {
        None => detail,
        Some(note) if detail.is_empty() => note,
        Some(note) => format!("{detail}; {note}"),
    }
}

/// Writes `bytes` to a temporary file beside `path`, makes them durable,
/// and renames it over `path`: a reader finds the old file or the whole
/// new one, never a truncated one.
fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let partial = path.with_extension("partial");
    let mut file = std::fs::File::create(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&partial, path)
}

/// The wall time an attempt of this kind starts with at least, and the kind
/// of floor it is; none for an initial attempt or a floor switched off.
fn wall_floor(
    authority: &greenlift_policy::policy::EffectiveAuthority,
    kind: AttemptKind,
) -> Option<(FloorKind, Duration)> {
    let floor_kind = kind.floor_kind()?;
    let seconds = match floor_kind {
        FloorKind::Repair => authority.min_repair_seconds,
        FloorKind::Escalation => authority.min_escalation_seconds,
    };
    (seconds > 0).then(|| (floor_kind, Duration::from_secs(seconds)))
}
