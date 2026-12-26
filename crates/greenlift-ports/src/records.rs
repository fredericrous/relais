//! Values the ledger's rows and its ports share: who decided, how an answer
//! arrived, a transition, the kinds of evidence. Moved here so a port can
//! name them without naming SQLite.

use serde::{Deserialize, Serialize};

use greenlift_core::ids::RunId;
use greenlift_core::lifecycle::{Reason, State};

/// Who decided (orchestrator-decides plan, Phase 1). Exactly three
/// values; there is no free-text name because the machine has one person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Actor {
    /// The root Claude Code session decided on its own authority.
    #[serde(rename = "orchestrator")]
    Orchestrator,
    /// The person decided, typing the command in their own terminal.
    #[serde(rename = "person")]
    Person,
    /// The person said it, the orchestrator typed it; a quote of the
    /// person's words is recorded with the answer.
    #[serde(rename = "person-via-orchestrator")]
    PersonViaOrchestrator,
    /// greenlift answered on its own, by a policy rule that settles the
    /// decision without anyone asking (`[execution] widen_scope_for_tests`).
    #[serde(rename = "greenlift")]
    Greenlift,
}

/// How an answer reached greenlift (ADR-0004): through the plugin's decide
/// tool, proved by the session's nonce, or from any other command line.
/// Rows written before the column existed read `legacy`, which nothing
/// writes now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordedVia {
    /// The call carried the plugin session's nonce
    /// ([`Ledger::verify_decide_nonce`]).
    Plugin,
    /// Anything else: a terminal, a script, or a model shelling out.
    Cli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transition {
    pub run_id: RunId,
    pub attempt_id: Option<i64>,
    pub from_state: Option<State>,
    pub to_state: State,
    pub reason: String,
    pub detail: Option<serde_json::Value>,
    pub at: String,
}

/// A person's answer to an open decision: what they decided, who they
/// are, any note and successor run they named, and the two states their
/// answer moves the run between. One argument rather than six, because
/// they are one answer and every caller has all of them at once.
pub struct DecisionAnswer<'a> {
    pub resolution: Reason,
    pub actor: Actor,
    /// The person's words, when `actor` is [`Actor::PersonViaOrchestrator`].
    pub person_quote: Option<&'a str>,
    /// How the answer reached greenlift.
    pub recorded_via: RecordedVia,
    pub note: Option<&'a str>,
    pub successor_run: Option<&'a RunId>,
    /// The state the run was waiting in.
    pub from_state: State,
    /// The terminal state this answer assigns. Never
    /// [`State::awaits_a_person`]: an answer ends a wait, never starts one.
    pub to_state: State,
}

impl Actor {
    pub const ALL: [Actor; 4] = [
        Actor::Orchestrator,
        Actor::Person,
        Actor::PersonViaOrchestrator,
        Actor::Greenlift,
    ];

    /// The values the command line may name: `greenlift` is written only by
    /// greenlift itself.
    pub const CLI: [Actor; 3] = [
        Actor::Orchestrator,
        Actor::Person,
        Actor::PersonViaOrchestrator,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Actor::Orchestrator => "orchestrator",
            Actor::Person => "person",
            Actor::PersonViaOrchestrator => "person-via-orchestrator",
            Actor::Greenlift => "greenlift",
        }
    }

    /// Parse what the command line names. An old spelling is refused with
    /// the actor that replaces it; any other string with the three values.
    pub fn parse(text: &str) -> std::result::Result<Actor, String> {
        if let Some(actor) = Actor::CLI.into_iter().find(|a| a.as_str() == text) {
            return Ok(actor);
        }
        if let Some((_, actor)) = LEGACY_ACTORS.iter().find(|(old, _)| *old == text) {
            return Err(format!("`{text}` is now `{}`", actor.as_str()));
        }
        Err(format!(
            "unknown actor `{text}` — one of: {}",
            Actor::CLI.map(Actor::as_str).join(", ")
        ))
    }

    /// Read a stored actor leniently: a canonical value, or a legacy
    /// spelling mapped to its replacement. Rows relais wrote before the
    /// rename say `relais`, which is greenlift under its old name; it is not
    /// in [`LEGACY_ACTORS`], whose rows the v27 SQL `CASE` mirrors.
    pub fn from_stored(text: &str) -> Option<Actor> {
        if text == RELAIS_ACTOR {
            return Some(Actor::Greenlift);
        }
        Actor::ALL
            .into_iter()
            .find(|a| a.as_str() == text)
            .or_else(|| {
                LEGACY_ACTORS
                    .iter()
                    .find(|(old, _)| *old == text)
                    .map(|(_, actor)| *actor)
            })
    }
}

impl std::fmt::Display for Actor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl RecordedVia {
    pub const fn as_str(self) -> &'static str {
        match self {
            RecordedVia::Plugin => "plugin",
            RecordedVia::Cli => "cli",
        }
    }
}

/// The actor value relais wrote for its own answers, read as
/// [`Actor::Greenlift`].
pub const RELAIS_ACTOR: &str = "relais";

/// Every actor spelling a ledger written before the typed [`Actor`] may
/// hold, and the actor it becomes. The v27 SQL `CASE` repeats this table;
/// a test runs each row through the migration so the two cannot drift.
pub const LEGACY_ACTORS: &[(&str, Actor)] = &[
    ("claude", Actor::Orchestrator),
    ("claude-orchestrator", Actor::Orchestrator),
    ("claude-session", Actor::Orchestrator),
    ("claude (for the person)", Actor::PersonViaOrchestrator),
    (
        "Frédéric Rousseau (via Claude Code)",
        Actor::PersonViaOrchestrator,
    ),
    ("fredericrous", Actor::Person),
    ("person", Actor::Person),
];

/// What an evidence row is: every kind this ledger has ever stored, plus
/// the two this package introduces. A stored name this binary does not
/// know is a corrupt row (`parse_evidence_kind`), never silently dropped
/// or coerced into one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceKind {
    /// A named check's log, from the verification profile.
    CheckLog,
    /// The context manifest assembled for a dispatch.
    ContextManifest,
    /// A worker's own result text.
    WorkerResult,
    /// A candidate's exported patch.
    CandidatePatch,
    /// A reviewer's result text.
    ReviewResult,
    /// A stored receipt.
    Receipt,
    /// A declared setup's log.
    SetupLog,
    /// Evidence another tool produced, recorded by `greenlift evidence
    /// attach` and decided about by nothing here.
    ExternalAttestation,
    /// A person's sign-off, recorded as evidence like any other kind.
    HumanSignOff,
    /// The JUnit report a command wrote, kept as its check log is.
    JunitReport,
    /// Nothing produces this any more (the OS sandbox's denial report); the
    /// ledger may still hold it.
    SandboxDenials,
    /// What greenlift did differently for a native worker than it asked
    /// (SPEC §23): a continuation keeps its agent's own effort.
    NativeNote,
    /// One watched home file that changed while the run was active
    /// (SPEC §8). A warning only: no state or decision follows from it.
    HomeDrift,
}

impl EvidenceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CheckLog => "check_log",
            Self::ContextManifest => "context_manifest",
            Self::WorkerResult => "worker_result",
            Self::CandidatePatch => "candidate_patch",
            Self::ReviewResult => "review_result",
            Self::Receipt => "receipt",
            Self::SetupLog => "setup_log",
            Self::ExternalAttestation => "external_attestation",
            Self::HumanSignOff => "human_sign_off",
            Self::JunitReport => "junit_report",
            Self::SandboxDenials => "sandbox_denials",
            Self::NativeNote => "native_note",
            Self::HomeDrift => "home_drift",
        }
    }

    pub fn parse(stored: &str) -> Option<Self> {
        match stored {
            "check_log" => Some(Self::CheckLog),
            "context_manifest" => Some(Self::ContextManifest),
            "worker_result" => Some(Self::WorkerResult),
            "candidate_patch" => Some(Self::CandidatePatch),
            "review_result" => Some(Self::ReviewResult),
            "receipt" => Some(Self::Receipt),
            "setup_log" => Some(Self::SetupLog),
            "external_attestation" => Some(Self::ExternalAttestation),
            "human_sign_off" => Some(Self::HumanSignOff),
            "junit_report" => Some(Self::JunitReport),
            "sandbox_denials" => Some(Self::SandboxDenials),
            "native_note" => Some(Self::NativeNote),
            "home_drift" => Some(Self::HomeDrift),
            _ => None,
        }
    }
}

impl std::fmt::Display for EvidenceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}
