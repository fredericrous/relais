//! The values the programme modules exchange.

/// Where a ticket stands in its own file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Open,
    Closed,
    OutOfScope,
}

impl Status {
    pub const NAMES: &'static str = "open, closed, out-of-scope";

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "open" => Some(Self::Open),
            "closed" => Some(Self::Closed),
            "out-of-scope" => Some(Self::OutOfScope),
            _ => None,
        }
    }
}

/// What kind of decision a ticket resolves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TicketType {
    Research,
    Prototype,
    Grilling,
    Task,
}

impl TicketType {
    pub const NAMES: &'static str = "research, prototype, grilling, task";

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "research" => Some(Self::Research),
            "prototype" => Some(Self::Prototype),
            "grilling" => Some(Self::Grilling),
            "task" => Some(Self::Task),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Research => "research",
            Self::Prototype => "prototype",
            Self::Grilling => "grilling",
            Self::Task => "task",
        }
    }
}

/// Whether a ticket can be worked without the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Afk,
    Hitl,
}

impl Mode {
    pub const NAMES: &'static str = "afk, hitl";

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "afk" => Some(Self::Afk),
            "hitl" => Some(Self::Hitl),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Afk => "afk",
            Self::Hitl => "hitl",
        }
    }
}

/// The lane a map or a ticket asks for: factory work (on the tooling that
/// runs the programmes) starts ahead of the rest, and `normal` lets a
/// ticket leave its map's lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    Factory,
    Normal,
}

impl Lane {
    /// The words `lane` takes, as a refusal names them.
    pub const NAMES: &'static str = "\"factory\" or \"normal\"";

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "factory" => Some(Self::Factory),
            "normal" => Some(Self::Normal),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Factory => "factory",
            Self::Normal => "normal",
        }
    }

    /// The lane `ticket` of `map` is in: the ticket's own, else the map's,
    /// else normal.
    pub fn of(ticket: &Ticket, map: &MapDoc) -> Self {
        ticket.lane.or(map.lane).unwrap_or(Self::Normal)
    }
}

/// Where a ticket's `place` key says it must run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Never in a cluster actor.
    Mac,
}

impl Place {
    /// The words `place` takes, as a refusal names them.
    pub const NAMES: &'static str = "\"mac\"";

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "mac" => Some(Self::Mac),
            _ => None,
        }
    }
}

/// One decision ticket, as its file states it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    /// The file stem.
    pub id: String,
    /// The `# ` heading.
    pub name: String,
    pub kind: TicketType,
    pub mode: Mode,
    pub status: Status,
    pub blocked_by: Vec<String>,
    /// The outside releases it waits for (`waits_on`).
    pub waits_on: Vec<crate::programme::waits::Wait>,
    /// `None` when the file does not say: the map's own repository.
    pub repos: Option<Vec<String>>,
    pub has_question: bool,
    pub has_look_at: bool,
    pub has_answer_looks_like: bool,
    /// The first word under `## Look at` naming a temporary path (`/tmp`,
    /// `/private/tmp`, `$TMPDIR`), with its 1-based line.
    pub look_at_tmp: Option<(usize, String)>,
    /// A `Before-count:` line under `## Look at`: the measure's before
    /// window is recorded in the ticket.
    pub has_before_count: bool,
    pub has_resolution: bool,
    /// The reason on a `held:` line under the ticket's own `## Handoff`:
    /// the frontier keeps the ticket off until a person removes the line.
    pub handoff_held: Option<String>,
    /// `held_on`: the tickets whose closing lifts this ticket's hold, by
    /// themselves, with no edit to this one.
    pub held_on: Vec<TicketRef>,
    /// `held_until`: the day by which a hold is reviewed; `None` takes the
    /// default, [`HOLD_REVIEW_DAYS`] after the hold's commit.
    pub held_until: Option<chrono::NaiveDate>,
    /// The one-line decision a closed ticket's Resolution states: its
    /// `gist:` line, else its first line that is not `decided-by:`.
    pub gist: Option<String>,
    pub status_line: usize,
    pub blocked_by_line: usize,
    pub waits_on_line: usize,
    pub repos_line: usize,
    /// The calendar day a `task` ticket is due; `None` when unset.
    pub due: Option<chrono::NaiveDate>,
    /// The line of `due`, kept beside the other `*_line` fields; meaningful
    /// only when `due` is `Some` (an unset key falls back to line 2, as
    /// `key_line` does for every key).
    pub due_line: usize,
    pub heading_line: usize,
    /// The map's goal ids this ticket serves (`serves`); `None` when unset.
    pub serves: Option<Vec<String>>,
    pub serves_line: usize,
    /// What every step of the ticket must keep true (`invariant`), read by
    /// its plan and implementation reviews.
    pub invariant: Option<String>,
    /// `repairs_main`: the ticket repairs a red main, so the main-red guard
    /// lets it launch while main is red.
    pub repairs_main: bool,
    /// `model_floor` and `budget_downshift` (t28): what a budget downshift
    /// may not move.
    pub overrides: crate::programme::budget::Overrides,
    /// `lane`; `None` when unset, and the map's then holds ([`Lane::of`]).
    pub lane: Option<Lane>,
    /// `place`; `None` when unset, and the drive then picks the place.
    pub place: Option<Place>,
}

impl Ticket {
    /// Whether anything holds the ticket by its own words: a `held:` line
    /// or a `held_on` entry, closed or not.
    pub fn has_hold(&self) -> bool {
        self.handoff_held.is_some() || !self.held_on.is_empty()
    }

    /// Whether its `held:` reason waits on the person (`person: …`).
    pub fn holds_for_person(&self) -> bool {
        self.handoff_held.as_deref().is_some_and(|reason| {
            reason
                .get(..PERSON_HOLD.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(PERSON_HOLD))
        })
    }
}

/// Where a programme map stands, from its optional front matter. A map
/// without front matter has no `MapStatus`: it is legacy, and runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapStatus {
    Proposed,
    Approved,
    Standing,
    Abandoned,
    Done,
}

impl MapStatus {
    /// Every status, in the order the front matter documents them.
    pub const ALL: [MapStatus; 5] = [
        Self::Proposed,
        Self::Approved,
        Self::Standing,
        Self::Abandoned,
        Self::Done,
    ];

    /// The status words, comma-separated, as `check` lists them.
    pub fn names() -> String {
        Self::ALL.map(Self::as_str).join(", ")
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.as_str() == text)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Approved => "approved",
            Self::Standing => "standing",
            Self::Abandoned => "abandoned",
            Self::Done => "done",
        }
    }
}

/// Why a claim on a ticket of a map is refused before anything is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimRefusal {
    Proposed,
    Abandoned,
    InvalidStatus,
}

/// The map's front matter: absent (legacy, runs), present but invalid
/// (authorises nothing), or read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MapMetadata {
    #[default]
    Legacy,
    Invalid,
    Set {
        status: MapStatus,
        approved: Option<chrono::NaiveDate>,
    },
}

/// Days a hold stands before it is reviewed, counted from the commit that
/// last changed it, when the ticket writes no `held_until`.
pub const HOLD_REVIEW_DAYS: i64 = 7;

/// The prefix of a `held:` reason that waits on the person: such a hold is
/// reviewed at once.
pub const PERSON_HOLD: &str = "person:";

/// A ticket of any repository under the root, `<repo>:<slug>/<id>` as a
/// plan's `ticket:` writes it (`id` is the file stem).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TicketRef {
    pub repo: String,
    pub slug: String,
    pub id: String,
}

impl TicketRef {
    /// `<repo>:<slug>/<id>`.
    pub fn label(&self) -> String {
        format!("{}:{}/{}", self.repo, self.slug, self.id)
    }

    /// A ticket key read from its text; `None` for anything else, a day
    /// included.
    pub fn parse(text: &str) -> Option<Self> {
        let (repo, rest) = text.split_once(':')?;
        let (slug, id) = rest.split_once('/')?;
        let word = |part: &str| {
            !part.is_empty()
                && !part.contains("..")
                && part != "."
                && !part.contains(['/', ':', '\\'])
                && !part.chars().any(char::is_whitespace)
        };
        (word(repo) && word(slug) && word(id)).then(|| Self {
            repo: repo.to_string(),
            slug: slug.to_string(),
            id: id.to_string(),
        })
    }
}

/// When a map's pause lifts: on a day, or when a ticket reads closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Until {
    /// Lifted on this day.
    Date(chrono::NaiveDate),
    /// Lifted when `docs/programmes/<slug>/<id>.md` of `repo` reads
    /// `status = "closed"` on its origin.
    Ticket(TicketRef),
}

impl Until {
    /// `2026-12-20` or `<repo>:<slug>/<id>`: how the key and `list` write it.
    pub fn label(&self) -> String {
        match self {
            Self::Date(day) => day.format("%Y-%m-%d").to_string(),
            Self::Ticket(ticket) => ticket.label(),
        }
    }

    /// `until` read from the key's text: a `YYYY-MM-DD` day, or a ticket
    /// key `<repo>:<slug>/<id>` as a plan's `ticket:` writes it.
    pub fn parse(text: &str) -> Option<Self> {
        if let Ok(day) = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d") {
            return (day.format("%Y-%m-%d").to_string() == text).then_some(Self::Date(day));
        }
        TicketRef::parse(text).map(Self::Ticket)
    }
}

/// A map's `pause = { reason, until }` key: the programme is not driven
/// until `until` lifts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pause {
    pub reason: String,
    pub until: Until,
}

/// The parts of `map.md` the commands read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapDoc {
    pub pause: Option<Pause>,
    /// `charter_tickets`: the ticket count at approval. A drive pass starts
    /// nothing while the map holds more than twice this many ticket files.
    pub charter_tickets: Option<u32>,
    pub destination: String,
    pub decisions: String,
    pub out_of_scope: String,
    /// The `## Goal anchor` items; `None` when the map has no such section.
    pub goal_anchor: Option<Vec<AnchorItem>>,
    pub metadata: MapMetadata,
    /// `model_floor` and `budget_downshift` for every ticket of the map
    /// (t28); a ticket's own key beats it.
    pub overrides: crate::programme::budget::Overrides,
    /// `lane` for every ticket of the map; a ticket's own key beats it.
    pub lane: Option<Lane>,
}

impl MapDoc {
    /// The map's status when its front matter is valid.
    pub fn status(&self) -> Option<MapStatus> {
        match self.metadata {
            MapMetadata::Set { status, .. } => Some(status),
            MapMetadata::Legacy | MapMetadata::Invalid => None,
        }
    }

    /// Whether the programme's tickets are selected and listed as ready:
    /// approved, standing, or a legacy map with no front matter.
    pub fn runnable(&self) -> bool {
        match self.metadata {
            MapMetadata::Legacy => true,
            MapMetadata::Invalid => false,
            MapMetadata::Set { status, .. } => match status {
                MapStatus::Approved | MapStatus::Standing => true,
                MapStatus::Proposed | MapStatus::Abandoned | MapStatus::Done => false,
            },
        }
    }

    /// The one rule for claiming a ticket: proposed and abandoned maps and
    /// invalid metadata refuse; a done map is a record and does not.
    pub fn claim_refusal(&self) -> Option<ClaimRefusal> {
        match self.metadata {
            MapMetadata::Legacy => None,
            MapMetadata::Invalid => Some(ClaimRefusal::InvalidStatus),
            MapMetadata::Set { status, .. } => match status {
                MapStatus::Proposed => Some(ClaimRefusal::Proposed),
                MapStatus::Abandoned => Some(ClaimRefusal::Abandoned),
                MapStatus::Approved | MapStatus::Standing | MapStatus::Done => None,
            },
        }
    }

    /// `legacy`, `invalid`, or the status word: what `list` prints.
    pub fn status_label(&self) -> &'static str {
        match self.metadata {
            MapMetadata::Legacy => "legacy",
            MapMetadata::Invalid => "invalid",
            MapMetadata::Set { status, .. } => status.as_str(),
        }
    }

    /// Whether the map's front matter is present but invalid.
    pub fn is_invalid(&self) -> bool {
        matches!(self.metadata, MapMetadata::Invalid)
    }

    /// Whether the map is proposed and so awaits approval.
    pub fn awaits_approval(&self) -> bool {
        match self.metadata {
            MapMetadata::Legacy | MapMetadata::Invalid => false,
            MapMetadata::Set { status, .. } => match status {
                MapStatus::Proposed => true,
                MapStatus::Approved
                | MapStatus::Standing
                | MapStatus::Abandoned
                | MapStatus::Done => false,
            },
        }
    }
}

/// One thing wrong, with the file (relative to the programme directory)
/// and the 1-based line it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub file: String,
    pub line: usize,
    pub message: String,
}

pub const MAP_FILE: &str = "map.md";

/// What a `## Goal anchor` item states, from its id's letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorKind {
    /// `G<n>`: a goal, the only kind a ticket may serve.
    Goal,
    /// `N<n>`: what the programme will not build.
    NonGoal,
    /// `S<n>`: what, once true, ends the programme.
    StopCondition,
}

impl AnchorKind {
    /// The kind an id's first letter names, if any.
    pub fn from_letter(letter: char) -> Option<Self> {
        match letter {
            'G' => Some(Self::Goal),
            'N' => Some(Self::NonGoal),
            'S' => Some(Self::StopCondition),
            _ => None,
        }
    }
}

/// One `- <id>: <text>` item of a map's `## Goal anchor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorItem {
    /// `G<n>`, `N<n>` or `S<n>`.
    pub id: String,
    pub kind: AnchorKind,
    /// Its 1-based line in `map.md`.
    pub line: usize,
}

impl AnchorItem {
    /// Whether the item is a goal, the only kind a ticket may serve.
    pub fn is_goal(&self) -> bool {
        self.kind == AnchorKind::Goal
    }
}

/// The optional section that names the map's goals, non-goals and stop
/// conditions by id.
pub const GOAL_ANCHOR: &str = "Goal anchor";

/// Every section in the order it must appear: the required ones and the
/// optional `## Goal anchor`, second.
pub const MAP_SECTION_ORDER: [&str; 6] = [
    "Destination",
    GOAL_ANCHOR,
    "Notes",
    "Decisions so far",
    "Not yet specified",
    "Out of scope",
];

/// The map's required sections, in the order they must appear.
pub const MAP_SECTIONS: [&str; 5] = [
    "Destination",
    "Notes",
    "Decisions so far",
    "Not yet specified",
    "Out of scope",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lists_every_status_once() {
        // The match is exhaustive: a new status fails to compile here until
        // it is added to ALL and to the length below.
        let _exhaustive = |status: MapStatus| match status {
            MapStatus::Proposed
            | MapStatus::Approved
            | MapStatus::Standing
            | MapStatus::Abandoned
            | MapStatus::Done => (),
        };
        assert_eq!(MapStatus::ALL.len(), 5);
        for status in MapStatus::ALL {
            assert_eq!(MapStatus::parse(status.as_str()), Some(status));
        }
        assert_eq!(
            MapStatus::names(),
            "proposed, approved, standing, abandoned, done"
        );
    }
}
