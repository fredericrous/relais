//! The graded daily budget (fleet-orchestrator t28): the tick warns, then
//! moves sessions to a cheaper model, and stops only where the spend is real.
//!
//! One measure for every deployment: the ledger's priced cost of the
//! sessions the tick started (t23's `measure`). What differs is the budget
//! figure and what 100% does: a deployment that bills an API key (`real`)
//! writes t23's ceiling stop; one on a subscription (`notional`) stops
//! nothing. The step only rises within a UTC day, and a new day starts at
//! [`Step::Normal`]: that is the hysteresis.
//!
//! Pure decisions and the `budget.json` record. The tick in
//! `cli/orchestrator.rs` measures and acts; the drive pass reads the step.

use std::io;
use std::path::{Path, PathBuf};

use greenlift_core::fsutil::write_atomic_with_mode;
use serde::{Deserialize, Serialize};

use super::orchestrator;

/// `real` or `notional`: which spend the tick counts.
pub const SPEND_ENV: &str = "RELAIS_ORCHESTRATOR_SPEND";
/// The daily budget, in micro-USD (priced, whether billed or not).
pub const BUDGET_ENV: &str = "RELAIS_ORCHESTRATOR_DAILY_BUDGET_MICROS";
/// Read when [`BUDGET_ENV`] is unset: t23's name for the same figure.
pub const LEGACY_BUDGET_ENV: &str = orchestrator::CEILING_ENV;
/// The key whose presence means Claude Code bills tokens.
pub const API_KEY_ENV: &str = "ANTHROPIC_API_KEY";
/// t23's USD 25 a day, kept where the spend is real.
pub const DEFAULT_REAL_MICROS: i64 = orchestrator::DEFAULT_CEILING_MICROS;
/// USD 370 of priced tokens a day on a subscription host: the p90 of the
/// days with rows from 2026-11-24 to 2026-12-07 (ticket t28's Resolution).
pub const DEFAULT_NOTIONAL_MICROS: i64 = 370_000_000;

/// The thresholds, in basis points of the budget (to tune).
pub const WARN_BP: i64 = 7_000;
pub const DOWNSHIFT_BP: i64 = 8_500;
pub const DOWNSHIFT_ALL_BP: i64 = 9_500;
pub const OVER_BP: i64 = 10_000;

/// The cheaper model a downshift moves to.
pub const CHEAPER_MODEL: &str = "sonnet";
/// The model a held-back launch names explicitly.
pub const DEFAULT_MODEL: &str = "opus";
/// The relais tier ticket workers are capped at under a downshift.
pub const CAP_TIER: &str = "implementation";
/// The ticket session's environment variable carrying the cap.
pub const CAP_ENV: &str = "RELAIS_BUDGET_CAP";

/// Which spend the tick counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Billing {
    /// Billed per token (an API key): 100% stops.
    Real,
    /// A subscription: the price is notional, nothing stops on spend.
    Notional,
}

impl Billing {
    pub fn word(self) -> &'static str {
        match self {
            Self::Real => "real",
            Self::Notional => "notional",
        }
    }
}

/// The deployment as the tick reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployment {
    pub billing: Billing,
    /// False when [`SPEND_ENV`] named it.
    pub inferred: bool,
    pub budget_micros: i64,
    /// A line to print once a day: an environment value that did not parse.
    pub warnings: Vec<String>,
}

fn set(env: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    env(name).filter(|configured| !configured.trim().is_empty())
}

/// Reads the deployment from `env`, a lookup (no process environment in
/// tests). An unparsable value is a warning and the default: a typo in the
/// tick's environment must not stop or downshift anything.
pub fn deployment(env: &dyn Fn(&str) -> Option<String>) -> Deployment {
    let mut warnings = Vec::new();
    let inferred_billing = if set(env, API_KEY_ENV).is_some() {
        Billing::Real
    } else {
        Billing::Notional
    };
    let spend_kind = set(env, SPEND_ENV).map(|kind| kind.trim().to_ascii_lowercase());
    let (billing, inferred) = match spend_kind.as_deref() {
        None => (inferred_billing, true),
        Some("real") => (Billing::Real, false),
        Some("notional") => (Billing::Notional, false),
        Some(other) => {
            warnings.push(format!(
                "relais: warning: {SPEND_ENV}=\"{}\" is not real|notional; using {} (inferred)",
                orchestrator::sanitize_reason(other),
                inferred_billing.word()
            ));
            (inferred_billing, true)
        }
    };
    let default = match billing {
        Billing::Real => DEFAULT_REAL_MICROS,
        Billing::Notional => DEFAULT_NOTIONAL_MICROS,
    };
    let (name, raw) = match set(env, BUDGET_ENV) {
        Some(raw) => (BUDGET_ENV, Some(raw)),
        None => (LEGACY_BUDGET_ENV, set(env, LEGACY_BUDGET_ENV)),
    };
    let budget_micros = match raw {
        None => default,
        Some(text) => match text.trim().parse::<i64>() {
            Ok(micros) if micros >= 0 => micros,
            _ => {
                warnings.push(format!(
                    "relais: warning: {name}=\"{}\" is not a number of micro-USD; using {default} (USD {:.2})",
                    orchestrator::sanitize_reason(&text),
                    orchestrator::usd(default)
                ));
                default
            }
        },
    };
    Deployment {
        billing,
        inferred,
        budget_micros,
        warnings,
    }
}

/// How far into the day's budget the spend is.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    #[default]
    Normal,
    Warn,
    /// Ticket sessions and their relais workers launch on the cheaper model.
    Downshift,
    /// The driver and the large event model move as well.
    DownshiftAll,
    /// The budget is spent: a stop on `real`, nothing more on `notional`.
    Over,
}

impl Step {
    pub const ALL: [Step; 5] = [
        Step::Normal,
        Step::Warn,
        Step::Downshift,
        Step::DownshiftAll,
        Step::Over,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Warn => "warn",
            Self::Downshift => "downshift",
            Self::DownshiftAll => "downshift_all",
            Self::Over => "over",
        }
    }

    /// The step in a person's words, for the status line.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Warn => "warning, at 70%",
            Self::Downshift => "new tickets on sonnet, from 85%",
            Self::DownshiftAll => "driver and event runs on sonnet, from 95%",
            Self::Over => "spent, at 100%",
        }
    }

    /// The threshold, in basis points, at which the step starts.
    pub fn threshold_bp(self) -> i64 {
        match self {
            Self::Normal => 0,
            Self::Warn => WARN_BP,
            Self::Downshift => DOWNSHIFT_BP,
            Self::DownshiftAll => DOWNSHIFT_ALL_BP,
            Self::Over => OVER_BP,
        }
    }

    /// The `events.jsonl` kind of entering this step; none for `normal`.
    pub fn event_kind(self) -> Option<&'static str> {
        match self {
            Self::Normal => None,
            Self::Warn => Some("budget_warn"),
            Self::Downshift | Self::DownshiftAll | Self::Over => Some("budget_downshift"),
        }
    }

    /// Whether ticket launches move to the cheaper model.
    pub fn moves_tickets(self) -> bool {
        self >= Self::Downshift
    }

    /// Whether the driver and the large event model move too.
    pub fn moves_all(self) -> bool {
        self >= Self::DownshiftAll
    }
}

/// The spend as basis points of the budget; a zero budget is spent at once.
pub fn basis_points(spend: i64, budget: i64) -> i64 {
    if budget <= 0 {
        return if spend > 0 { OVER_BP } else { 0 };
    }
    let bp = i128::from(spend.max(0)) * 10_000 / i128::from(budget);
    i64::try_from(bp).unwrap_or(i64::MAX)
}

/// The step a spend reaches against a budget.
pub fn step_for(spend: i64, budget: i64) -> Step {
    let bp = basis_points(spend, budget);
    Step::ALL
        .into_iter()
        .rev()
        .find(|step| bp >= step.threshold_bp())
        .unwrap_or(Step::Normal)
}

/// `budget.json`: the day's step, and the day a warning was last printed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct State {
    /// UTC `YYYY-MM-DD`.
    pub day: String,
    pub step: Step,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warned: Option<String>,
}

/// What the stored state says for `day`, when it can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    /// No file: the first tick.
    Absent,
    Read(State),
    /// A torn or corrupt file: never read as `normal`.
    Unreadable(String),
}

/// The step after a measure, and the steps entered on the way (each one
/// event). Within a day the step only rises; a new day starts at `normal`.
/// An unreadable record reads as at least `downshift` (as its readers read
/// it) and enters nothing, so a torn file neither resets a step to `normal`
/// nor pages again.
pub fn advance(stored: &Stored, day: &str, measured: Step) -> (Step, Vec<Step>) {
    let base = match stored {
        Stored::Absent => Step::Normal,
        Stored::Read(state) if state.day == day => state.step,
        Stored::Read(_) => Step::Normal,
        Stored::Unreadable(_) => return (measured.max(Step::Downshift), Vec::new()),
    };
    let step = base.max(measured);
    let entered = Step::ALL
        .into_iter()
        .filter(|candidate| *candidate > base && *candidate <= step)
        .collect();
    (step, entered)
}

/// Whether a warning should print today, given the stored record.
pub fn warn_today(stored: &Stored, day: &str) -> bool {
    !matches!(stored, Stored::Read(State { warned: Some(warned), .. }) if warned == day)
}

pub fn state_path(state_dir: &Path) -> PathBuf {
    orchestrator::dir(state_dir).join("budget.json")
}

pub fn read_state(state_dir: &Path) -> Stored {
    match std::fs::read_to_string(state_path(state_dir)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Stored::Absent,
        Err(error) => Stored::Unreadable(error.to_string()),
        Ok(text) => match serde_json::from_str::<State>(&text) {
            Ok(state) => Stored::Read(state),
            Err(error) => Stored::Unreadable(error.to_string()),
        },
    }
}

/// The step for `day`, for a reader that does not measure (the drive pass,
/// the resume): today's stored step, else `normal`. An unreadable record
/// is read as a downshift, so a torn file never lifts a step it may hold.
pub fn current_step(state_dir: &Path, day: &str) -> Step {
    match read_state(state_dir) {
        Stored::Read(state) if state.day == day => state.step,
        Stored::Read(_) | Stored::Absent => Step::Normal,
        Stored::Unreadable(_) => Step::Downshift,
    }
}

/// Writes the record atomically (temp file, rename), private.
pub fn write_state(state_dir: &Path, state: &State) -> io::Result<()> {
    orchestrator::ensure_dir(state_dir)?;
    let text = serde_json::to_string(state).map_err(io::Error::other)?;
    write_atomic_with_mode(&state_path(state_dir), &text, Some(0o600))
}

/// What moves at the step after `step`, for a person reading the event.
pub fn next_move(step: Step, billing: Billing) -> &'static str {
    match (step, billing) {
        (Step::Normal, _) => "at 70%: a warning",
        (Step::Warn, _) => "at 85%: new ticket sessions and their relais workers run on sonnet",
        (Step::Downshift, _) => "at 95%: the driver and the large event model run on sonnet",
        (Step::DownshiftAll, Billing::Real) => "at 100%: the tick stops starting sessions",
        (Step::DownshiftAll, Billing::Notional) => {
            "at 100%: nothing more; spend does not stop a subscription host"
        }
        (Step::Over, Billing::Real) => "stopped; lift with: relais orchestrator start",
        (Step::Over, Billing::Notional) => "nothing more moves; spend is not stopped",
    }
}

/// The short line a pager can show as it is.
pub fn message(step: Step, pct: i64) -> String {
    match step {
        Step::Normal => format!("budget {pct}%"),
        Step::Warn => format!("budget {pct}%: warning"),
        Step::Downshift => format!("budget {pct}%: new tickets run on sonnet"),
        Step::DownshiftAll => format!("budget {pct}%: driver and event runs on sonnet"),
        Step::Over => format!("budget {pct}%: spent"),
    }
}

/// One `budget_warn` or `budget_downshift` line; none for `normal`, which
/// is never entered.
pub fn step_event(step: Step, spend: i64, deployment: &Deployment) -> Option<serde_json::Value> {
    let kind = step.event_kind()?;
    let pct = basis_points(spend, deployment.budget_micros) / 100;
    Some(serde_json::json!({
        "at": orchestrator::now_rfc3339(),
        "kind": kind,
        "step": step.word(),
        "spend_micros": spend,
        "budget_micros": deployment.budget_micros,
        "pct": pct,
        "usd": format!("{:.2}", orchestrator::usd(spend)),
        "billing": deployment.billing.word(),
        "message": message(step, pct),
        "next": next_move(step, deployment.billing),
    }))
}

/// A model floor a ticket or a map sets: never move below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModelFloor {
    Haiku,
    Sonnet,
    Opus,
}

impl ModelFloor {
    pub const NAMES: &'static str = "opus|sonnet|haiku";

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "opus" => Some(Self::Opus),
            "sonnet" => Some(Self::Sonnet),
            "haiku" => Some(Self::Haiku),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Opus => "opus",
            Self::Sonnet => "sonnet",
            Self::Haiku => "haiku",
        }
    }
}

/// The overrides one file's front matter sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Overrides {
    pub model_floor: Option<ModelFloor>,
    /// `budget_downshift = "never"`.
    pub never: bool,
}

/// The overrides in force for a ticket, each with the file that set it: a
/// ticket's key beats its map's, key by key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Resolved {
    pub floor: Option<(ModelFloor, String)>,
    pub never: Option<String>,
}

impl Resolved {
    pub fn of(ticket: Option<(&Overrides, &str)>, map: Option<(&Overrides, &str)>) -> Self {
        let floor = ticket
            .and_then(|(o, file)| o.model_floor.map(|floor| (floor, file.to_string())))
            .or_else(|| map.and_then(|(o, file)| o.model_floor.map(|f| (f, file.to_string()))));
        let never = ticket
            .filter(|(o, _)| o.never)
            .or_else(|| map.filter(|(o, _)| o.never))
            .map(|(_, file)| file.to_string());
        Self { floor, never }
    }

    /// The file that holds a move to [`CHEAPER_MODEL`] back, if one does.
    pub fn holds_back(&self) -> Option<&str> {
        if let Some(file) = &self.never {
            return Some(file);
        }
        match &self.floor {
            Some((floor, file)) if *floor > ModelFloor::Sonnet => Some(file),
            _ => None,
        }
    }
}

/// What a ticket launch passes at a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchChoice {
    /// `--model`; `None` is Claude Code's default.
    pub model: Option<&'static str>,
    /// `--budget-cap`.
    pub cap: Option<&'static str>,
    /// The file that held the step back: log `budget_downshift_skipped`.
    pub skipped_by: Option<String>,
}

/// The launch of a ticket at `step`, under its overrides.
pub fn ticket_launch(step: Step, overrides: &Resolved) -> LaunchChoice {
    if !step.moves_tickets() {
        return LaunchChoice {
            model: None,
            cap: None,
            skipped_by: None,
        };
    }
    match overrides.holds_back() {
        Some(file) => LaunchChoice {
            model: Some(DEFAULT_MODEL),
            cap: None,
            skipped_by: Some(file.to_string()),
        },
        None => LaunchChoice {
            model: Some(CHEAPER_MODEL),
            cap: Some(CAP_TIER),
            skipped_by: None,
        },
    }
}

/// Whether a model name is already the cheaper model or below it.
fn already_cheap(model: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    lower.contains("sonnet") || lower.contains("haiku")
}

/// The model of a large event run or a driver resume at `step`: `base`
/// below [`Step::DownshiftAll`], when it is already sonnet or haiku, or when
/// an override holds it, else [`CHEAPER_MODEL`]. Returns the model and the
/// file that held it back.
pub fn moved_model(step: Step, base: &str, overrides: &Resolved) -> (String, Option<String>) {
    if !step.moves_all() || already_cheap(base) {
        return (base.to_string(), None);
    }
    match overrides.holds_back() {
        Some(file) => (base.to_string(), Some(file.to_string())),
        None => (CHEAPER_MODEL.to_string(), None),
    }
}

/// Whether a session's report holds its ticket on the budget: `HELD
/// budget…`, as the ticket protocol words it.
pub fn held_on_budget(report: &str) -> bool {
    let text = report.trim_start();
    let text = text.strip_prefix("HELD").unwrap_or(text).trim_start();
    let text = text.strip_prefix(':').unwrap_or(text).trim_start();
    text.to_ascii_lowercase().starts_with("budget")
}

/// The median of `values` (the lower middle for an even count), if any.
pub fn median(values: &[i64]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    Some(sorted[(sorted.len() - 1) / 2])
}

/// One measured session's day spend, as the estimate reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSpend {
    pub session: String,
    /// Sessions are estimated from their own group first.
    pub group: SpendGroup,
    /// The priced part of its rows.
    pub micros: i64,
    /// False when its transcript could not be imported or a row has no
    /// price: its spend is then at least `micros`, not exactly.
    pub known: bool,
}

/// Where a measured session comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpendGroup {
    /// A ticket session of a launch record.
    Launch,
    /// One of the tick's own model runs.
    Run,
    /// A root session or a driver the tick resumed (t33). A resume stamp is
    /// no proof the session spent today, so an unknown one adds no estimate
    /// (it leaves the total a lower bound), and its spend, counted only from
    /// the resume, is no sample for another session's estimate.
    Resume,
}

impl SpendGroup {
    /// The word a stderr line names the group by.
    pub fn word(self) -> &'static str {
        match self {
            Self::Launch => "launch",
            Self::Run => "run",
            Self::Resume => "resume",
        }
    }

    /// Whether an unknown session of this group is estimated, and a known
    /// one a sample for the estimates.
    pub fn estimated(self) -> bool {
        match self {
            Self::Launch | Self::Run => true,
            Self::Resume => false,
        }
    }
}

/// The day's total with an estimate for each session whose cost is not
/// known: the median of the known sessions of its group that spent today,
/// else of every known session that spent, else nothing. A session counts
/// the larger of its priced part and its estimate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Estimated {
    pub total_micros: i64,
    /// The sessions an estimate was added for.
    pub estimated: Vec<String>,
    /// What the estimates added on top of the priced parts.
    pub estimate_micros: i64,
    /// Every session known: no estimate, and none left at a lower bound.
    pub all_known: bool,
}

pub fn with_estimates(sessions: &[SessionSpend]) -> Estimated {
    let spent = |group: Option<SpendGroup>| -> Vec<i64> {
        sessions
            .iter()
            .filter(|s| {
                s.known && s.micros > 0 && s.group.estimated() && group.is_none_or(|g| s.group == g)
            })
            .map(|s| s.micros)
            .collect()
    };
    let everyone = median(&spent(None));
    let mut out = Estimated {
        all_known: true,
        ..Estimated::default()
    };
    for session in sessions {
        out.total_micros = out.total_micros.saturating_add(session.micros);
        if session.known {
            continue;
        }
        out.all_known = false;
        if !session.group.estimated() {
            continue;
        }
        let Some(estimate) = median(&spent(Some(session.group))).or(everyone) else {
            continue;
        };
        let added = (estimate - session.micros).max(0);
        out.total_micros = out.total_micros.saturating_add(added);
        out.estimate_micros = out.estimate_micros.saturating_add(added);
        out.estimated.push(session.session.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spend(session: &str, group: SpendGroup, micros: i64, known: bool) -> SessionSpend {
        SessionSpend {
            session: session.into(),
            group,
            micros,
            known,
        }
    }

    #[test]
    fn a_resumed_session_is_never_estimated_nor_a_sample() {
        let alone = with_estimates(&[
            spend("l1", SpendGroup::Launch, 0, false),
            spend("r1", SpendGroup::Run, 300, true),
        ]);
        let with_resumes = with_estimates(&[
            spend("l1", SpendGroup::Launch, 0, false),
            spend("r1", SpendGroup::Run, 300, true),
            spend("s1", SpendGroup::Resume, 90_000, true),
            spend("s2", SpendGroup::Resume, 40, false),
        ]);
        assert_eq!(alone.estimate_micros, 300, "the run's median");
        assert_eq!(
            with_resumes.estimate_micros, 300,
            "a large resumed session moves no estimate"
        );
        assert_eq!(with_resumes.estimated, vec!["l1".to_string()]);
        assert_eq!(
            with_resumes.total_micros,
            alone.total_micros + 90_000 + 40,
            "its measured spend counts, an unknown one at its priced part"
        );
        assert!(
            !with_resumes.all_known,
            "an unknown resumed session leaves a lower bound"
        );
    }

    #[test]
    fn an_unknown_session_adds_its_groups_median_not_zero() {
        let out = with_estimates(&[
            spend("a", SpendGroup::Launch, 10, true),
            spend("b", SpendGroup::Launch, 30, true),
            spend("c", SpendGroup::Launch, 20, true),
            spend("r", SpendGroup::Run, 2, true),
            spend("x", SpendGroup::Launch, 0, false),
            spend("y", SpendGroup::Launch, 25, false),
        ]);
        // x adds the launch median (20); y's priced 25 already passes it.
        assert_eq!(out.total_micros, 10 + 30 + 20 + 2 + 20 + 25);
        assert_eq!(out.estimated, vec!["x".to_string(), "y".to_string()]);
        assert_eq!(out.estimate_micros, 20);
        assert!(!out.all_known);
    }

    #[test]
    fn a_group_with_no_sample_falls_back_to_every_session_then_nothing() {
        let out = with_estimates(&[
            spend("a", SpendGroup::Launch, 8, true),
            spend("r", SpendGroup::Run, 0, false),
        ]);
        assert_eq!(out.total_micros, 16);
        let alone = with_estimates(&[spend("r", SpendGroup::Run, 0, false)]);
        assert_eq!(alone.total_micros, 0);
        assert!(alone.estimated.is_empty());
        assert!(!alone.all_known);
        assert!(with_estimates(&[spend("a", SpendGroup::Launch, 1, true)]).all_known);
    }

    fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, configured)| configured.to_string())
        }
    }

    #[test]
    fn steps_start_at_their_thresholds() {
        let budget = 100_000_000;
        assert_eq!(step_for(69_999_999, budget), Step::Normal);
        assert_eq!(step_for(70_000_000, budget), Step::Warn);
        assert_eq!(step_for(84_999_999, budget), Step::Warn);
        assert_eq!(step_for(85_000_000, budget), Step::Downshift);
        assert_eq!(step_for(95_000_000, budget), Step::DownshiftAll);
        assert_eq!(step_for(100_000_000, budget), Step::Over);
        assert_eq!(step_for(i64::MAX, budget), Step::Over);
        assert_eq!(step_for(0, 0), Step::Normal);
        assert_eq!(step_for(1, 0), Step::Over);
    }

    #[test]
    fn a_step_only_rises_within_a_day_and_a_new_day_starts_at_normal() {
        let day = "2026-12-08";
        let (step, entered) = advance(&Stored::Absent, day, Step::Downshift);
        assert_eq!(step, Step::Downshift);
        assert_eq!(entered, vec![Step::Warn, Step::Downshift]);
        let stored = Stored::Read(State {
            day: day.into(),
            step,
            warned: None,
        });
        // A re-measure that reads lower keeps the step and pages nothing.
        assert_eq!(advance(&stored, day, Step::Warn), (Step::Downshift, vec![]));
        assert_eq!(
            advance(&stored, day, Step::Over),
            (Step::Over, vec![Step::DownshiftAll, Step::Over])
        );
        assert_eq!(
            advance(&stored, "2026-12-09", Step::Normal),
            (Step::Normal, vec![])
        );
    }

    #[test]
    fn a_torn_record_neither_resets_nor_pages() {
        let torn = Stored::Unreadable("eof".into());
        assert_eq!(advance(&torn, "d", Step::Warn), (Step::Downshift, vec![]));
        assert_eq!(advance(&torn, "d", Step::Over), (Step::Over, vec![]));
        let state = std::env::temp_dir().join(format!("relais-budget-torn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state); // absent on a first run
        orchestrator::ensure_dir(&state).expect("dir");
        std::fs::write(state_path(&state), "{\"day\":").expect("write");
        assert!(matches!(read_state(&state), Stored::Unreadable(_)));
        assert_eq!(current_step(&state, "2026-12-08"), Step::Downshift);
    }

    #[test]
    fn the_record_round_trips_and_is_private() {
        let state = std::env::temp_dir().join(format!("relais-budget-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state); // absent on a first run
        assert_eq!(read_state(&state), Stored::Absent);
        let record = State {
            day: "2026-12-08".into(),
            step: Step::DownshiftAll,
            warned: Some("2026-12-08".into()),
        };
        write_state(&state, &record).expect("write");
        assert_eq!(read_state(&state), Stored::Read(record));
        assert_eq!(current_step(&state, "2026-12-08"), Step::DownshiftAll);
        assert_eq!(current_step(&state, "2026-12-09"), Step::Normal);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(state_path(&state))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_warning_prints_once_a_day() {
        let stored = Stored::Read(State {
            day: "2026-12-08".into(),
            step: Step::Normal,
            warned: Some("2026-12-08".into()),
        });
        assert!(!warn_today(&stored, "2026-12-08"));
        assert!(warn_today(&stored, "2026-12-09"));
        assert!(warn_today(&Stored::Absent, "2026-12-08"));
    }

    #[test]
    fn billing_is_inferred_from_the_api_key_unless_named() {
        let local = deployment(&env_of(&[]));
        assert_eq!(local.billing, Billing::Notional);
        assert!(local.inferred);
        assert_eq!(local.budget_micros, DEFAULT_NOTIONAL_MICROS);
        let keyed = deployment(&env_of(&[(API_KEY_ENV, "sk-x")]));
        assert_eq!(keyed.billing, Billing::Real);
        assert_eq!(keyed.budget_micros, DEFAULT_REAL_MICROS);
        let named = deployment(&env_of(&[(API_KEY_ENV, "sk-x"), (SPEND_ENV, "notional")]));
        assert_eq!(named.billing, Billing::Notional);
        assert!(!named.inferred);
        let bad = deployment(&env_of(&[(SPEND_ENV, "free")]));
        assert_eq!(bad.billing, Billing::Notional);
        assert_eq!(
            bad.warnings,
            vec![format!(
                "relais: warning: {SPEND_ENV}=\"free\" is not real|notional; using notional (inferred)"
            )]
        );
        let shouted = deployment(&env_of(&[(SPEND_ENV, "Real")]));
        assert_eq!(shouted.billing, Billing::Real);
        assert!(shouted.warnings.is_empty());
    }

    #[test]
    fn the_budget_reads_the_new_name_then_the_old_then_the_default() {
        let both = deployment(&env_of(&[(BUDGET_ENV, "5"), (LEGACY_BUDGET_ENV, "7")]));
        assert_eq!(both.budget_micros, 5);
        let old = deployment(&env_of(&[(LEGACY_BUDGET_ENV, "7")]));
        assert_eq!(old.budget_micros, 7);
        let typo = deployment(&env_of(&[(BUDGET_ENV, "25usd")]));
        assert_eq!(typo.budget_micros, DEFAULT_NOTIONAL_MICROS);
        assert!(typo.warnings[0].contains(BUDGET_ENV));
    }

    #[test]
    fn every_step_event_is_one_line_under_512_bytes() {
        for billing in [Billing::Real, Billing::Notional] {
            let deployment = Deployment {
                billing,
                inferred: true,
                budget_micros: i64::MAX,
                warnings: Vec::new(),
            };
            for step in Step::ALL.into_iter().skip(1) {
                let line = serde_json::to_string(
                    &step_event(step, i64::MAX, &deployment).expect("entered"),
                )
                .expect("json");
                assert!(line.len() < 512, "{} bytes: {line}", line.len());
                assert!(!line.contains('\n'));
            }
        }
    }

    #[test]
    fn a_launch_moves_to_sonnet_from_85_percent_unless_held_back() {
        let none = Resolved::default();
        assert_eq!(ticket_launch(Step::Warn, &none).model, None);
        let moved = ticket_launch(Step::Downshift, &none);
        assert_eq!(moved.model, Some("sonnet"));
        assert_eq!(moved.cap, Some(CAP_TIER));
        assert_eq!(moved.skipped_by, None);
        let floor = Resolved::of(
            Some((
                &Overrides {
                    model_floor: Some(ModelFloor::Opus),
                    never: false,
                },
                "t1.md",
            )),
            None,
        );
        let held = ticket_launch(Step::Downshift, &floor);
        assert_eq!(held.model, Some("opus"));
        assert_eq!(held.cap, None);
        assert_eq!(held.skipped_by.as_deref(), Some("t1.md"));
        // A floor at or below the cheaper model holds nothing back.
        let low = Resolved::of(
            Some((
                &Overrides {
                    model_floor: Some(ModelFloor::Sonnet),
                    never: false,
                },
                "t1.md",
            )),
            None,
        );
        assert_eq!(ticket_launch(Step::Over, &low).model, Some("sonnet"));
    }

    #[test]
    fn a_tickets_key_beats_its_maps_key_by_key() {
        let map = Overrides {
            model_floor: Some(ModelFloor::Opus),
            never: true,
        };
        let ticket = Overrides {
            model_floor: Some(ModelFloor::Haiku),
            never: false,
        };
        let resolved = Resolved::of(Some((&ticket, "t.md")), Some((&map, "map.md")));
        assert_eq!(resolved.floor, Some((ModelFloor::Haiku, "t.md".into())));
        // The ticket sets no `budget_downshift`: the map's holds.
        assert_eq!(resolved.never.as_deref(), Some("map.md"));
        assert_eq!(resolved.holds_back(), Some("map.md"));
    }

    #[test]
    fn the_large_model_moves_at_95_percent_and_the_small_one_stays() {
        let none = Resolved::default();
        assert_eq!(moved_model(Step::Downshift, "opus", &none).0, "opus");
        assert_eq!(moved_model(Step::DownshiftAll, "opus", &none).0, "sonnet");
        assert_eq!(moved_model(Step::Over, "haiku", &none).0, "haiku");
        assert_eq!(
            moved_model(Step::Over, "claude-opus-5-5", &none).0,
            "sonnet"
        );
        let never = Resolved {
            floor: None,
            never: Some("map.md".into()),
        };
        assert_eq!(
            moved_model(Step::DownshiftAll, "opus", &never),
            ("opus".into(), Some("map.md".into()))
        );
    }

    #[test]
    fn a_budget_hold_is_read_from_the_report() {
        assert!(held_on_budget("HELD budget: the capped attempt failed"));
        assert!(held_on_budget("HELD: budget cap"));
        assert!(held_on_budget("budget"));
        assert!(!held_on_budget("HELD needs a secret"));
        assert!(!held_on_budget("DONE #12"));
    }

    #[test]
    fn the_median_is_the_lower_middle() {
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[5]), Some(5));
        assert_eq!(median(&[9, 1, 5, 3]), Some(3));
        assert_eq!(median(&[9, 1, 5]), Some(5));
    }
}
