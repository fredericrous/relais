use super::{Step, CAP_TIER, CHEAPER_MODEL, DEFAULT_MODEL};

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
pub(super) fn already_cheap(model: &str) -> bool {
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
