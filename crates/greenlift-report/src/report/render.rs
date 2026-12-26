//! The human-readable report: every line `greenlift report` prints.

use super::{cost_line, Report, TrialSpend};

impl TrialSpend {
    fn line(&self) -> String {
        format!(
            "trial spend: replay {} ({} runs), live {} ({} runs)",
            cost_line(self.replay.cost, self.replay.cost_completeness),
            self.replay.runs,
            cost_line(self.live.cost, self.live.cost_completeness),
            self.live.runs
        )
    }
}

/// The report's line for reviews that could not be had, by cause, or
/// nothing when every review was had.
fn reviews_not_had_line(failures: &std::collections::BTreeMap<String, usize>) -> Option<String> {
    if failures.is_empty() {
        return None;
    }
    let causes: Vec<String> = failures
        .iter()
        .map(|(cause, count)| format!("{cause} {count}"))
        .collect();
    Some(format!("reviews not had: {}\n", causes.join(", ")))
}

impl Report {
    /// Human-readable output. Every cost line carries its completeness
    /// label: actual, estimated, incomplete lower bound, or unknown
    /// (SPEC §11: reports distinguish them; unknown is never zero).
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("greenlift report since {}\n", self.since));
        out.push('\n');
        if self.runs.is_empty() {
            out.push_str("no runs recorded in this window\n");
            out.push_str(&self.repair_lines());
            out.push_str(&super::by_model::render(&self.model_outcomes));
            out.push('\n');
            out.push_str(&self.harness.render());
            out.push_str(&self.auto_settled.render());
            out.push_str(&self.holdouts.render());
            out.push_str(&self.recipe_lines());
            out.push_str(&self.orchestration_lines());
            return out;
        }
        out.push_str(&self.run_lines());
        out.push('\n');
        out.push_str(&self.run_totals());
        out.push('\n');
        out.push_str(&self.task_totals());
        out.push_str(&self.open_decisions_lines());
        out.push_str(&self.decision_labels.lines());
        if let Some(cohort_report) = &self.cohorts {
            out.push_str(&cohort_report.render());
        }
        out.push_str(&self.repair_lines());
        out.push_str(&super::by_model::render(&self.model_outcomes));
        out.push('\n');
        out.push_str(&self.harness.render());
        out.push_str(&self.auto_settled.render());
        out.push_str(&self.holdouts.render());
        out.push_str(&self.recipe_lines());
        out.push('\n');
        out.push_str(&self.orchestration_lines());
        out.push('\n');
        out.push_str(&self.enforcement.sentence);
        out.push('\n');
        out
    }

    /// One block per run of the window: its status, attempts, cost and
    /// models, its spend by phase, its last detail, and the unreviewed
    /// test-edit line when it has one.
    fn run_lines(&self) -> String {
        let mut out = String::new();
        for run in &self.runs {
            out.push_str(&format!(
                "{}  {:<16} attempts {:<3} {}  [{}]\n",
                run.run_id,
                run.status.as_str(),
                run.attempts,
                cost_line(run.cost, run.cost_completeness),
                if run.models.is_empty() {
                    "-".to_string()
                } else {
                    run.models.join(",")
                },
            ));
            for phase_cost in &run.phase_costs {
                out.push_str(&format!(
                    "    {:<12} {}\n",
                    phase_cost
                        .phase
                        .map(|phase| phase.as_str())
                        .unwrap_or("unattributed"),
                    cost_line(phase_cost.cost, phase_cost.completeness),
                ));
            }
            if let Some(placement) = &run.placement {
                out.push_str(&format!("    {}\n", placement.line()));
            }
            if let Some(detail) = &run.final_detail {
                out.push_str(&format!("    {}\n", truncate_chars(detail, 120)));
            }
            if let Some(line) = greenlift_verify::verify::unreviewed_test_edits_line(
                &run.verification_inputs_changed,
                run.reviewed,
                run.review_level,
            ) {
                out.push_str(&format!("    {line}\n"));
            }
        }
        out
    }

    /// The run figures: acceptance, total cost, cost per accepted run, what
    /// still stands, and the runs that stopped for a person or a review.
    fn run_totals(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "accepted: {} of {} runs ({})\n",
            self.accepted,
            self.runs.len(),
            match self.acceptance_rate {
                Some(rate) => format!("{:.0}%", rate * 100.0),
                None => "n/a".into(),
            }
        ));
        out.push_str(&format!(
            "total recorded cost: {} — failed runs included\n",
            cost_line(self.total_cost, self.cost_completeness)
        ));
        match self.cost_per_accepted {
            Some(cost) => out.push_str(&format!("cost per accepted run: {}\n", cost)),
            None => out.push_str("cost per accepted run: no accepted tasks in window\n"),
        }
        out.push_str(&format!(
            "still standing: {} of {} accepted ({} later reverted)\n",
            self.standing,
            self.accepted,
            self.accepted.saturating_sub(self.standing)
        ));
        let verify_runs = self.runs.iter().filter(|run| run.verify).count();
        if verify_runs > 0 {
            out.push_str(&format!(
                "verify runs: {} of {} (they apply an existing candidate; no worker wrote it)\n",
                verify_runs,
                self.runs.len()
            ));
        }
        if self.pending_decisions > 0 {
            out.push_str(&format!(
                "awaiting a human: {} run(s) with an unanswered decision\n",
                self.pending_decisions
            ));
        }
        if self.review_over_budget > 0 {
            out.push_str(&format!(
                "review over budget: {} run(s) whose patch was larger than one reviewer reads\n",
                self.review_over_budget
            ));
        }
        if let Some(line) = reviews_not_had_line(&self.reviewer_launch_failures) {
            out.push_str(&line);
        }
        out
    }

    /// The task figures, the primary metric among them.
    fn task_totals(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "tasks in window: {} ({} backfilled)\n",
            self.tasks.len(),
            self.backfilled_tasks
        ));
        out.push_str(&format!(
            "accepted tasks: {} of {} ({} standing, {} later reverted)\n",
            self.accepted_tasks,
            self.tasks.len(),
            self.standing_tasks,
            self.accepted_tasks.saturating_sub(self.standing_tasks)
        ));
        out.push_str(&format!(
            "  judged by greenlift: {}, judged by a person: {}\n",
            self.accepted_tasks_by_greenlift, self.accepted_tasks_by_person
        ));
        out.push_str(&self.primary_metric());
        match self.cost_per_standing_change {
            Some(cost) => out.push_str(&format!(
                "cost per standing change: {}\n",
                cost_line(cost, self.task_cost_completeness)
            )),
            None => out.push_str("cost per standing change: no standing changes in window\n"),
        }
        if self.pending_feedback > 0 {
            out.push_str(&format!(
                "pending feedback: {} accepted task(s) awaiting an outcome\n",
                self.pending_feedback
            ));
        }
        out
    }

    /// The primary metric's line: cost per accepted task, with the feedback
    /// coverage and the never-shipped exclusion on the same line.
    fn primary_metric(&self) -> String {
        let mut out = String::new();
        let feedback_coverage = if self.accepted_tasks > 0 {
            format!(
                "feedback {}/{} accepted tasks",
                self.accepted_tasks - self.pending_feedback,
                self.accepted_tasks
            )
        } else {
            "no accepted tasks".to_string()
        };
        // The exclusion is visible on the metric's own line: these tasks
        // were accepted, a person said they were never shipped, and their
        // cost is still in the numerator.
        let feedback_coverage = format!(
            "{feedback_coverage}; {} accepted task(s) marked never shipped, excluded",
            self.never_shipped_tasks
        );
        // Through `cost_line`, like every other figure: an unknown
        // completeness with nothing recorded must not render as `$0`,
        // which reads as free — least of all on the line this report
        // exists to print.
        match self.cost_per_accepted_task {
            Some(cost) => out.push_str(&format!(
                "cost per accepted task (N={}, greenlift {} + person {}): {} ({}) (primary metric)\n",
                self.accepted_tasks,
                self.accepted_tasks_by_greenlift,
                self.accepted_tasks_by_person,
                cost_line(cost, self.task_cost_completeness),
                feedback_coverage
            )),
            // The never-shipped count rides here too: a window whose only
            // accepted tasks were all marked never shipped has none left,
            // and the exclusion must not vanish exactly then.
            None => out.push_str(&format!(
                "cost per accepted task: no accepted tasks in window ({} accepted task(s) marked \
                 never shipped, excluded)\n",
                self.never_shipped_tasks
            )),
        }
        out
    }

    /// The runs still waiting on a person's answer, when there are any.
    fn open_decisions_lines(&self) -> String {
        let mut out = String::new();
        if self.open_decisions.is_empty() {
            return out;
        }
        out.push('\n');
        out.push_str("open decisions (a person has not yet answered):\n");
        for decision in &self.open_decisions {
            out.push_str(&format!(
                "  {}  {} ({}) waiting {}s\n",
                decision.run,
                decision.raised_state,
                decision.raised_reason,
                decision.waited_seconds
            ));
        }
        out
    }

    /// The repair section, on every render: one block per requested effort,
    /// the repairs' own verification kept apart from how their runs ended.
    fn repair_lines(&self) -> String {
        let mut out = String::new();
        out.push('\n');
        if self.repair_outcomes.is_empty() {
            out.push_str("repairs by requested effort: none in this window\n");
            return out;
        }
        out.push_str("repairs by requested effort:\n");
        for effort in &self.repair_outcomes {
            out.push_str(&effort.render());
        }
        out
    }

    /// The `--by recipe` footer, on every such render — including the
    /// empty window: trial spend, which no cohort's figures include, and
    /// the sentence saying the cohorts are observational, not a comparison.
    fn recipe_lines(&self) -> String {
        let mut out = String::new();
        if let Some(trial_spend) = &self.trial_spend {
            out.push('\n');
            out.push_str(&trial_spend.line());
            out.push('\n');
        }
        if let Some(note) = &self.observational {
            out.push_str(note);
            out.push('\n');
        }
        out
    }

    /// Orchestration spend beside worker spend, on every render (SPEC
    /// §11) — including the empty-window early return above, so it is
    /// never silently omitted just because no run fell in the window.
    fn orchestration_lines(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "orchestration (the orchestrating session's own spend): {}\n",
            cost_line(
                self.orchestration.cost,
                self.orchestration.cost_completeness
            )
        ));
        match self.cost_per_accepted_task_with_orchestration {
            Some(cost) => out.push_str(&format!(
                "cost per accepted task with orchestration (upper bound): {}\n",
                cost_line(
                    cost,
                    self.task_cost_completeness
                        .max(self.orchestration.cost_completeness)
                )
            )),
            None => out.push_str(
                "cost per accepted task with orchestration: no accepted tasks in window\n",
            ),
        }
        if self.orchestration.not_imported() > 0 {
            out.push_str(&format!(
                "orchestration: not imported ({} session(s): {} unattributable, {} transcript missing)\n",
                self.orchestration.not_imported(),
                self.orchestration.unattributable,
                self.orchestration.transcript_missing,
            ));
        }
        if let Some(routing) = &self.session_routing {
            out.push_str(&routing.render());
        }
        if let Some(learning) = &self.learning {
            out.push_str(&learning.render());
        }
        if let Some(reviewers) = &self.review_outcomes {
            out.push_str(&reviewers.render());
        }
        if let Some(timings) = &self.check_timings {
            out.push_str(&render_check_timings(timings));
        }
        out
    }
}

/// The per-check timing section: one line per label (and `cached` split),
/// run time and admission wait at p50/p90, and the retry count. A carried
/// label is one count line without timings: they are the source attempt's.
fn render_check_timings(timings: &[greenlift_ledger::CheckTimingStats]) -> String {
    let mut out = String::from("\ncheck timings (run p50/p90 · slot wait p50/p90):\n");
    if timings.is_empty() {
        out.push_str("  none recorded in the window\n");
        return out;
    }
    for t in timings {
        if t.carried {
            // It ran nothing in that attempt, and its times are the source
            // attempt's: count it, print no timings.
            out.push_str(&format!("  {}: {} carried\n", t.label, t.runs));
            continue;
        }
        out.push_str(&format!(
            "  {}{}: {} run(s), {} retr{} · run {}/{} · wait {}/{}\n",
            t.label,
            if t.cached { " (reused)" } else { "" },
            t.runs,
            t.retries,
            if t.retries == 1 { "y" } else { "ies" },
            human_ms(t.run_ms_p50),
            human_ms(t.run_ms_p90),
            human_ms(t.slot_wait_ms_p50),
            human_ms(t.slot_wait_ms_p90),
        ));
    }
    out
}

/// `950ms`, `12.3s` or `4m05s`.
fn human_ms(ms: u64) -> String {
    match ms {
        0..=999 => format!("{ms}ms"),
        1_000..=59_999 => format!("{:.1}s", ms as f64 / 1000.0),
        _ => format!("{}m{:02}s", ms / 60_000, (ms % 60_000) / 1000),
    }
}

/// Clip a line to `max` CHARACTERS, never bytes: the text is model prose
/// and a byte slice at a fixed offset panics whenever the boundary falls
/// inside a multi-byte character (an em dash, an accented word, an emoji).
fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max).collect();
    format!("{head}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The check-timings section names each label, marks reused outcomes,
    /// and says so when the window recorded none.
    #[test]
    fn the_check_timings_section_reads_per_label() {
        let stats = greenlift_ledger::CheckTimingStats {
            label: "make test".into(),
            cached: true,
            carried: false,
            runs: 3,
            retries: 1,
            run_ms_p50: 950,
            run_ms_p90: 245_000,
            slot_wait_ms_p50: 12_300,
            slot_wait_ms_p90: 61_000,
        };
        let carried = greenlift_ledger::CheckTimingStats {
            label: "make build".into(),
            carried: true,
            runs: 1,
            retries: 0,
            ..stats.clone()
        };
        let text = render_check_timings(&[stats, carried]);
        assert!(text.contains("  make build: 1 carried\n"), "{text}");
        assert_eq!(text.matches("carried").count(), 1, "{text}");
        assert!(!text.contains("make build: 1 run"), "{text}");
        assert_eq!(text.matches("(reused)").count(), 1, "{text}");
        assert!(
            text.contains(
                "make test (reused): 3 run(s), 1 retry · run 950ms/4m05s · wait 12.3s/1m01s"
            ),
            "{text}"
        );
        assert!(render_check_timings(&[]).contains("none recorded"));
    }

    #[test]
    fn the_report_names_the_reviews_not_had_by_cause() {
        assert_eq!(reviews_not_had_line(&Default::default()), None);
        let failures = std::collections::BTreeMap::from([
            ("launch_refused".to_string(), 3),
            ("no_verdict".to_string(), 1),
        ]);
        assert_eq!(
            reviews_not_had_line(&failures).as_deref(),
            Some("reviews not had: launch_refused 3, no_verdict 1\n")
        );
    }

    #[test]
    fn truncate_chars_keeps_short_text_and_clips_by_character() {
        assert_eq!(truncate_chars("héllo", 120), "héllo");
        assert_eq!(truncate_chars("héllo", 2), "hé…");
        assert_eq!(truncate_chars("—————", 3), "———…");
    }
}
