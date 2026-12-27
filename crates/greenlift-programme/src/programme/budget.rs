//! The graded budget (fleet-orchestrator t28, t34): the tick warns, then
//! moves sessions to a cheaper model, and stops only where the spend is real.
//!
//! On real spend the budget is a UTC day's (t28). On a subscription
//! (`notional`) it follows the subscription's own limits (t34): a rolling
//! 5-hour window, whose step falls as the window rolls past the spend that
//! raised it, and a weekly allowance paced across the week's days, whose
//! step only rises within a UTC day. The larger of the two applies.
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

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};

use greenlift_core::fsutil::write_atomic_with_mode;
use serde::{Deserialize, Serialize};

use super::orchestrator;

mod launch_choice;
mod notional;

pub use launch_choice::*;
pub use notional::*;

/// `real` or `notional`: which spend the tick counts.
pub const SPEND_ENV: &str = "GREENLIFT_ORCHESTRATOR_SPEND";
/// The daily budget, in micro-USD (priced, whether billed or not).
pub const BUDGET_ENV: &str = "GREENLIFT_ORCHESTRATOR_DAILY_BUDGET_MICROS";
/// Read when [`BUDGET_ENV`] is unset: t23's name for the same figure.
pub const LEGACY_BUDGET_ENV: &str = orchestrator::CEILING_ENV;
/// The key whose presence means Claude Code bills tokens.
pub const API_KEY_ENV: &str = "ANTHROPIC_API_KEY";
/// t23's USD 25 a day, kept where the spend is real.
pub const DEFAULT_REAL_MICROS: i64 = orchestrator::DEFAULT_CEILING_MICROS;
/// The 5-hour window's budget on a subscription host, in micro-USD.
pub const WINDOW_ENV: &str = "GREENLIFT_ORCHESTRATOR_WINDOW_BUDGET_MICROS";
/// The week's allowance on a subscription host, in micro-USD.
pub const WEEKLY_ENV: &str = "GREENLIFT_ORCHESTRATOR_WEEKLY_BUDGET_MICROS";
/// USD 102: the p90 of the trailing 5-hour sums from 2026-11-24 to
/// 2026-12-08; the account-wide 429 onsets sat at a median of USD 109
/// (ticket t34's Resolution).
pub const DEFAULT_WINDOW_MICROS: i64 = 102_000_000;
/// USD 5026: the 9th of the 10 full weeks from 2026-09-21 (t34).
pub const DEFAULT_WEEKLY_MICROS: i64 = 5_026_000_000;
/// The window's length.
pub const WINDOW_SECS: i64 = 5 * 3600;
/// How many UTC days of totals `budget.json` keeps for the week's pace.
pub const DAYS_KEPT: i64 = 8;

/// The thresholds, in basis points of the budget (to tune).
pub const WARN_BP: i64 = 7_000;
pub const DOWNSHIFT_BP: i64 = 8_500;
pub const DOWNSHIFT_ALL_BP: i64 = 9_500;
pub const OVER_BP: i64 = 10_000;

/// The cheaper model a downshift moves to.
pub const CHEAPER_MODEL: &str = "sonnet";
/// The model a held-back launch names explicitly.
pub const DEFAULT_MODEL: &str = "opus";
/// The greenlift tier ticket workers are capped at under a downshift.
pub const CAP_TIER: &str = "implementation";
/// The ticket session's environment variable carrying the cap.
pub const CAP_ENV: &str = "GREENLIFT_BUDGET_CAP";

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

/// A subscription's two limits, in micro-USD (t34).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Windows {
    /// The rolling 5-hour window.
    pub window_micros: i64,
    /// The week, Monday 00:00 UTC to the next.
    pub week_micros: i64,
}

/// The deployment as the tick reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployment {
    pub billing: Billing,
    /// False when [`SPEND_ENV`] named it.
    pub inferred: bool,
    /// The UTC day's budget on real spend; 0 and unread on notional, whose
    /// figures are [`Deployment::windows`].
    pub budget_micros: i64,
    /// The budget a billed node's environment states and that parses;
    /// `None` when it states none, and on notional.
    pub stated_micros: Option<i64>,
    /// The subscription's limits; `Some` exactly on notional.
    pub windows: Option<Windows>,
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
                "greenlift: warning: {SPEND_ENV}=\"{}\" is not real|notional; using {} (inferred)",
                orchestrator::sanitize_reason(other),
                inferred_billing.word()
            ));
            (inferred_billing, true)
        }
    };
    let (name, raw) = match set(env, BUDGET_ENV) {
        Some(raw) => (BUDGET_ENV, Some(raw)),
        None => (LEGACY_BUDGET_ENV, set(env, LEGACY_BUDGET_ENV)),
    };
    if billing == Billing::Notional {
        if raw.is_some() {
            warnings.push(format!(
                "greenlift: warning: {name} is ignored on notional spend; set {WINDOW_ENV} or {WEEKLY_ENV}"
            ));
        }
        let (window_micros, window_warning) = positive(env, WINDOW_ENV, DEFAULT_WINDOW_MICROS);
        let (week_micros, week_warning) = positive(env, WEEKLY_ENV, DEFAULT_WEEKLY_MICROS);
        warnings.extend(window_warning.into_iter().chain(week_warning));
        let windows = Windows {
            window_micros,
            week_micros,
        };
        return Deployment {
            billing,
            inferred,
            budget_micros: 0,
            stated_micros: None,
            windows: Some(windows),
            warnings,
        };
    }
    let default = DEFAULT_REAL_MICROS;
    let mut stated_micros = None;
    let budget_micros = match raw {
        None => default,
        Some(text) => match text.trim().parse::<i64>() {
            Ok(micros) if micros >= 0 => {
                stated_micros = Some(micros);
                micros
            }
            _ => {
                warnings.push(format!(
                    "greenlift: warning: {name}=\"{}\" is not a number of micro-USD; using {default} (USD {:.2})",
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
        stated_micros,
        windows: None,
        warnings,
    }
}

/// A window figure from `env`: a positive number of micro-USD, else
/// `default` and the warning that says so (a zero window would be spent by
/// any spend).
fn positive(
    env: &dyn Fn(&str) -> Option<String>,
    name: &str,
    default: i64,
) -> (i64, Option<String>) {
    let Some(text) = set(env, name) else {
        return (default, None);
    };
    match text.trim().parse::<i64>() {
        Ok(micros) if micros > 0 => (micros, None),
        Ok(_) | Err(_) => (
            default,
            Some(format!(
                "greenlift: warning: {name}=\"{}\" is not a positive number of micro-USD; using {default} (USD {:.2})",
                orchestrator::sanitize_reason(&text),
                orchestrator::usd(default)
            )),
        ),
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
    /// Ticket sessions and their greenlift workers launch on the cheaper model.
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

/// `budget.json`: the step in force, and the day a warning was last
/// printed. On notional spend (t34) also the two parts of the step, when it
/// was written, the days' totals for the week's pace and the last window
/// page; a record without them (t28's) reads as before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct State {
    /// UTC `YYYY-MM-DD`.
    pub day: String,
    /// The step in force: what the drive pass and the resume read.
    pub step: Step,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warned: Option<String>,
    /// The week pace's step, which only rises within `day`; `step` when
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_step: Option<Step>,
    /// The 5-hour window's step at the write, which falls as spend rolls off.
    #[serde(default, skip_serializing_if = "is_normal")]
    pub window_step: Step,
    /// Which part set `step`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
    /// RFC 3339 time of the write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// Each UTC day's last measured total, [`DAYS_KEPT`] days.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub days: BTreeMap<String, i64>,
    /// The highest window step paged in its last 5 hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_paged: Option<Paged>,
    /// The last `budget_lift`, so a sum hovering at a threshold lifts once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifted: Option<Lifted>,
    /// The figure the day's step was last judged against, in micro-USD;
    /// absent (an older record) is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_micros: Option<i64>,
}

/// The figure a day's step is judged against, in micro-USD, and whose it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Figure {
    /// The shared control row's: today's lift, or the standing ceiling.
    Row(i64),
    /// This node's own: its environment, its local files or its week's pace.
    Own(i64),
}

impl Figure {
    pub fn micros(self) -> i64 {
        match self {
            Self::Row(micros) | Self::Own(micros) => micros,
        }
    }
}

/// The recorded figure that `figure` raises: the row's, above the one `day`'s
/// step was judged against. A node's own figure is never a raise, nor is
/// anything over a record that is unreadable, another day's or without one.
pub fn raised_from(stored: &Stored, day: &str, figure: Figure) -> Option<i64> {
    let Figure::Row(now) = figure else {
        return None;
    };
    match stored {
        Stored::Read(state) if state.day == day => state.limit_micros.filter(|was| now > *was),
        Stored::Read(_) | Stored::Absent | Stored::Unreadable(_) => None,
    }
}

fn is_normal(step: &Step) -> bool {
    *step == Step::Normal
}

/// A window step paged, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paged {
    pub step: Step,
    pub at: String,
}

/// A step fall written as `budget_lift`, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lifted {
    pub from: Step,
    pub to: Step,
    pub at: String,
}

/// Which limit a step comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cause {
    /// The UTC day's budget (real spend).
    #[serde(rename = "day")]
    Day,
    /// The rolling 5-hour window (notional).
    #[serde(rename = "5h")]
    Window,
    /// The week's pace: today's share of what is left (notional).
    #[serde(rename = "week")]
    Week,
}

impl Cause {
    /// The `window` key of an event.
    pub fn word(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Window => "5h",
            Self::Week => "week",
        }
    }

    /// What set the step, for `start`'s header.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Day => "the day's budget",
            Self::Window => "the 5-hour window",
            Self::Week => "the week's pace",
        }
    }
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

/// The step for `day` at `now`, for a reader that does not measure (the
/// drive pass, the resume). An unreadable record is read as a downshift, so
/// a torn file never lifts a step it may hold.
pub fn current_step(state_dir: &Path, day: &str, now: DateTime<Utc>) -> Step {
    in_force(&read_state(state_dir), day, now)
}

/// The step a stored record holds at `now`: today's `step`; an earlier
/// day's window step while that window has not rolled past its write (a
/// window raised at 23:00 survives midnight), and a downshift when its
/// time cannot be read; else `normal`.
pub fn in_force(stored: &Stored, day: &str, now: DateTime<Utc>) -> Step {
    match stored {
        Stored::Read(state) if state.day == day => state.step,
        Stored::Read(_) | Stored::Absent | Stored::Unreadable(_) => window_in_force(stored, now),
    }
}

/// The window step a stored record still holds at `now`: its window step
/// while the window has not rolled past its write, a downshift when its time
/// cannot be read or the record is unreadable, else `normal`.
pub fn window_in_force(stored: &Stored, now: DateTime<Utc>) -> Step {
    match stored {
        Stored::Read(state) if state.window_step > Step::Normal => {
            match state.at.as_deref().and_then(parse_at) {
                Some(at) if within_window(at, now) => state.window_step,
                Some(_) => Step::Normal,
                None => Step::Downshift,
            }
        }
        Stored::Read(_) | Stored::Absent => Step::Normal,
        Stored::Unreadable(_) => Step::Downshift,
    }
}

fn parse_at(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// Whether `at` is less than 5 hours before `now`.
fn within_window(at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - at < Duration::seconds(WINDOW_SECS)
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
        (Step::Warn, _) => "at 85%: new ticket sessions and their greenlift workers run on sonnet",
        (Step::Downshift, _) => "at 95%: the driver and the large event model run on sonnet",
        (Step::DownshiftAll, Billing::Real) => "at 100%: the tick stops starting sessions",
        (Step::DownshiftAll, Billing::Notional) => {
            "at 100%: nothing more; spend does not stop a subscription host"
        }
        (Step::Over, Billing::Real) => "stopped; lift with: greenlift orchestrator start",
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

/// One `budget_warn` or `budget_downshift` line on the UTC day's budget
/// (real spend); none for `normal`, which is never entered.
pub fn step_event(step: Step, spend: i64, deployment: &Deployment) -> Option<serde_json::Value> {
    let mut event = cause_event(
        step,
        Cause::Day,
        spend,
        deployment.budget_micros,
        deployment.billing,
    )?;
    let pct = basis_points(spend, deployment.budget_micros) / 100;
    event["message"] = message(step, pct).into();
    Some(event)
}

/// One `budget_warn` or `budget_downshift` line for a step `cause` entered
/// against `budget`, with a `window` key naming the cause.
pub fn cause_event(
    step: Step,
    cause: Cause,
    spend: i64,
    budget: i64,
    billing: Billing,
) -> Option<serde_json::Value> {
    let kind = step.event_kind()?;
    let pct = basis_points(spend, budget) / 100;
    Some(serde_json::json!({
        "at": orchestrator::now_rfc3339(),
        "kind": kind,
        "step": step.word(),
        "window": cause.word(),
        "spend_micros": spend,
        "budget_micros": budget,
        "pct": pct,
        "usd": format!("{:.2}", orchestrator::usd(spend)),
        "billing": billing.word(),
        "message": cause_message(step, cause, pct, spend, budget),
        "next": next_move(step, billing),
    }))
}

/// The pager's line for a step a notional limit entered, with its figures
/// and the step's own name.
pub fn cause_message(step: Step, cause: Cause, pct: i64, spend: i64, budget: i64) -> String {
    let what = match step {
        Step::Normal | Step::Warn => step.word().to_string(),
        Step::Downshift => "downshift; new tickets run on sonnet".into(),
        Step::DownshiftAll => "downshift_all; driver and event runs on sonnet".into(),
        Step::Over => "over; nothing stops on notional spend".into(),
    };
    let (spend, budget) = (orchestrator::usd(spend), orchestrator::usd(budget));
    match cause {
        Cause::Day => message(step, pct),
        Cause::Window => {
            format!("5-hour window {pct}% (USD {spend:.0} of {budget:.0}): {what}")
        }
        Cause::Week => {
            format!("weekly pace {pct}% of today's share (USD {spend:.0} of {budget:.0}): {what}")
        }
    }
}

/// The `budget_lift` line of a step that fell, information only, by `why`:
/// the window rolled past the spend that raised it (the week's part never
/// falls within a day, and only the window's carries past midnight), or a
/// person's new ceiling for the day measured the week's part again.
pub fn lift_event(from: Step, to: Step, why: Cause, billing: Billing) -> serde_json::Value {
    let message = lift_message(from, to, why);
    serde_json::json!({
        "at": orchestrator::now_rfc3339(),
        "kind": "budget_lift",
        "step": to.word(),
        "from": from.word(),
        "window": why.word(),
        "billing": billing.word(),
        "message": message,
    })
}

/// `5-hour window rolled: downshift -> warn`, or `new ceiling for today: …`.
pub fn lift_message(from: Step, to: Step, why: Cause) -> String {
    let why = match why {
        Cause::Window => "5-hour window rolled",
        Cause::Week | Cause::Day => "new ceiling for today",
    };
    format!("{why}: {} -> {}", from.word(), to.word())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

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
            ..State::default()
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
    fn only_a_row_figure_above_the_same_days_record_is_a_raise() {
        let record = |limit_micros| {
            Stored::Read(State {
                day: "2026-12-08".into(),
                limit_micros,
                ..State::default()
            })
        };
        let stored = record(Some(100));
        let raised = |stored: &Stored, figure| raised_from(stored, "2026-12-08", figure);
        assert_eq!(raised(&stored, Figure::Row(101)), Some(100));
        assert_eq!(raised(&stored, Figure::Row(100)), None);
        assert_eq!(raised(&stored, Figure::Row(99)), None);
        assert_eq!(raised(&stored, Figure::Own(101)), None);
        assert_eq!(raised_from(&stored, "2026-12-09", Figure::Row(101)), None);
        assert_eq!(raised(&record(None), Figure::Row(101)), None);
        assert_eq!(raised(&Stored::Absent, Figure::Row(101)), None);
        let torn = Stored::Unreadable("eof".into());
        assert_eq!(raised(&torn, Figure::Row(101)), None);
    }

    #[test]
    fn a_torn_record_neither_resets_nor_pages() {
        let torn = Stored::Unreadable("eof".into());
        assert_eq!(advance(&torn, "d", Step::Warn), (Step::Downshift, vec![]));
        assert_eq!(advance(&torn, "d", Step::Over), (Step::Over, vec![]));
        let state =
            std::env::temp_dir().join(format!("greenlift-budget-torn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state); // absent on a first run
        orchestrator::ensure_dir(&state).expect("dir");
        std::fs::write(state_path(&state), "{\"day\":").expect("write");
        assert!(matches!(read_state(&state), Stored::Unreadable(_)));
        assert_eq!(
            current_step(&state, "2026-12-08", at("2026-12-08T10:00:00Z")),
            Step::Downshift
        );
    }

    #[test]
    fn the_record_round_trips_and_is_private() {
        let state =
            std::env::temp_dir().join(format!("greenlift-budget-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state); // absent on a first run
        assert_eq!(read_state(&state), Stored::Absent);
        let record = State {
            day: "2026-12-08".into(),
            step: Step::DownshiftAll,
            warned: Some("2026-12-08".into()),
            ..State::default()
        };
        write_state(&state, &record).expect("write");
        assert_eq!(read_state(&state), Stored::Read(record));
        let now = at("2026-12-09T10:00:00Z");
        assert_eq!(current_step(&state, "2026-12-08", now), Step::DownshiftAll);
        assert_eq!(current_step(&state, "2026-12-09", now), Step::Normal);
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
            ..State::default()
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
        assert_eq!(
            local.windows,
            Some(Windows {
                window_micros: DEFAULT_WINDOW_MICROS,
                week_micros: DEFAULT_WEEKLY_MICROS,
            })
        );
        let keyed = deployment(&env_of(&[(API_KEY_ENV, "sk-x")]));
        assert_eq!(keyed.billing, Billing::Real);
        assert_eq!(keyed.budget_micros, DEFAULT_REAL_MICROS);
        assert_eq!(keyed.windows, None);
        let named = deployment(&env_of(&[(API_KEY_ENV, "sk-x"), (SPEND_ENV, "notional")]));
        assert_eq!(named.billing, Billing::Notional);
        assert!(!named.inferred);
        let bad = deployment(&env_of(&[(SPEND_ENV, "free")]));
        assert_eq!(bad.billing, Billing::Notional);
        assert_eq!(
            bad.warnings,
            vec![format!(
                "greenlift: warning: {SPEND_ENV}=\"free\" is not real|notional; using notional (inferred)"
            )]
        );
        let shouted = deployment(&env_of(&[(SPEND_ENV, "Real")]));
        assert_eq!(shouted.billing, Billing::Real);
        assert!(shouted.warnings.is_empty());
    }

    #[test]
    fn the_budget_reads_the_new_name_then_the_old_then_the_default() {
        let both = deployment(&env_of(&[
            (SPEND_ENV, "real"),
            (BUDGET_ENV, "5"),
            (LEGACY_BUDGET_ENV, "7"),
        ]));
        assert_eq!(both.budget_micros, 5);
        assert_eq!(both.stated_micros, Some(5));
        let old = deployment(&env_of(&[(SPEND_ENV, "real"), (LEGACY_BUDGET_ENV, "7")]));
        assert_eq!(old.budget_micros, 7);
        let typo = deployment(&env_of(&[(SPEND_ENV, "real"), (BUDGET_ENV, "25usd")]));
        assert_eq!(typo.budget_micros, DEFAULT_REAL_MICROS);
        assert!(typo.warnings[0].contains(BUDGET_ENV));
        assert_eq!(typo.stated_micros, None, "a typo states nothing");
    }

    #[test]
    fn notional_ignores_the_daily_budget_and_rejects_a_zero_window() {
        let set = deployment(&env_of(&[(LEGACY_BUDGET_ENV, "7")]));
        assert_eq!(
            set.warnings,
            vec![format!(
                "greenlift: warning: {LEGACY_BUDGET_ENV} is ignored on notional spend; set {WINDOW_ENV} or {WEEKLY_ENV}"
            )]
        );
        let zero = deployment(&env_of(&[(WINDOW_ENV, "0"), (WEEKLY_ENV, "-5")]));
        let windows = zero.windows.expect("notional");
        assert_eq!(windows.window_micros, DEFAULT_WINDOW_MICROS);
        assert_eq!(windows.week_micros, DEFAULT_WEEKLY_MICROS);
        assert_eq!(zero.warnings.len(), 2);
        assert!(zero.warnings[0].contains("not a positive number"));
        let named = deployment(&env_of(&[(WINDOW_ENV, "9"), (WEEKLY_ENV, "70")]));
        assert_eq!(
            named.windows,
            Some(Windows {
                window_micros: 9,
                week_micros: 70
            })
        );
        assert!(named.warnings.is_empty());
    }

    #[test]
    fn every_step_event_is_one_line_under_512_bytes() {
        for billing in [Billing::Real, Billing::Notional] {
            let deployment = Deployment {
                billing,
                inferred: true,
                budget_micros: i64::MAX,
                stated_micros: None,
                windows: None,
                warnings: Vec::new(),
            };
            for step in Step::ALL.into_iter().skip(1) {
                let line = serde_json::to_string(
                    &step_event(step, i64::MAX, &deployment).expect("entered"),
                )
                .expect("json");
                assert!(line.len() < 512, "{} bytes: {line}", line.len());
                assert!(!line.contains('\n'));
                for cause in [Cause::Window, Cause::Week] {
                    let line = serde_json::to_string(
                        &cause_event(step, cause, i64::MAX, i64::MAX, billing).expect("entered"),
                    )
                    .expect("json");
                    assert!(line.len() < 512, "{} bytes: {line}", line.len());
                }
            }
            let lift = serde_json::to_string(&lift_event(
                Step::Over,
                Step::Normal,
                Cause::Window,
                billing,
            ))
            .expect("json");
            assert!(lift.len() < 512, "{} bytes: {lift}", lift.len());
        }
    }

    fn at(text: &str) -> DateTime<Utc> {
        parse_at(text).expect("rfc3339")
    }

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("day")
    }

    fn after(stored: &Stored, now: &str, outcome: &Notional) -> Stored {
        let now = at(now);
        Stored::Read(State {
            day: now.format("%Y-%m-%d").to_string(),
            step: outcome.step,
            day_step: Some(outcome.day_step),
            window_step: outcome.window_step,
            cause: Some(outcome.cause),
            at: Some(now.to_rfc3339()),
            window_paged: outcome.window_paged.clone(),
            lifted: outcome.lifted.clone(),
            days: match stored {
                Stored::Read(state) => state.days.clone(),
                Stored::Absent | Stored::Unreadable(_) => BTreeMap::new(),
            },
            warned: None,
            limit_micros: None,
        })
    }

    #[test]
    fn the_window_step_falls_as_the_window_rolls_past_its_spend() {
        let window = 102_000_000;
        // 90 of 102 is 88%: downshift.
        let raised = advance_notional(
            &Stored::Absent,
            "2026-12-09",
            at("2026-12-09T10:00:00Z"),
            Step::Normal,
            step_for(90_000_000, window),
        );
        assert_eq!(raised.step, Step::Downshift);
        assert_eq!(raised.cause, Cause::Window);
        assert_eq!(raised.entered, vec![Step::Warn, Step::Downshift]);
        let stored = after(&Stored::Absent, "2026-12-09T10:00:00Z", &raised);
        // 15:01: the spend rolled off; the step falls, one lift.
        let rolled = advance_notional(
            &stored,
            "2026-12-09",
            at("2026-12-09T15:01:00Z"),
            Step::Normal,
            step_for(0, window),
        );
        assert_eq!(rolled.step, Step::Normal);
        assert_eq!(rolled.fell_from, Some(Step::Downshift));
        assert!(rolled.entered.is_empty());
        assert_eq!(
            lift_message(Step::Downshift, Step::Normal, Cause::Window),
            "5-hour window rolled: downshift -> normal"
        );
    }

    #[test]
    fn the_day_step_ratchets_from_its_own_part_not_the_window() {
        let stored = Stored::Read(State {
            day: "2026-12-09".into(),
            step: Step::Downshift,
            day_step: Some(Step::Warn),
            window_step: Step::Downshift,
            at: Some("2026-12-09T10:00:00+00:00".into()),
            ..State::default()
        });
        let next = advance_notional(
            &stored,
            "2026-12-09",
            at("2026-12-09T15:30:00Z"),
            Step::Normal,
            Step::Normal,
        );
        assert_eq!(next.day_step, Step::Warn, "the week's part holds");
        assert_eq!(next.step, Step::Warn, "the window's part fell");
        assert_eq!(next.cause, Cause::Week);
        assert_eq!(next.fell_from, Some(Step::Downshift));
        // A t28 record (no day_step) keeps its step as the day's part.
        let old = Stored::Read(State {
            day: "2026-12-09".into(),
            step: Step::Warn,
            ..State::default()
        });
        let kept = advance_notional(
            &old,
            "2026-12-09",
            at("2026-12-09T11:00:00Z"),
            Step::Normal,
            Step::Normal,
        );
        assert_eq!((kept.step, kept.fell_from), (Step::Warn, None));
    }

    #[test]
    fn a_window_step_re_entered_within_five_hours_pages_once() {
        let first = advance_notional(
            &Stored::Absent,
            "2026-12-09",
            at("2026-12-09T08:00:00Z"),
            Step::Normal,
            Step::Warn,
        );
        assert_eq!(first.entered, vec![Step::Warn]);
        let s1 = after(&Stored::Absent, "2026-12-09T08:00:00Z", &first);
        let fell = advance_notional(
            &s1,
            "2026-12-09",
            at("2026-12-09T09:00:00Z"),
            Step::Normal,
            Step::Normal,
        );
        assert_eq!(fell.fell_from, Some(Step::Warn));
        let s2 = after(&s1, "2026-12-09T09:00:00Z", &fell);
        // Two hours after its page: the warn applies, silently.
        let again = advance_notional(
            &s2,
            "2026-12-09",
            at("2026-12-09T10:00:00Z"),
            Step::Normal,
            Step::Warn,
        );
        assert_eq!(again.step, Step::Warn);
        assert!(again.entered.is_empty());
        let s3 = after(&s2, "2026-12-09T10:00:00Z", &again);
        // It falls again: the same pair within 5 hours lifts silently too.
        let fell_again = advance_notional(
            &s3,
            "2026-12-09",
            at("2026-12-09T10:30:00Z"),
            Step::Normal,
            Step::Normal,
        );
        assert_eq!(fell_again.step, Step::Normal);
        assert_eq!(fell_again.fell_from, None);
        // A higher step still pages.
        let s4 = after(&s3, "2026-12-09T10:30:00Z", &fell_again);
        let higher = advance_notional(
            &s4,
            "2026-12-09",
            at("2026-12-09T11:00:00Z"),
            Step::Normal,
            Step::Downshift,
        );
        assert_eq!(higher.entered, vec![Step::Downshift]);
        // Past 5 hours the warn pages again.
        let late = advance_notional(
            &s4,
            "2026-12-09",
            at("2026-12-09T13:30:00Z"),
            Step::Normal,
            Step::Warn,
        );
        assert_eq!(late.entered, vec![Step::Warn]);
    }

    #[test]
    fn a_window_raised_before_midnight_holds_until_it_rolls() {
        let carried = State {
            day: "2026-12-08".into(),
            step: Step::Downshift,
            day_step: Some(Step::Normal),
            window_step: Step::Downshift,
            at: Some("2026-12-08T23:00:00+00:00".into()),
            ..State::default()
        };
        let stored = Stored::Read(carried.clone());
        assert_eq!(
            in_force(&stored, "2026-12-09", at("2026-12-09T00:30:00Z")),
            Step::Downshift
        );
        assert_eq!(
            in_force(&stored, "2026-12-09", at("2026-12-09T04:01:00Z")),
            Step::Normal
        );
        let torn_at = Stored::Read(State {
            at: Some("yesterday".into()),
            ..carried
        });
        assert_eq!(
            in_force(&torn_at, "2026-12-09", at("2026-12-09T12:00:00Z")),
            Step::Downshift
        );
        // A new day's first tick: no page for a step already in force.
        let next = advance_notional(
            &stored,
            "2026-12-09",
            at("2026-12-09T00:30:00Z"),
            Step::Normal,
            Step::Downshift,
        );
        assert!(next.entered.is_empty());
        assert_eq!(next.step, Step::Downshift);
    }

    #[test]
    fn the_week_is_paced_across_its_days() {
        let mut days = BTreeMap::new();
        days.insert("2026-12-06".to_string(), 999_000_000); // last week's Sunday
        days.insert("2026-12-07".to_string(), 500_000_000);
        days.insert("2026-12-08".to_string(), 375_090_000);
        days.insert("2026-12-09".to_string(), 93_040_000); // today, not before
        let pace = week_pace(&days, day("2026-12-09"), 5_026_000_000);
        assert_eq!(pace.week_start, day("2026-12-07"));
        assert_eq!(pace.before_micros, 875_090_000);
        assert_eq!(pace.days_left, 5);
        assert_eq!(pace.share_micros, 830_182_000);
        let sunday = week_pace(&days, day("2026-12-13"), 5_026_000_000);
        assert_eq!(sunday.days_left, 1);
        let monday = week_pace(&days, day("2026-12-14"), 5_026_000_000);
        assert_eq!((monday.before_micros, monday.days_left), (0, 7));
    }

    #[test]
    fn a_spent_week_gives_a_zero_share_and_over_on_any_spend() {
        let mut days = BTreeMap::new();
        days.insert("2026-12-07".to_string(), 6_000_000_000);
        let pace = week_pace(&days, day("2026-12-09"), 5_026_000_000);
        assert_eq!(pace.share_micros, 0);
        assert_eq!(step_for(1, pace.share_micros), Step::Over);
        assert_eq!(step_for(0, pace.share_micros), Step::Normal);
    }

    #[test]
    fn the_days_kept_are_the_last_eight() {
        let mut days = BTreeMap::new();
        days.insert("2026-12-01".to_string(), 1);
        days.insert("2026-12-02".to_string(), 2);
        days.insert("garbage".to_string(), 3);
        days.insert("2026-12-09".to_string(), 4);
        let kept = record_day(&days, day("2026-12-09"), 9);
        assert_eq!(
            kept.into_iter().collect::<Vec<_>>(),
            vec![("2026-12-02".to_string(), 2), ("2026-12-09".to_string(), 9)]
        );
        // A lower re-measure (a session not imported) never lowers the day.
        let mut today = BTreeMap::new();
        today.insert("2026-12-09".to_string(), 50);
        assert_eq!(
            record_day(&today, day("2026-12-09"), 20).get("2026-12-09"),
            Some(&50)
        );
    }

    #[test]
    fn a_torn_record_on_notional_neither_resets_nor_pages() {
        let torn = Stored::Unreadable("eof".into());
        let next = advance_notional(
            &torn,
            "d",
            at("2026-12-09T10:00:00Z"),
            Step::Warn,
            Step::Normal,
        );
        assert_eq!(next.step, Step::Downshift);
        assert!(next.entered.is_empty());
        assert_eq!(next.fell_from, None);
    }

    #[test]
    fn a_t28_record_reads_unchanged() {
        let text = r#"{"day":"2026-12-08","step":"downshift_all"}"#;
        let state: State = serde_json::from_str(text).expect("old record");
        assert_eq!(state.step, Step::DownshiftAll);
        assert_eq!(state.day_step, None);
        assert_eq!(state.window_step, Step::Normal);
        assert_eq!(serde_json::to_string(&state).expect("json"), text);
    }

    #[test]
    fn notional_messages_name_their_window_and_figures() {
        assert_eq!(
            cause_message(Step::Downshift, Cause::Window, 87, 89_000_000, 102_000_000),
            "5-hour window 87% (USD 89 of 102): downshift; new tickets run on sonnet"
        );
        assert_eq!(
            cause_message(Step::Warn, Cause::Week, 72, 598_000_000, 830_000_000),
            "weekly pace 72% of today's share (USD 598 of 830): warn"
        );
        let event = lift_event(
            Step::Downshift,
            Step::Warn,
            Cause::Window,
            Billing::Notional,
        );
        assert_eq!(event["kind"], "budget_lift");
        assert_eq!(event["window"], "5h");
        assert_eq!(event["message"], "5-hour window rolled: downshift -> warn");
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
