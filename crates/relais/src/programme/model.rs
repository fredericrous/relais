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
    /// `None` when the file does not say: the map's own repository.
    pub repos: Option<Vec<String>>,
    pub has_question: bool,
    pub has_look_at: bool,
    pub has_answer_looks_like: bool,
    pub has_resolution: bool,
    /// The one-line decision a closed ticket's Resolution states: its
    /// `gist:` line, else its first line that is not `decided-by:`.
    pub gist: Option<String>,
    pub status_line: usize,
    pub blocked_by_line: usize,
    pub repos_line: usize,
    /// The calendar day a `task` ticket is due; `None` when unset.
    pub due: Option<chrono::NaiveDate>,
    /// The line of `due`, kept beside the other `*_line` fields; meaningful
    /// only when `due` is `Some` (an unset key falls back to line 2, as
    /// `key_line` does for every key).
    pub due_line: usize,
    pub heading_line: usize,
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
    pub const NAMES: &'static str = "proposed, approved, standing, abandoned, done";

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "proposed" => Some(Self::Proposed),
            "approved" => Some(Self::Approved),
            "standing" => Some(Self::Standing),
            "abandoned" => Some(Self::Abandoned),
            "done" => Some(Self::Done),
            _ => None,
        }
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

/// What a command that names a programme prints when its map is not
/// runnable, after the programme's slug.
const INVALID_STATUS_MESSAGE: &str = "has invalid map status: run relais programme check";

/// The parts of `map.md` the commands read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapDoc {
    pub destination: String,
    pub decisions: String,
    pub out_of_scope: String,
    /// `None` for a map with no front matter (legacy) and for one whose
    /// front matter did not give a readable status.
    pub status: Option<MapStatus>,
    pub approved: Option<chrono::NaiveDate>,
    /// A front matter block was present but invalid: the map is neither
    /// legacy nor runnable.
    pub invalid_front_matter: bool,
}

impl MapDoc {
    /// Whether the programme's tickets are selected and listed as ready:
    /// approved, standing, or a legacy map with no front matter.
    pub fn runnable(&self) -> bool {
        !self.invalid_front_matter
            && matches!(
                self.status,
                None | Some(MapStatus::Approved | MapStatus::Standing)
            )
    }

    /// The one rule for claiming a ticket: proposed and abandoned maps and
    /// invalid metadata refuse; a done map is a record and does not.
    pub fn claim_refusal(&self) -> Option<ClaimRefusal> {
        if self.invalid_front_matter {
            return Some(ClaimRefusal::InvalidStatus);
        }
        match self.status {
            Some(MapStatus::Proposed) => Some(ClaimRefusal::Proposed),
            Some(MapStatus::Abandoned) => Some(ClaimRefusal::Abandoned),
            Some(MapStatus::Approved | MapStatus::Standing | MapStatus::Done) | None => None,
        }
    }

    /// `legacy`, `invalid`, or the status word: what `list` prints.
    pub fn status_label(&self) -> &'static str {
        if self.invalid_front_matter {
            return "invalid";
        }
        self.status.map_or("legacy", MapStatus::as_str)
    }

    /// Why `slug` is not runnable, as `<slug> is <status>`; `None` when it is.
    pub fn not_runnable_line(&self, slug: &str) -> Option<String> {
        if self.runnable() {
            return None;
        }
        Some(if self.invalid_front_matter {
            format!("{slug} {INVALID_STATUS_MESSAGE}")
        } else {
            format!("{slug} is {}", self.status_label())
        })
    }

    /// The line a refused claim prints, after the slug's name is known.
    pub fn claim_refusal_line(slug: &str, refusal: ClaimRefusal) -> String {
        match refusal {
            ClaimRefusal::Proposed => {
                format!("{slug} is proposed: approve it first (programme skill, Chart step 5)")
            }
            ClaimRefusal::Abandoned => {
                format!("{slug} is abandoned: file new work in the follow-ups map")
            }
            ClaimRefusal::InvalidStatus => format!("{slug} {INVALID_STATUS_MESSAGE}"),
        }
    }

    /// Whether the map is proposed and so awaits approval.
    pub fn awaits_approval(&self) -> bool {
        !self.invalid_front_matter && self.status == Some(MapStatus::Proposed)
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

/// The map's sections, in the order they must appear.
pub const MAP_SECTIONS: [&str; 5] = [
    "Destination",
    "Notes",
    "Decisions so far",
    "Not yet specified",
    "Out of scope",
];
