//! `greenlift report`'s "session routing" section (plan §5, "Spend
//! headline"): the total cost per completed task in routed sessions
//! against held-out ones, priced from `[pricing]` at read time, with a
//! cluster-bootstrap interval over sessions. Every figure is an
//! API-equivalent estimate. A session with any unpriced usage row is left
//! out of its arm's cost, its cost-per-task denominator and its bootstrap
//! clusters and is counted apart, with the models to price; an arm where
//! no session prices reads unknown, never zero (SPEC §11). Pure.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;

use super::explore::{self, ExplorationTask, Projection, StratumCounts};
use super::outcome::TaskOutcome;
use super::stats::cluster_bootstrap_ratio;
use greenlift_core::money::MicroUsd;
use greenlift_core::orchestration::{price, CacheWrites, PriceTable, Speed, UsageRecord};
use greenlift_ledger::{RouterExplorationStop, RouterUsageRow, RouterWindow};

/// The bootstrap's fixed seed: the same ledger always prints the same
/// interval.
pub const BOOTSTRAP_SEED: u64 = 0x7265_6c61_6973_0030;
pub const BOOTSTRAP_RESAMPLES: usize = 1000;

/// What the figures are.
pub const BASIS: &str = "API-equivalent estimate";

/// One arm of the comparison.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Arm {
    /// `routed` (a decision was applied), `held_out` (the session was
    /// drawn into the hold-out) or `shadow` (decided, nothing applied).
    pub arm: &'static str,
    pub sessions: usize,
    pub tasks: usize,
    pub completed: usize,
    /// Completed tasks of the sessions that price: the denominator of
    /// `cost_per_completed_task`.
    pub priced_completed: usize,
    /// Sessions with any unpriced usage row, left out of `cost`, the ratio's
    /// denominator and the bootstrap clusters; `sessions`, `tasks` and
    /// `completed` still count them.
    pub excluded_sessions: usize,
    /// The router usage, completed or not, of the arm's priced sessions.
    /// `None` when the arm has sessions and none of them prices.
    pub cost: Option<MicroUsd>,
    pub cost_per_completed_task: Option<MicroUsd>,
    /// The 95% cluster-bootstrap interval of `cost_per_completed_task`.
    pub interval: Option<[MicroUsd; 2]>,
    /// The unpriced models of the excluded sessions, sorted.
    pub unpriced_models: Vec<String>,
}

/// The classifier's own spend, reported on its own line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Classifier {
    pub calls: usize,
    /// Parsed classifier calls kept for training, over the whole ledger
    /// (not the window): what the first local-model run waits on.
    pub captured: u64,
    pub cost: Option<MicroUsd>,
    pub unpriced_models: Vec<String>,
}

/// The most unmatched check commands the report lists.
pub const UNMATCHED_SHOWN: usize = 5;

/// The widest line the section prints.
const LINE_COLUMNS: usize = 80;

/// Unknown subagent tasks by parent. The first four count only rows whose
/// record says the parent link was captured; `not_captured` counts the rest.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ParentBuckets {
    pub parent_strong: usize,
    pub parent_answered: usize,
    pub parent_unknown: usize,
    pub no_parent: usize,
    pub not_captured: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionRoutingReport {
    pub basis: &'static str,
    pub pricing_version: String,
    pub arms: Vec<Arm>,
    pub tasks: usize,
    pub completed: usize,
    pub corrected: usize,
    pub unknown: usize,
    /// Tasks that edited no file and could not have: reported apart from
    /// `unknown`. Not a learning label, except a question's own `answered`
    /// (label policy 2).
    pub answered: usize,
    /// `answered` tasks per class kind, by kind.
    pub answered_by_class_kind: Vec<(String, usize)>,
    /// `unknown / tasks`: `answered` is not unknown.
    pub unknown_rate: Option<f64>,
    /// Subagent tasks that ended `unknown`, by what their parent task ended.
    pub subagent_unknown: ParentBuckets,
    /// The build or test commands no check covers, by tasks that ran them,
    /// most first, at most [`UNMATCHED_SHOWN`].
    pub unmatched_checks: Vec<(String, usize)>,
    pub classifier: Classifier,
    /// Cache-write tokens on the first request after a model switch,
    /// within one session's main thread or one subagent.
    pub cache_rebuild_tokens: u64,
    pub exploration: ExplorationReport,
}

/// The strata rows `greenlift report` prints: at most this many, then
/// `+N more`.
pub const STRATA_SHOWN: usize = 5;

/// One stratum (kind x difficulty band x scope): tasks with strong
/// outcomes, drawn (the exploration lowered their tier) against undrawn,
/// with each arm's correction-or-failure rate.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StratumRow {
    pub stratum: String,
    /// `new_task` or `subagent`: main-session and spawn draws are separate
    /// strata.
    pub relation: String,
    pub kind: String,
    pub band: &'static str,
    pub scope: String,
    pub drawn: usize,
    pub drawn_rate: Option<f64>,
    pub undrawn: usize,
    pub undrawn_rate: Option<f64>,
    pub projection: Projection,
}

/// Exploration's evidence: the busiest strata first and the stop, if any.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ExplorationReport {
    /// The label policy the strata count under
    /// ([`explore::ROUTER_LABEL_POLICY_VERSION`]).
    pub label_policy_version: u32,
    pub strata: Vec<StratumRow>,
    /// Strata beyond [`STRATA_SHOWN`].
    pub more: usize,
    /// The latest recorded stop.
    pub stop: Option<RouterExplorationStop>,
}

/// The exploration section from the ledger's tasks and the latest stop.
pub fn exploration(
    tasks: &[ExplorationTask],
    stop: Option<RouterExplorationStop>,
    now: chrono::DateTime<chrono::Utc>,
) -> ExplorationReport {
    let all = explore::strata(tasks);
    let row = |s: &StratumCounts| StratumRow {
        stratum: s.label(),
        relation: s.relation.clone(),
        kind: s.kind.clone(),
        band: s.band,
        scope: s.scope.clone(),
        drawn: s.drawn,
        drawn_rate: explore::drawn_rate(s),
        undrawn: s.undrawn,
        undrawn_rate: explore::undrawn_rate(s),
        projection: explore::project(s, now),
    };
    ExplorationReport {
        label_policy_version: explore::ROUTER_LABEL_POLICY_VERSION,
        strata: all.iter().take(STRATA_SHOWN).map(row).collect(),
        more: all.len().saturating_sub(STRATA_SHOWN),
        stop,
    }
}

fn percent(rate: Option<f64>) -> String {
    rate.map_or_else(|| "n/a".to_string(), |r| format!("{:.0}%", r * 100.0))
}

impl ExplorationReport {
    /// Lines of at most 80 columns; nothing when no task has a strong
    /// outcome and no stop was recorded.
    pub fn render(&self) -> String {
        if self.strata.is_empty() && self.stop.is_none() {
            return String::new();
        }
        let mut out = format!(
            "  exploration (strata: kind, difficulty band, scope; rates: corrected share;\n   main = the person's session, sub = subagent spawn;\n   an answered question counts as a positive unless backfilled; policy v{}):\n",
            self.label_policy_version
        );
        for row in &self.strata {
            out.push_str(&format!(
                "    {}: drawn {} ({}), undrawn {} ({})\n      {}\n",
                row.stratum,
                row.drawn,
                percent(row.drawn_rate),
                row.undrawn,
                percent(row.undrawn_rate),
                row.projection.render()
            ));
        }
        if self.more > 0 {
            out.push_str(&format!("    +{} more\n", self.more));
        }
        if let Some(stop) = &self.stop {
            out.push_str(&format!(
                "    stopped {}\n      drawn {}/{} corrected, undrawn {}/{}\n",
                stop.at, stop.drawn_bad, stop.drawn, stop.undrawn_bad, stop.undrawn
            ));
        }
        out
    }
}

fn priced(row: &RouterUsageRow, pricing: &PriceTable) -> Option<MicroUsd> {
    // The rebuild is priced at the 1-hour write rate (S0: the person's
    // cache writes are 1-hour writes).
    let record = UsageRecord {
        message_id: String::new(),
        source: greenlift_core::orchestration::UsageSource::Executor,
        model: row.model.clone(),
        speed: Speed::Standard,
        input_tokens: row.input_tokens,
        output_tokens: row.output_tokens,
        cache_read_input_tokens: row.cache_read_input_tokens,
        cache_writes: CacheWrites {
            ephemeral_5m_input_tokens: 0,
            ephemeral_1h_input_tokens: row.cache_creation_input_tokens,
        },
        timestamp: row.at.clone(),
    };
    price(&record, pricing).cost
}

/// Sum a set of usage rows: the total when every one prices, and the
/// models that do not.
fn total<'a>(
    rows: impl Iterator<Item = &'a RouterUsageRow>,
    pricing: &PriceTable,
) -> (Option<MicroUsd>, Vec<String>) {
    let mut sum = MicroUsd::ZERO;
    let mut unpriced = BTreeSet::new();
    for row in rows {
        match priced(row, pricing) {
            Some(cost) => sum = sum.saturating_add(cost),
            None => {
                unpriced.insert(row.model.clone());
            }
        }
    }
    let unpriced: Vec<String> = unpriced.into_iter().collect();
    (unpriced.is_empty().then_some(sum), unpriced)
}

/// Cache writes on the first step after the model changed, per thread.
fn cache_rebuild_tokens(usage: &[(String, RouterUsageRow)]) -> u64 {
    let mut last: BTreeMap<(&str, Option<&str>), &str> = BTreeMap::new();
    let mut tokens = 0u64;
    for (session, row) in usage.iter().filter(|(_, row)| row.source == "step") {
        let thread = (session.as_str(), row.agent_id.as_deref());
        if let Some(previous) = last.insert(thread, row.model.as_str()) {
            if previous != row.model {
                tokens = tokens.saturating_add(row.cache_creation_input_tokens);
            }
        }
    }
    tokens
}

/// The section, from the window's rows.
pub fn session_routing(
    window: &RouterWindow,
    pricing: &PriceTable,
    exploration: ExplorationReport,
) -> SessionRoutingReport {
    // Each session's arm: held out wins, then routed, else shadow.
    let mut arm_of: BTreeMap<&str, &'static str> = BTreeMap::new();
    for (session, _) in &window.tasks {
        arm_of.entry(session.as_str()).or_insert("shadow");
    }
    for (session, holdout, applied) in &window.decisions {
        let arm = arm_of.entry(session.as_str()).or_insert("shadow");
        if *holdout {
            *arm = "held_out";
        } else if *applied && *arm != "held_out" {
            *arm = "routed";
        }
    }

    let outcome = |name: &str| TaskOutcome::parse(name).unwrap_or(TaskOutcome::Unknown);
    let arms = ["routed", "held_out", "shadow"]
        .into_iter()
        .map(|name| {
            let sessions: Vec<&str> = arm_of
                .iter()
                .filter(|(_, arm)| **arm == name)
                .map(|(session, _)| *session)
                .collect();
            let tasks: Vec<_> = window
                .tasks
                .iter()
                .filter(|(session, _)| sessions.contains(&session.as_str()))
                .collect();
            let completed = tasks
                .iter()
                .filter(|(_, task)| outcome(&task.outcome).is_completed())
                .count();
            let mut priced_cost = MicroUsd::ZERO;
            let mut priced_clusters: Vec<(f64, f64)> = Vec::new();
            let mut priced_completed = 0usize;
            let mut excluded_sessions = 0usize;
            let mut unpriced_models: BTreeSet<String> = BTreeSet::new();
            // holds-until: a window of about 10,000 sessions; the loop rescans
            // `window.usage` and `tasks` once per session, then group them by
            // session first.
            for session in &sessions {
                let (session_cost, session_unpriced) = total(
                    window
                        .usage
                        .iter()
                        .filter(|(s, _)| s == session)
                        .map(|(_, row)| row),
                    pricing,
                );
                match session_cost {
                    Some(session_cost) => {
                        let done = tasks
                            .iter()
                            .filter(|(s, task)| {
                                s == session && outcome(&task.outcome).is_completed()
                            })
                            .count();
                        priced_cost = priced_cost.saturating_add(session_cost);
                        priced_completed += done;
                        priced_clusters.push((session_cost.to_micros() as f64, done as f64));
                    }
                    None => {
                        excluded_sessions += 1;
                        unpriced_models.extend(session_unpriced);
                    }
                }
            }
            let cost = (sessions.is_empty() || !priced_clusters.is_empty()).then_some(priced_cost);
            let per_task = cost
                .filter(|_| priced_completed > 0)
                .map(|cost| MicroUsd::from_micros(cost.to_micros() / priced_completed as i64));
            let interval = per_task.and_then(|_| {
                cluster_bootstrap_ratio(&priced_clusters, BOOTSTRAP_SEED, BOOTSTRAP_RESAMPLES, 0.05)
                    .map(|(lo, hi)| {
                        [
                            MicroUsd::from_micros(lo.round() as i64),
                            MicroUsd::from_micros(hi.round() as i64),
                        ]
                    })
            });
            Arm {
                arm: name,
                sessions: sessions.len(),
                tasks: tasks.len(),
                completed,
                priced_completed,
                excluded_sessions,
                cost,
                cost_per_completed_task: per_task,
                interval,
                unpriced_models: unpriced_models.into_iter().collect(),
            }
        })
        .collect();

    let count = |wanted: fn(TaskOutcome) -> bool| {
        window
            .tasks
            .iter()
            .filter(|(_, task)| wanted(outcome(&task.outcome)))
            .count()
    };
    let tasks = window.tasks.len();
    let unknown = count(|o| o == TaskOutcome::Unknown);
    let mut answered_kinds: BTreeMap<String, usize> = BTreeMap::new();
    for (_, task) in &window.tasks {
        if outcome(&task.outcome) == TaskOutcome::Answered {
            let kind = task
                .class
                .as_ref()
                .map_or("unclassified", |class| class.kind.as_str());
            *answered_kinds.entry(kind.to_string()).or_default() += 1;
        }
    }
    let subagent_unknown = parent_buckets(window);
    let unmatched_checks = unmatched_top(window);
    let classifier_rows: Vec<&RouterUsageRow> = window
        .usage
        .iter()
        .map(|(_, row)| row)
        .filter(|row| row.source == "classifier")
        .collect();
    let (classifier_cost, classifier_unpriced) = total(classifier_rows.iter().copied(), pricing);
    SessionRoutingReport {
        basis: BASIS,
        pricing_version: pricing.version.clone(),
        arms,
        tasks,
        completed: count(TaskOutcome::is_completed),
        corrected: count(|o| o == TaskOutcome::Corrected),
        unknown,
        answered: count(|o| o == TaskOutcome::Answered),
        answered_by_class_kind: answered_kinds.into_iter().collect(),
        unknown_rate: (tasks > 0).then(|| unknown as f64 / tasks as f64),
        subagent_unknown,
        unmatched_checks,
        classifier: Classifier {
            calls: classifier_rows.len(),
            captured: 0,
            cost: classifier_cost,
            unpriced_models: classifier_unpriced,
        },
        cache_rebuild_tokens: cache_rebuild_tokens(&window.usage),
        exploration,
    }
}

/// Each unknown subagent task, by the outcome its parent task has in the
/// window (a parent outside it counts as unknown).
fn parent_buckets(window: &RouterWindow) -> ParentBuckets {
    let mut outcome_of_task: HashMap<(&str, &str), Option<TaskOutcome>> =
        HashMap::with_capacity(window.tasks.len());
    for (session, task) in &window.tasks {
        outcome_of_task
            .entry((session.as_str(), task.task_id.as_str()))
            .or_insert_with(|| TaskOutcome::parse(&task.outcome));
    }
    let mut buckets = ParentBuckets::default();
    for (session, task) in &window.tasks {
        let is_unknown_subagent = task.agent_id.is_some()
            && TaskOutcome::parse(&task.outcome) == Some(TaskOutcome::Unknown);
        if !is_unknown_subagent {
            continue;
        }
        if !task.parent_link_recorded {
            buckets.not_captured += 1;
            continue;
        }
        let Some(parent_id) = &task.parent_task_id else {
            buckets.no_parent += 1;
            continue;
        };
        let parent = outcome_of_task
            .get(&(session.as_str(), parent_id.as_str()))
            .copied()
            .flatten();
        match parent {
            Some(
                TaskOutcome::CompletedVerified
                | TaskOutcome::CompletedAccepted
                | TaskOutcome::Corrected,
            ) => buckets.parent_strong += 1,
            Some(TaskOutcome::Answered) => buckets.parent_answered += 1,
            None | Some(TaskOutcome::Unknown) => buckets.parent_unknown += 1,
        }
    }
    buckets
}

/// The most common unmatched check commands: tasks, not invocations.
fn unmatched_top(window: &RouterWindow) -> Vec<(String, usize)> {
    let mut tasks_per_entry: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, task) in &window.tasks {
        for entry in &task.unmatched_checks {
            *tasks_per_entry.entry(entry.as_str()).or_default() += 1;
        }
    }
    let mut entries: Vec<(String, usize)> = tasks_per_entry
        .into_iter()
        .map(|(entry, count)| (entry.to_string(), count))
        .collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    entries.truncate(UNMATCHED_SHOWN);
    entries
}

/// `    <entry> <count>`, the entry cut with `~` so the line fits the
/// section's width.
fn counted_line(entry: &str, count: usize) -> String {
    let count = count.to_string();
    let room = LINE_COLUMNS - 4 - 1 - count.len();
    let shown: String = if entry.chars().count() > room {
        entry.chars().take(room - 1).chain(['~']).collect()
    } else {
        entry.to_string()
    };
    format!("    {shown} {count}\n")
}

fn unknown_cost(unpriced: &[String]) -> String {
    format!(
        "unknown (no [[pricing.models]] entry for {})",
        unpriced.join(", ")
    )
}

impl SessionRoutingReport {
    /// The section as `greenlift report` prints it.
    pub fn render(&self) -> String {
        let version = if self.pricing_version.is_empty() {
            "no [pricing] table".to_string()
        } else {
            format!("[pricing] {}", self.pricing_version)
        };
        let mut out = format!("session routing ({}, {version}):\n", self.basis);
        for arm in &self.arms {
            let label = match arm.arm {
                "held_out" => "held out",
                other => other,
            };
            let excluded = arm.excluded_sessions > 0;
            let figure = match (arm.cost_per_completed_task, arm.cost) {
                // No session prices: the models follow, one per line, never cut.
                (_, None) => {
                    "cost per completed task unknown, no [[pricing.models]] entry for:".to_string()
                }
                (None, Some(_)) if excluded => {
                    "cost per completed task none (no completed task among priced sessions)"
                        .to_string()
                }
                (None, Some(_)) => "cost per completed task none (no completed task)".to_string(),
                (Some(per_task), Some(_)) => match arm.interval {
                    Some([lo, hi]) => {
                        format!("cost per completed task {per_task} (95% interval {lo} to {hi})")
                    }
                    None => format!("cost per completed task {per_task}"),
                },
            };
            out.push_str(&format!(
                "  {label}: {} session(s), {} task(s), {} completed\n    {figure}\n",
                arm.sessions, arm.tasks, arm.completed
            ));
            if excluded && arm.cost.is_some() {
                out.push_str(&format!(
                    "    excluded {} session(s) from cost, no [[pricing.models]] entry for:\n",
                    arm.excluded_sessions
                ));
            }
            // `cost` is `None` only when no session priced, which is `excluded`
            // too: one guard lists the models under either figure.
            if excluded {
                for model in &arm.unpriced_models {
                    out.push_str(&format!("      {model}\n"));
                }
            }
        }
        let rate = self
            .unknown_rate
            .map_or_else(|| "n/a".to_string(), |r| format!("{:.0}%", r * 100.0));
        out.push_str(&format!(
            "  outcomes: {} completed, {} corrected, {} unknown (unknown rate {rate})\n",
            self.completed, self.corrected, self.unknown
        ));
        out.push_str(&format!(
            "  answered (no file edited; questions count unless backfilled): {}\n",
            self.answered
        ));
        if !self.answered_by_class_kind.is_empty() {
            out.push_str("  answered by class kind:\n");
            for (kind, count) in &self.answered_by_class_kind {
                out.push_str(&format!("    {kind} {count}\n"));
            }
        }
        let parents = &self.subagent_unknown;
        out.push_str("  subagent unknown by parent:\n");
        for (label, count) in [
            ("parent strong", parents.parent_strong),
            ("parent answered", parents.parent_answered),
            ("parent unknown", parents.parent_unknown),
            ("no parent", parents.no_parent),
        ] {
            out.push_str(&counted_line(label, count));
        }
        out.push_str(&format!(
            "  parent link not captured: {}\n",
            parents.not_captured
        ));
        if self.unmatched_checks.is_empty() {
            out.push_str("  unmatched check commands: none recorded\n");
        } else {
            out.push_str("  unmatched check commands (top 5, tasks per entry):\n");
            for (entry, count) in &self.unmatched_checks {
                out.push_str(&counted_line(entry, *count));
            }
        }
        let classifier = match self.classifier.cost {
            Some(cost) => cost.to_string(),
            None => unknown_cost(&self.classifier.unpriced_models),
        };
        out.push_str(&format!(
            "  classifier: {} call(s), {classifier}\n",
            self.classifier.calls
        ));
        out.push_str(&format!(
            "  classifier calls kept for training: {} parsed\n",
            self.classifier.captured
        ));
        out.push_str(&format!(
            "  cache rebuilt after a model switch: {} token(s) written\n",
            self.cache_rebuild_tokens
        ));
        out.push_str(&self.exploration.render());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_core::orchestration::ModelPrice;
    use greenlift_ledger::RouterTaskRow;

    fn pricing() -> PriceTable {
        PriceTable {
            version: "2026-10".into(),
            models: vec![ModelPrice {
                ids: vec!["claude-haiku-5-5".into()],
                input: 1_000_000,
                output: 5_000_000,
                cache_read: 100_000,
                cache_write_5m: 1_250_000,
                cache_write_1h: 2_000_000,
                fast_input: None,
                fast_output: None,
            }],
        }
    }

    fn task(id: &str, outcome: &str) -> RouterTaskRow {
        RouterTaskRow {
            task_id: id.into(),
            agent_id: None,
            started_at: "2026-10-07T10:00:00Z".into(),
            ended_at: None,
            class: None,
            outcome: outcome.into(),
            outcome_rank: 0,
            completed_at_end: None,
            outcome_uncorrected: None,
            inferred: vec![],
            files: vec![],
            escalations: 0,
            exhausted: false,
            turns: 1,
            explicit_quote: None,
            outcome_source: Some("own".into()),
            checks: vec![],
            parent_task_id: None,
            parent_link_recorded: false,
            unmatched_checks: vec![],
        }
    }

    fn usage(task: &str, step: u32, model: &str, source: &str, cache_write: u64) -> RouterUsageRow {
        RouterUsageRow {
            task_id: task.into(),
            turn_id: Some("u".into()),
            step,
            agent_id: None,
            source: source.into(),
            model: model.into(),
            input_tokens: 1_000_000,
            output_tokens: 0,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: cache_write,
            at: format!("2026-10-07T10:00:0{step}Z"),
        }
    }

    fn window() -> RouterWindow {
        RouterWindow {
            tasks: vec![
                ("routed-1".into(), task("a", "completed_verified")),
                ("routed-1".into(), task("b", "corrected")),
                ("held-1".into(), task("c", "completed_accepted")),
                ("shadow-1".into(), task("d", "unknown")),
            ],
            usage: vec![
                (
                    "routed-1".into(),
                    usage("a", 0, "claude-haiku-5-5", "step", 0),
                ),
                (
                    "routed-1".into(),
                    usage("a", 1, "claude-haiku-5-5", "classifier", 0),
                ),
                (
                    "held-1".into(),
                    usage("c", 0, "claude-haiku-5-5", "step", 0),
                ),
                (
                    "held-1".into(),
                    usage("c", 1, "claude-opus-5-5", "step", 500),
                ),
            ],
            decisions: vec![
                ("routed-1".into(), false, true),
                ("held-1".into(), true, false),
                ("shadow-1".into(), false, false),
            ],
        }
    }

    #[test]
    fn a_priced_arm_has_a_cost_per_completed_task_and_an_unpriced_one_is_unknown() {
        let report = session_routing(&window(), &pricing(), ExplorationReport::default());
        let routed = &report.arms[0];
        assert_eq!(
            (routed.arm, routed.sessions, routed.tasks),
            ("routed", 1, 2)
        );
        assert_eq!(routed.completed, 1);
        // Two rows of a million input tokens at $1/Mtok, the classifier
        // call included, over one completed task.
        assert_eq!(
            routed.cost_per_completed_task,
            Some(MicroUsd::from_micros(2_000_000))
        );
        assert!(routed.interval.is_some());
        let held = &report.arms[1];
        assert_eq!(held.arm, "held_out");
        assert_eq!(held.cost, None);
        assert_eq!((held.excluded_sessions, held.priced_completed), (1, 0));
        assert_eq!(held.unpriced_models, vec!["claude-opus-5-5".to_string()]);
        let text = report.render();
        assert!(text.contains("API-equivalent estimate"), "{text}");
        assert!(
            text.contains("held out: 1 session(s), 1 task(s), 1 completed\n    cost per completed task unknown, no [[pricing.models]] entry for:\n      claude-opus-5-5\n"),
            "{text}"
        );
        assert!(!text.contains("excluded 1 session(s)"), "{text}");
        assert!(
            text.contains("routed: 1 session(s), 2 task(s), 1 completed\n    cost per completed task $2 (95% interval"),
            "{text}"
        );
    }

    #[test]
    fn counts_unknown_rate_classifier_and_rebuilds() {
        let report = session_routing(&window(), &pricing(), ExplorationReport::default());
        assert_eq!(
            (
                report.tasks,
                report.completed,
                report.corrected,
                report.unknown
            ),
            (4, 2, 1, 1)
        );
        assert_eq!(report.unknown_rate, Some(0.25));
        assert_eq!(report.classifier.calls, 1);
        assert_eq!(
            report.classifier.cost,
            Some(MicroUsd::from_micros(1_000_000))
        );
        // haiku → opus in the held-out session wrote 500 tokens.
        assert_eq!(report.cache_rebuild_tokens, 500);
        assert_eq!(report.arms[2].arm, "shadow");
        assert_eq!(report.arms[2].sessions, 1);
    }

    #[test]
    fn answered_is_reported_apart_and_is_not_unknown() {
        let mut fixture = window();
        let mut question = task("e", "answered");
        question.class = Some(greenlift_ledger::RouterClass {
            kind: "question".into(),
            difficulty: 1,
            scope: "file".into(),
            uncertainty: "low".into(),
            verifiable: false,
            confidence: 0.9,
        });
        fixture.tasks.push(("shadow-1".into(), question));
        fixture
            .tasks
            .push(("shadow-1".into(), task("f", "answered")));
        let report = session_routing(&fixture, &pricing(), ExplorationReport::default());
        assert_eq!((report.tasks, report.unknown, report.answered), (6, 1, 2));
        assert_eq!(report.unknown_rate, Some(1.0 / 6.0));
        assert_eq!(
            report.answered_by_class_kind,
            vec![("question".to_string(), 1), ("unclassified".to_string(), 1)]
        );
        let text = report.render();
        assert!(
            text.contains("  outcomes: 2 completed, 1 corrected, 1 unknown (unknown rate 17%)\n"),
            "{text}"
        );
        assert!(
            text.contains("  answered (no file edited; questions count unless backfilled): 2\n"),
            "{text}"
        );
        assert!(text.contains("  answered by class kind:\n    question 1\n"));
    }

    #[test]
    fn every_session_routing_line_fits_eighty_columns_with_four_digit_counts() {
        let mut report = session_routing(&window(), &pricing(), ExplorationReport::default());
        report.completed = 9999;
        report.corrected = 9999;
        report.unknown = 9999;
        report.answered = 9999;
        report.unknown_rate = Some(1.0);
        report.answered_by_class_kind = vec![("question".into(), 9999), ("review".into(), 9999)];
        let ids = ["gpt-6.1-sol", "qwen3.6:35b-a3b"];
        report.arms[0].excluded_sessions = 9999;
        report.arms[0].unpriced_models = ids.iter().map(|id| id.to_string()).collect();
        // An arm no session of which prices lists the same ids under its
        // unknown figure, one per line.
        let long = [
            "claude-opus-5-5-with-a-deliberately-long-alias",
            "gpt-6.1-sol",
        ];
        report.arms[1].cost = None;
        report.arms[1].cost_per_completed_task = None;
        report.arms[1].interval = None;
        report.arms[1].excluded_sessions = 9999;
        report.arms[1].unpriced_models = long.iter().map(|id| id.to_string()).collect();
        let text = report.render();
        for line in text.lines() {
            assert!(line.chars().count() <= 80, "{line}");
        }
        for id in ids.iter().chain(long.iter()) {
            assert!(text.contains(&format!("\n      {id}\n")), "{text}");
        }
        assert!(
            text.contains(
                "    excluded 9999 session(s) from cost, no [[pricing.models]] entry for:\n"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "    cost per completed task unknown, no [[pricing.models]] entry for:\n      claude-opus-5-5-with-a-deliberately-long-alias\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn an_unpriced_session_is_left_out_of_its_arms_cost_and_denominator() {
        let mut fixture = window();
        fixture
            .tasks
            .push(("routed-2".into(), task("e", "completed_verified")));
        fixture
            .usage
            .push(("routed-2".into(), usage("e", 0, "gpt-6.1-sol", "step", 0)));
        fixture.decisions.push(("routed-2".into(), false, true));
        let report = session_routing(&fixture, &pricing(), ExplorationReport::default());
        let routed = &report.arms[0];
        assert_eq!((routed.sessions, routed.tasks, routed.completed), (2, 3, 2));
        assert_eq!((routed.priced_completed, routed.excluded_sessions), (1, 1));
        assert_eq!(routed.unpriced_models, vec!["gpt-6.1-sol".to_string()]);
        assert_eq!(routed.cost, Some(MicroUsd::from_micros(2_000_000)));
        assert_eq!(
            routed.cost_per_completed_task,
            Some(MicroUsd::from_micros(2_000_000))
        );
        assert_eq!(
            routed.interval,
            Some([
                MicroUsd::from_micros(2_000_000),
                MicroUsd::from_micros(2_000_000)
            ])
        );
        let text = report.render();
        assert!(
            text.contains("  routed: 2 session(s), 3 task(s), 2 completed\n    cost per completed task $2 (95% interval $2 to $2)\n    excluded 1 session(s) from cost, no [[pricing.models]] entry for:\n      gpt-6.1-sol\n"),
            "{text}"
        );
    }

    #[test]
    fn a_priced_arm_with_no_completed_priced_task_says_so() {
        let mut fixture = window();
        fixture
            .tasks
            .push(("routed-2".into(), task("e", "completed_verified")));
        fixture
            .usage
            .push(("routed-2".into(), usage("e", 0, "gpt-6.1-sol", "step", 0)));
        fixture.decisions.push(("routed-2".into(), false, true));
        fixture.tasks[0].1.outcome = "corrected".into();
        let report = session_routing(&fixture, &pricing(), ExplorationReport::default());
        let routed = &report.arms[0];
        assert_eq!(
            (routed.priced_completed, routed.cost_per_completed_task),
            (0, None)
        );
        assert!(report.render().contains(
            "    cost per completed task none (no completed task among priced sessions)\n"
        ));
    }

    /// An unknown subagent task recorded with the parent link captured.
    fn linked_subagent(id: &str, parent: Option<&str>) -> RouterTaskRow {
        let mut row = task(id, "unknown");
        row.agent_id = Some(format!("agent-{id}"));
        row.parent_task_id = parent.map(str::to_string);
        row.parent_link_recorded = true;
        row
    }

    /// An unknown subagent task recorded before the parent link was captured.
    fn unlinked_subagent(id: &str, parent: Option<&str>) -> RouterTaskRow {
        RouterTaskRow {
            parent_link_recorded: false,
            ..linked_subagent(id, parent)
        }
    }

    #[test]
    fn unknown_subagent_tasks_are_bucketed_by_their_parents_outcome() {
        let mut fixture = window();
        fixture.tasks = vec![
            ("s".into(), task("strong", "completed_verified")),
            ("s".into(), task("accepted", "completed_accepted")),
            ("s".into(), task("corrected", "corrected")),
            ("s".into(), task("answer", "answered")),
            ("s".into(), task("unsure", "unknown")),
            ("s".into(), linked_subagent("c1", Some("strong"))),
            ("s".into(), linked_subagent("c2", Some("accepted"))),
            ("s".into(), linked_subagent("c3", Some("corrected"))),
            ("s".into(), linked_subagent("c4", Some("answer"))),
            ("s".into(), linked_subagent("c5", Some("unsure"))),
            ("s".into(), linked_subagent("c6", Some("outside-window"))),
            ("other".into(), linked_subagent("c7", Some("strong"))),
            ("s".into(), linked_subagent("c8", None)),
            ("s".into(), unlinked_subagent("c9", Some("strong"))),
            ("s".into(), unlinked_subagent("c10", None)),
        ];
        let buckets =
            session_routing(&fixture, &pricing(), ExplorationReport::default()).subagent_unknown;
        assert_eq!(
            (
                buckets.parent_strong,
                buckets.parent_answered,
                buckets.parent_unknown,
                buckets.no_parent,
                buckets.not_captured
            ),
            (3, 1, 3, 1, 2)
        );
    }

    #[test]
    fn the_parent_and_unmatched_lines_render_and_fit_eighty_columns() {
        let mut fixture = window();
        fixture
            .tasks
            .push(("s".into(), unlinked_subagent("c", None)));
        let mut report = session_routing(&fixture, &pricing(), ExplorationReport::default());
        let text = report.render();
        assert!(text.contains("  subagent unknown by parent:\n"), "{text}");
        assert!(text.contains("    parent strong 0\n"), "{text}");
        assert!(text.contains("    no parent 0\n"), "{text}");
        assert!(text.contains("  parent link not captured: 1\n"), "{text}");
        assert!(
            text.contains("  unmatched check commands: none recorded\n"),
            "{text}"
        );

        report.subagent_unknown.parent_strong = 9999;
        report.subagent_unknown.parent_answered = 9999;
        report.subagent_unknown.parent_unknown = 9999;
        report.subagent_unknown.no_parent = 9999;
        report.subagent_unknown.not_captured = 9999;
        report.unmatched_checks = vec![
            ("repo: make check".into(), 9999),
            (format!("{}: cargo nextest", "r".repeat(100)), 9999),
        ];
        let text = report.render();
        assert!(
            text.contains("  parent link not captured: 9999\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "  unmatched check commands (top 5, tasks per entry):\n    repo: make check 9999\n"
            ),
            "{text}"
        );
        assert!(!text.contains("none recorded"), "{text}");
        let long = text
            .lines()
            .find(|line| line.starts_with("    rrr"))
            .expect("the long entry is shown");
        assert!(long.ends_with("~ 9999"), "{long}");
        for line in text.lines().filter(|line| {
            line.starts_with("    ") || line.contains("parent") || line.contains("unmatched")
        }) {
            assert!(line.chars().count() <= 80, "{line}");
        }
    }

    #[test]
    fn the_interval_is_the_same_every_time() {
        let a = session_routing(&window(), &pricing(), ExplorationReport::default());
        let b = session_routing(&window(), &pricing(), ExplorationReport::default());
        assert_eq!(a, b);
    }

    fn explored(kind: &str, difficulty: u8, scope: &str, drawn: bool) -> ExplorationTask {
        spawned("new_task", kind, difficulty, scope, drawn)
    }

    fn spawned(
        relation: &str,
        kind: &str,
        difficulty: u8,
        scope: &str,
        drawn: bool,
    ) -> ExplorationTask {
        ExplorationTask {
            relation: relation.into(),
            kind: kind.into(),
            difficulty,
            scope: scope.into(),
            outcome: "completed_verified".into(),
            outcome_source: Some("own".into()),
            started_at: "2026-10-01T00:00:00Z".into(),
            drawn,
            undrawn: !drawn,
        }
    }

    fn now() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-10-11T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    #[test]
    fn exploration_rows_stay_within_80_columns_top_five_then_more() {
        let kinds = ["question", "edit", "debug", "design", "review"];
        let mut tasks = Vec::new();
        for (i, kind) in kinds.iter().enumerate() {
            for scope in ["cross-cutting", "local"] {
                for _ in 0..=i {
                    tasks.push(explored(kind, 5, scope, true));
                }
                tasks.push(explored(kind, 5, scope, false));
            }
        }
        let report = exploration(&tasks, None, now());
        assert_eq!(report.strata.len(), 5);
        assert_eq!(report.more, 5);
        // The busiest first.
        assert_eq!(report.strata[0].drawn, 5);
        let text = report.render();
        assert!(text.contains("    +5 more"), "{text}");
        let widest = text.lines().map(|l| l.chars().count()).max().unwrap();
        assert!(widest <= 80, "{widest} columns:\n{text}");
    }

    #[test]
    fn the_exploration_section_names_its_label_policy() {
        let tasks = vec![
            explored("question", 2, "local", true),
            explored("question", 2, "local", false),
        ];
        let report = exploration(&tasks, None, now());
        assert!(!report.strata.is_empty());
        let text = report.render();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[1].ends_with(';'), "{text}");
        assert_eq!(
            lines[2],
            "   an answered question counts as a positive unless backfilled; policy v2):"
        );
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["label_policy_version"], 2);
        let widest = lines.iter().map(|l| l.chars().count()).max().unwrap();
        assert!(widest <= 80, "{widest} columns:\n{text}");
    }

    #[test]
    fn a_stratum_with_no_draws_reads_no_projection_never_a_date() {
        let tasks = vec![explored("edit", 3, "local", false)];
        let report = exploration(&tasks, None, now());
        let text = report.render();
        assert!(
            text.contains("no projection: 0 of 20 drawn tasks"),
            "{text}"
        );
        assert!(!text.contains("projected 20"), "{text}");
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["strata"][0]["projection"]["state"], "no_draws");
        assert_eq!(json["strata"][0]["drawn"], 0);
        assert_eq!(json["strata"][0]["relation"], "new_task");
    }

    #[test]
    fn a_stratum_with_draws_projects_the_day_it_reaches_twenty() {
        let tasks: Vec<_> = (0..5).map(|_| explored("edit", 3, "local", true)).collect();
        let text = exploration(&tasks, None, now()).render();
        assert!(
            text.contains("5 of 20 drawn tasks, 20 projected 2026-11-10"),
            "{text}"
        );
    }

    #[test]
    fn strata_rows_name_their_relation_and_stay_within_80_columns() {
        // The longest label: the longest kind, band and scope, for a spawn.
        let mut tasks: Vec<_> = (0..3)
            .map(|_| spawned("subagent", "question", 5, "cross-cutting", true))
            .collect();
        tasks.push(spawned("subagent", "question", 5, "cross-cutting", false));
        tasks.push(explored("question", 5, "cross-cutting", false));
        let report = exploration(&tasks, None, now());
        assert_eq!(
            report
                .strata
                .iter()
                .map(|r| r.stratum.as_str())
                .collect::<Vec<_>>(),
            [
                "sub question d4-5 cross-cutting",
                "main question d4-5 cross-cutting"
            ]
        );
        assert_eq!(report.strata[0].relation, "subagent");
        let text = report.render();
        assert!(text.contains("sub = subagent spawn"), "{text}");
        // Worst-case widths: five-digit counts and 100% rates on the longest
        // label, with a projection line.
        let mut wide = report.clone();
        wide.strata[0].drawn = 99_999;
        wide.strata[0].drawn_rate = Some(1.0);
        wide.strata[0].undrawn = 99_999;
        wide.strata[0].undrawn_rate = Some(1.0);
        wide.strata[0].projection = Projection::On {
            date: "2026-12-31".into(),
            drawn: 19,
        };
        let text = wide.render();
        let widest = text.lines().map(|l| l.chars().count()).max().unwrap();
        assert!(widest <= 80, "{widest} columns:\n{text}");
    }
}
