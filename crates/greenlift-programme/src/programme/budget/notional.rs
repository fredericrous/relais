use super::{in_force, parse_at, within_window, Cause, Lifted, Paged, Step, Stored, DAYS_KEPT};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use std::collections::BTreeMap;

/// The week's pace on a UTC day: the share of what is left of the week's
/// allowance that today may spend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    /// The Monday the week starts on.
    pub week_start: NaiveDate,
    /// What the week's earlier days spent, from `budget.json`'s totals.
    pub before_micros: i64,
    /// Today included: 7 on a Monday, 1 on a Sunday.
    pub days_left: i64,
    pub share_micros: i64,
}

/// The pace for `today`: `(week - before) / days left`, never below 0. A day
/// the tick did not record counts 0, so the first week is generous.
pub fn week_pace(days: &BTreeMap<String, i64>, today: NaiveDate, week_micros: i64) -> Pace {
    let from_monday = i64::from(today.weekday().num_days_from_monday());
    let week_start = today - Duration::days(from_monday);
    let before_micros = days
        .iter()
        .filter_map(|(day, micros)| {
            let day = NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
            (day >= week_start && day < today).then_some((*micros).max(0))
        })
        .fold(0_i64, i64::saturating_add);
    let days_left = 7 - from_monday;
    let share_micros = (week_micros.saturating_sub(before_micros)).max(0) / days_left;
    Pace {
        week_start,
        before_micros,
        days_left,
        share_micros,
    }
}

/// `days` with today's total set, never below what it recorded (a tick
/// that could not import a session reads lower), and the days older than
/// [`DAYS_KEPT`] dropped (by the key's date; an unparsable key is dropped).
pub fn record_day(
    days: &BTreeMap<String, i64>,
    today: NaiveDate,
    micros: i64,
) -> BTreeMap<String, i64> {
    let key = today.format("%Y-%m-%d").to_string();
    let micros = days
        .get(&key)
        .map_or(micros, |recorded| micros.max(*recorded));
    let oldest = today - Duration::days(DAYS_KEPT - 1);
    let mut kept: BTreeMap<String, i64> = days
        .iter()
        .filter(|(day, _)| {
            NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok_and(|day| day >= oldest && day < today)
        })
        .map(|(day, micros)| (day.clone(), *micros))
        .collect();
    kept.insert(key, micros);
    kept
}

/// What one notional tick decides (t34).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notional {
    /// The step in force: the larger of the two parts.
    pub step: Step,
    pub day_step: Step,
    pub window_step: Step,
    pub cause: Cause,
    /// The steps entered that page, each one event.
    pub entered: Vec<Step>,
    /// The step in force before, when the step fell: one `budget_lift`.
    pub fell_from: Option<Step>,
    pub window_paged: Option<Paged>,
    pub lifted: Option<Lifted>,
}

/// The notional step after a measure at `now`. The week pace's step only
/// rises within a UTC day, from the stored `day_step` (never from `step`,
/// which holds the window's part too); the window's is measured afresh and
/// falls as the window rolls. Steps entered above the step in force page,
/// except a window step re-entered at or below the highest window step
/// paged in the last 5 hours. A fall is one `budget_lift`, written at most
/// once per 5 hours for the same pair. An unreadable record reads as at
/// least a downshift and enters nothing, as on real spend.
pub fn advance_notional(
    stored: &Stored,
    day: &str,
    now: DateTime<Utc>,
    measured_day: Step,
    measured_window: Step,
) -> Notional {
    let cause_of = |day_step: Step, window_step: Step| {
        if window_step > day_step {
            Cause::Window
        } else {
            Cause::Week
        }
    };
    let state = match stored {
        Stored::Unreadable(_) => {
            let step = measured_day.max(measured_window).max(Step::Downshift);
            return Notional {
                step,
                day_step: measured_day,
                window_step: measured_window,
                cause: cause_of(measured_day, measured_window),
                entered: Vec::new(),
                fell_from: None,
                window_paged: None,
                lifted: None,
            };
        }
        Stored::Absent => None,
        Stored::Read(state) => Some(state),
    };
    let base_day = match state {
        Some(state) if state.day == day => state.day_step.unwrap_or(state.step),
        _ => Step::Normal,
    };
    let day_step = base_day.max(measured_day);
    let window_step = measured_window;
    let step = day_step.max(window_step);
    let cause = cause_of(day_step, window_step);
    let before = in_force(stored, day, now);
    let recent = |at: &str| parse_at(at).is_some_and(|at| within_window(at, now));
    let paged_before = state
        .and_then(|state| state.window_paged.clone())
        .filter(|paged| recent(&paged.at));
    let mut entered: Vec<Step> = Step::ALL
        .into_iter()
        .filter(|candidate| *candidate > before && *candidate <= step)
        .collect();
    if cause == Cause::Window {
        if let Some(paged) = &paged_before {
            entered.retain(|candidate| *candidate > paged.step);
        }
    }
    let window_paged = match entered.last() {
        Some(top) if cause == Cause::Window => Some(Paged {
            step: *top,
            at: now.to_rfc3339(),
        }),
        _ => paged_before,
    };
    let lifted_before = state
        .and_then(|state| state.lifted.clone())
        .filter(|lifted| recent(&lifted.at));
    let (fell_from, lifted) = if step < before {
        let repeat = lifted_before
            .as_ref()
            .is_some_and(|lifted| lifted.from == before && lifted.to == step);
        if repeat {
            (None, lifted_before)
        } else {
            (
                Some(before),
                Some(Lifted {
                    from: before,
                    to: step,
                    at: now.to_rfc3339(),
                }),
            )
        }
    } else {
        (None, lifted_before)
    };
    Notional {
        step,
        day_step,
        window_step,
        cause,
        entered,
        fell_from,
        window_paged,
        lifted,
    }
}
