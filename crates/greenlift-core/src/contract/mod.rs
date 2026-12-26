//! Task contracts (SPEC §4): validated, frozen, hashed.
//!
//! A contract is checked against `schema_version` 1 and hashed before the
//! first worker; objective, scope, acceptance criteria and budget are
//! immutable afterwards. Changing any of them creates a new revision that
//! requires renewed verification. Unknown fields are rejected to catch
//! misspelled controls. `kind` is `inspect` (evidence criteria, no patch)
//! or `change` (bounded write scope required). `base_ref` resolves once to
//! a commit SHA. Empty architecture keys mean "no explicit mapping
//! supplied", not "architecture does not apply".

use serde::{Deserialize, Serialize};

pub mod scope;

use crate::ids::{canonical_json_hash, TaskId};

pub const SCHEMA_VERSION: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Change,
    Inspect,
}

/// What kind of work a task is (docs/plans/2026-10-12-task-types.md). The
/// orchestrator declares one in the contract; greenlift never infers it from
/// prose at routing time. A closed set: a type is added by changing this
/// enum and bumping [`TASK_TYPE_TAXONOMY_VERSION`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskType {
    /// Read-only inspection.
    Report,
    /// A change whose content is fully specified: bumps, renames, a new
    /// field through its literals, a dependency or package-manager
    /// migration.
    Mechanical,
    /// A new instance of an existing pattern the contract names.
    Pattern,
    /// Fix named review findings on a branch.
    ReviewFix,
    /// A plan phase: new module, CLI surface, schema step.
    Feature,
    /// A cross-cutting type or structure change.
    Refactor,
    /// An interface or design-system component.
    Ui,
    /// Manifests, CI, deployment config.
    Infra,
    /// History the classifier could not place. Never declared by a new
    /// contract.
    Unclassified,
}

/// The version of the closed [`TaskType`] set, stored beside every label so
/// a later split or merge of types can tell old labels from new.
pub const TASK_TYPE_TAXONOMY_VERSION: u32 = 1;

impl TaskType {
    /// The eight types a contract may declare, in the order the plan lists
    /// them. The plugin's `TASK_TYPES` is pinned to this list by a test.
    pub const DECLARABLE: [TaskType; 8] = [
        TaskType::Report,
        TaskType::Mechanical,
        TaskType::Pattern,
        TaskType::ReviewFix,
        TaskType::Feature,
        TaskType::Refactor,
        TaskType::Ui,
        TaskType::Infra,
    ];

    /// The wire and ledger spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::Mechanical => "mechanical",
            Self::Pattern => "pattern",
            Self::ReviewFix => "review-fix",
            Self::Feature => "feature",
            Self::Refactor => "refactor",
            Self::Ui => "ui",
            Self::Infra => "infra",
            Self::Unclassified => "unclassified",
        }
    }

    /// Any stored spelling, `unclassified` included: what a ledger row or
    /// an imported label may hold.
    pub fn parse_stored(text: &str) -> Option<Self> {
        Self::DECLARABLE
            .into_iter()
            .chain([Self::Unclassified])
            .find(|task_type| task_type.as_str() == text)
    }

    /// A type a contract may declare: one of the eight, never
    /// `unclassified`.
    pub fn parse_declared(text: &str) -> Option<Self> {
        Self::DECLARABLE
            .into_iter()
            .find(|task_type| task_type.as_str() == text)
    }

    /// The eight declarable spellings, comma separated, for an error that
    /// names the choices.
    pub fn declarable_list() -> String {
        Self::DECLARABLE
            .iter()
            .map(|task_type| task_type.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl std::fmt::Display for TaskType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether a semantic reviewer must look at candidates. Risk rules can
/// raise this to `Required` but nothing can lower a floor set by policy
/// (SPEC §4: worker-supplied hints may increase caution, never lower it).
/// Ordered so `max` picks the most caution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Review {
    /// No review; the least cautious value.
    Off,
    /// Review if the route's risk calls for it.
    #[default]
    Optional,
    /// A separate reviewer must pass; the most cautious value, and a
    /// floor nothing can lower.
    Required,
}

impl Review {
    /// Whether a separate reviewer must pass: the one test every caller
    /// makes of a routed level (ADR-0013).
    pub fn is_required(self) -> bool {
        self == Review::Required
    }

    /// The level as a contract spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Review::Off => "off",
            Review::Optional => "optional",
            Review::Required => "required",
        }
    }
}

impl std::fmt::Display for Review {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What is wrong with one declared write-scope pattern. A scope is
/// untrusted input — it arrives in a contract file, or from a planner
/// model under `"decomposition": "propose"` — so every pattern is
/// validated where the contract is parsed, not where a diff is checked
/// after a worker has already run and been paid for (P5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeProblem {
    /// Not a glob `globset` can compile; the detail is its message.
    NotAGlob(String),
    /// Absolute. A write scope names paths inside the repository, and an
    /// absolute pattern would be judged against repository-relative diff
    /// paths — matching nothing, silently.
    Absolute,
    /// Carries a `..` segment, which names something outside whatever it
    /// appears to bound.
    LeavesTheScope,
    /// Empty or whitespace only.
    Empty,
}

impl std::fmt::Display for ScopeProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAGlob(detail) => write!(f, "is not a valid glob: {detail}"),
            Self::Absolute => write!(
                f,
                "is absolute; a write scope names paths relative to the repository root"
            ),
            Self::LeavesTheScope => write!(f, "has a `..` segment, which leaves what it bounds"),
            Self::Empty => write!(f, "is empty"),
        }
    }
}

/// A validated, compiled write scope: the declared patterns and the
/// matcher built from them. Constructing one is the only way to get a
/// `Task::Change`, so a scope that reaches the runner has already been
/// judged — a bad glob is a contract error naming the pattern, not a
/// `WorkspaceError::Git` after the attempt (P5).
#[derive(Debug, Clone)]
pub struct WriteScope {
    patterns: Vec<String>,
    matcher: globset::GlobSet,
}

/// Two scopes are the same when they declare the same patterns; the
/// matcher is derived from them.
impl PartialEq for WriteScope {
    fn eq(&self, other: &Self) -> bool {
        self.patterns == other.patterns
    }
}

impl Eq for WriteScope {}

impl WriteScope {
    /// Validate and compile the declared patterns. Every pattern is
    /// checked, and the first problem names the pattern it is about.
    pub fn compile(patterns: Vec<String>) -> Result<Self, ContractError> {
        let mut builder = globset::GlobSetBuilder::new();
        for pattern in &patterns {
            let problem = Self::problem_with(pattern);
            if let Some(problem) = problem {
                return Err(ContractError::BadWriteScopePattern {
                    pattern: pattern.clone(),
                    problem,
                });
            }
            match globset::GlobBuilder::new(pattern)
                .literal_separator(true)
                .build()
            {
                Ok(glob) => {
                    builder.add(glob);
                }
                Err(e) => {
                    return Err(ContractError::BadWriteScopePattern {
                        pattern: pattern.clone(),
                        problem: ScopeProblem::NotAGlob(e.to_string()),
                    })
                }
            }
        }
        let matcher = builder
            .build()
            .map_err(|e| ContractError::BadWriteScopePattern {
                pattern: patterns.join(", "),
                problem: ScopeProblem::NotAGlob(e.to_string()),
            })?;
        Ok(Self { patterns, matcher })
    }

    fn problem_with(pattern: &str) -> Option<ScopeProblem> {
        if pattern.trim().is_empty() {
            return Some(ScopeProblem::Empty);
        }
        if pattern.starts_with('/') || std::path::Path::new(pattern).is_absolute() {
            return Some(ScopeProblem::Absolute);
        }
        if pattern.split(['/', '\\']).any(|segment| segment == "..") {
            return Some(ScopeProblem::LeavesTheScope);
        }
        None
    }

    /// The patterns as the contract declared them, in order. This is the
    /// text a prompt quotes and a report prints.
    pub fn patterns(&self) -> &[String] {
        &self.patterns
    }

    /// Is this repository-relative path inside the declared scope?
    pub fn is_match(&self, path: &str) -> bool {
        self.matcher.is_match(path)
    }
}

/// What a contract asks for, and what that implies about a write scope
/// (SPEC §4). A `change` carries a bounded scope; an `inspect` produces
/// evidence and no patch — and cannot be given a scope at all, because
/// there is no constructor that would take one (P11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task {
    Change {
        write_scope: WriteScope,
        /// A candidate to continue from (SPEC §4): the task tree starts
        /// with it applied. A conflict does not block the run; the worker
        /// is handed the merge (SPEC §8).
        from_candidate: Option<CandidateRef>,
    },
    Inspect,
    /// Verify an existing candidate (SPEC §4): no worker, no repair, no
    /// escalation. The candidate is applied by greenlift and goes through the
    /// run's post-attempt pipeline; the scope bounds what it may change.
    Verify {
        write_scope: WriteScope,
        candidate: CandidateRef,
    },
}

/// Which earlier candidate a `kind: verify` contract names: a run, and
/// optionally one of its attempts (the latest when absent). It is the
/// public syntax; greenlift resolves it once, at validation, to a
/// [`ResolvedCandidate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateRef {
    pub run: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
}

/// A candidate as it was resolved once at validation and persisted (ledger
/// table `candidate_inputs`) and carried on the receipt: the identity a
/// verify run applies, so later changes to a ref or a patch file cannot
/// change what was verified (SPEC §8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedCandidate {
    pub source_run: String,
    pub index: u32,
    /// The commit object the ledger recorded for that attempt.
    pub candidate_commit: String,
    /// SHA-256 of the patch derived from `source_base_sha..candidate_commit`.
    pub patch_sha256: String,
    /// The base the candidate was made against.
    pub source_base_sha: String,
    /// The base this run verifies against.
    pub target_base_sha: String,
}

/// The run a successor was launched from, and what its contract changed
/// about the scope: carried on the successor's receipt (SPEC §9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Predecessor {
    pub run: String,
    pub intent_id: String,
    /// The paths the successor's write scope adds, exactly; empty when the
    /// successor's contract was written whole.
    pub scope_delta: Vec<String>,
}

impl Task {
    /// A change bounded by these patterns. Refuses an empty scope and a
    /// pattern that is not a relative, compilable glob.
    pub fn change(patterns: Vec<String>) -> Result<Self, ContractError> {
        if patterns.is_empty() {
            return Err(ContractError::MissingWriteScope);
        }
        Ok(Task::Change {
            write_scope: WriteScope::compile(patterns)?,
            from_candidate: None,
        })
    }

    /// A change that continues from an existing candidate.
    pub fn change_from(
        patterns: Vec<String>,
        from_candidate: CandidateRef,
    ) -> Result<Self, ContractError> {
        if from_candidate.run.trim().is_empty() {
            return Err(ContractError::EmptyCandidateRun);
        }
        match Self::change(patterns)? {
            Task::Change { write_scope, .. } => Ok(Task::Change {
                write_scope,
                from_candidate: Some(from_candidate),
            }),
            other => Ok(other),
        }
    }

    /// A verification of an existing candidate, bounded by these patterns.
    pub fn verify(patterns: Vec<String>, candidate: CandidateRef) -> Result<Self, ContractError> {
        if candidate.run.trim().is_empty() {
            return Err(ContractError::EmptyCandidateRun);
        }
        if patterns.is_empty() {
            return Err(ContractError::MissingWriteScope);
        }
        Ok(Task::Verify {
            write_scope: WriteScope::compile(patterns)?,
            candidate,
        })
    }

    /// The kind of WORK this is. A verify judges a patch against a scope
    /// and checks exactly as a change does, so it reports `Change` here;
    /// [`Task::is_verify`] tells the two apart where that matters.
    pub fn kind(&self) -> Kind {
        match self {
            Task::Change { .. } | Task::Verify { .. } => Kind::Change,
            Task::Inspect => Kind::Inspect,
        }
    }

    pub fn write_scope(&self) -> Option<&WriteScope> {
        match self {
            Task::Change { write_scope, .. } | Task::Verify { write_scope, .. } => {
                Some(write_scope)
            }
            Task::Inspect => None,
        }
    }

    /// The candidate a verify names; `None` for every other kind.
    pub fn candidate(&self) -> Option<&CandidateRef> {
        match self {
            Task::Verify { candidate, .. } => Some(candidate),
            Task::Change { .. } | Task::Inspect => None,
        }
    }

    /// The candidate a `kind: change` continues from; `None` otherwise.
    pub fn from_candidate(&self) -> Option<&CandidateRef> {
        match self {
            Task::Change { from_candidate, .. } => from_candidate.as_ref(),
            Task::Verify { .. } | Task::Inspect => None,
        }
    }

    /// The candidate this task applies to its tree: a verify's, or the
    /// one a change continues from.
    pub fn source_candidate(&self) -> Option<&CandidateRef> {
        self.candidate().or_else(|| self.from_candidate())
    }

    pub fn is_verify(&self) -> bool {
        matches!(self, Task::Verify { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskContract {
    /// SPEC §4 calls the required field "version"; the example spells it
    /// `schema_version`. Both are accepted, one canonical name is written.
    pub schema_version: u64,
    /// The kind and, for a change, its bounded write scope. One field,
    /// because an inspect with a scope and a change without one are both
    /// unrepresentable.
    pub task: Task,
    pub objective: String,
    pub base_ref: String,
    pub read_hints: Vec<String>,
    /// Acceptance criteria; for `inspect` these are evidence criteria.
    /// Each entry is a bare string, exactly as always, or a declared
    /// criterion naming its own evidence (SPEC §10).
    pub acceptance: Vec<crate::acceptance::AcceptanceEntry>,
    pub verification_profile: String,
    pub architecture: Architecture,
    pub risk_hints: Vec<String>,
    pub limits: Limits,
    pub review: Review,
    /// Bounded decomposition into work packages (SPEC §19): an explicit
    /// plan, or `"propose"` to let a bounded planner suggest one that
    /// deterministic validation then accepts or rejects. Absent for the
    /// ordinary single-worker run; omitted from the canonical form when
    /// absent so existing contract hashes are unchanged.
    pub decomposition: Option<Decomposition>,
    /// The task this contract's run belongs to, when the contract
    /// declares one ([`TaskLink::Declared`]). Absent for the ordinary
    /// case, where the run's own [`crate::ids::derive_task_id`] or the
    /// CLI's `--revise` flag decides it; omitted from the canonical form
    /// when absent so existing contract hashes are unchanged.
    pub task_id: Option<TaskId>,
    /// What kind of work this is, declared by whoever writes the contract.
    /// Absent for a contract that does not say; omitted from the canonical
    /// form when absent so existing contract hashes are unchanged.
    pub task_type: Option<TaskType>,
    /// A repo-relative markdown file (at most [`MAX_DESIGN_BYTES`]) holding
    /// the program design the worker is handed. Only the path is part of
    /// the contract; greenlift reads the file at preflight from `base_sha`.
    /// Omitted from the canonical form when absent.
    pub design: Option<String>,
}

/// The largest design file a contract may name.
pub const MAX_DESIGN_BYTES: usize = 16 * 1024;

/// The `kind` spellings a contract may carry. `Kind` is the kind of work;
/// `verify` is work of the `change` kind whose tree is an existing
/// candidate, so it exists on the wire and in [`Task`] only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WireKind {
    Change,
    Inspect,
    Verify,
}

/// The contract exactly as it is written and stored: flat `kind` and
/// `write_scope` fields, unknown fields refused (SPEC §4). It exists so
/// the in-memory model can be an enum without changing one byte of the
/// wire format — every stored contract hash stays what it was.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContractWire {
    #[serde(alias = "version")]
    schema_version: u64,
    kind: WireKind,
    objective: String,
    base_ref: String,
    #[serde(default)]
    write_scope: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    candidate: Option<CandidateRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from_candidate: Option<CandidateRef>,
    #[serde(default)]
    read_hints: Vec<String>,
    #[serde(deserialize_with = "crate::acceptance::deserialize_entries")]
    acceptance: Vec<crate::acceptance::AcceptanceEntry>,
    verification_profile: String,
    #[serde(default)]
    architecture: Architecture,
    #[serde(default)]
    risk_hints: Vec<String>,
    #[serde(default)]
    limits: Limits,
    #[serde(default)]
    review: Review,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decomposition: Option<Decomposition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task_id: Option<TaskId>,
    /// Text on the wire, parsed in `try_from` so an unknown spelling is a
    /// [`ContractError::UnknownTaskType`] naming the eight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    design: Option<String>,
}

impl From<&TaskContract> for ContractWire {
    fn from(contract: &TaskContract) -> Self {
        Self {
            schema_version: contract.schema_version,
            kind: match contract.task {
                Task::Change { .. } => WireKind::Change,
                Task::Inspect => WireKind::Inspect,
                Task::Verify { .. } => WireKind::Verify,
            },
            candidate: contract.task.candidate().cloned(),
            from_candidate: contract.task.from_candidate().cloned(),
            objective: contract.objective.clone(),
            base_ref: contract.base_ref.clone(),
            // `null` for an inspect, exactly as it has always been
            // written, so the canonical form and its hash are unchanged.
            write_scope: contract
                .task
                .write_scope()
                .map(|scope| scope.patterns().to_vec()),
            read_hints: contract.read_hints.clone(),
            acceptance: contract.acceptance.clone(),
            verification_profile: contract.verification_profile.clone(),
            architecture: contract.architecture.clone(),
            risk_hints: contract.risk_hints.clone(),
            limits: contract.limits.clone(),
            review: contract.review,
            decomposition: contract.decomposition.clone(),
            task_id: contract.task_id.clone(),
            task_type: contract.task_type.map(|t| t.as_str().to_string()),
            design: contract.design.clone(),
        }
    }
}

impl TryFrom<ContractWire> for TaskContract {
    type Error = ContractError;

    fn try_from(wire: ContractWire) -> Result<Self, ContractError> {
        let from_candidate = wire.from_candidate;
        if from_candidate.is_some() && wire.kind != WireKind::Change {
            return Err(ContractError::FromCandidateOnNonChange);
        }
        let task = match (wire.kind, wire.candidate) {
            (WireKind::Change, None) => match from_candidate {
                Some(from) => Task::change_from(wire.write_scope.unwrap_or_default(), from)?,
                None => Task::change(wire.write_scope.unwrap_or_default())?,
            },
            (WireKind::Inspect, None) => {
                if wire.write_scope.is_some_and(|scope| !scope.is_empty()) {
                    return Err(ContractError::WriteScopeOnInspect);
                }
                Task::Inspect
            }
            (WireKind::Verify, Some(candidate)) => {
                Task::verify(wire.write_scope.unwrap_or_default(), candidate)?
            }
            (WireKind::Verify, None) => return Err(ContractError::VerifyWithoutCandidate),
            (WireKind::Change | WireKind::Inspect, Some(_)) => {
                return Err(ContractError::CandidateOnNonVerify)
            }
        };

        let task_type = wire
            .task_type
            .map(|text| TaskType::parse_declared(&text).ok_or(ContractError::UnknownTaskType(text)))
            .transpose()?;
        let contract = TaskContract {
            schema_version: wire.schema_version,
            task,
            objective: wire.objective,
            base_ref: wire.base_ref,
            read_hints: wire.read_hints,
            acceptance: wire.acceptance,
            verification_profile: wire.verification_profile,
            architecture: wire.architecture,
            risk_hints: wire.risk_hints,
            limits: wire.limits,
            review: wire.review,
            decomposition: wire.decomposition,
            task_id: wire.task_id,
            task_type,
            design: wire.design,
        };
        contract.validate()?;
        Ok(contract)
    }
}

impl Serialize for TaskContract {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        ContractWire::from(self).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for TaskContract {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = ContractWire::deserialize(deserializer)?;
        TaskContract::try_from(wire).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Decomposition {
    /// `"propose"`: a planner model proposes a `WorkPlan`; planning
    /// overhead counts against the run.
    Mode(DecompositionMode),
    Plan(WorkPlan),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecompositionMode {
    Propose,
}

/// A dependency graph of work packages with per-package acceptance,
/// integration acceptance and aggregate limits (SPEC §19). Shape is
/// validated here; coverage against the contract scope and the run's
/// authority is checked by the scheduler with the effective authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkPlan {
    pub packages: Vec<WorkPackage>,
    /// Acceptance for the assembled candidate; independent receipts do
    /// not constitute final acceptance.
    pub integration_acceptance: Vec<String>,
    #[serde(default)]
    pub limits: PlanLimits,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkPackage {
    pub id: String,
    pub objective: String,
    pub write_scope: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    pub acceptance: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanLimits {
    #[serde(default = "default_max_packages")]
    pub max_packages: u32,
    #[serde(default = "default_attempts_per_package")]
    pub attempts_per_package: u32,
}

impl Default for PlanLimits {
    fn default() -> Self {
        Self {
            max_packages: default_max_packages(),
            attempts_per_package: default_attempts_per_package(),
        }
    }
}

fn default_max_packages() -> u32 {
    4
}

fn default_attempts_per_package() -> u32 {
    2
}

/// `[A-Za-z0-9][A-Za-z0-9_-]{0,63}`. A package id is not a label: the
/// scheduler uses it as a filesystem path component for the package's
/// worktree and artifacts, and with `"decomposition": "propose"` the ids
/// are model output. `../..`, an absolute path, a NUL or a name that is
/// merely long must never reach a `join`.
fn is_valid_package_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    if id.len() > 64 {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A package objective is one line of at most 2000 characters. Under
/// `"decomposition": "propose"` it is model output, and the scheduler
/// splices it into a child contract's objective, which the worker prompt
/// then quotes: a newline inside it would add lines to that quoted block
/// (SPEC §16 — free text is untrusted data). Rejecting the plan is the
/// bound; the prompt's fence is the second line of defence.
pub const MAX_PACKAGE_OBJECTIVE_CHARS: usize = 2000;

/// The largest `limits.max_packages` a plan may declare. A plan is a
/// bounded decomposition (SPEC §19), and the effective authority's own
/// agent cap is what actually governs — this is the outer bound that
/// keeps the scheduler's `packages x attempts` arithmetic in range
/// whatever a contract or a planner asks for.
pub const MAX_PLAN_PACKAGES: u32 = 64;

/// The largest `limits.attempts_per_package` a plan may declare. The
/// run's own attempt ceiling is usually far lower and the scheduler
/// checks against it too.
pub const MAX_ATTEMPTS_PER_PACKAGE: u32 = 16;

fn is_valid_package_objective(objective: &str) -> bool {
    objective.chars().count() <= MAX_PACKAGE_OBJECTIVE_CHARS && !objective.contains(['\n', '\r'])
}

impl WorkPlan {
    /// Shape validation: ids unique and non-empty, every package carries
    /// an objective, scope and acceptance, dependencies resolve, and the
    /// graph is acyclic. Returns the packages in a topological order
    /// with each package's wave (0 = no dependencies).
    pub fn validate(&self) -> Result<Vec<(usize, u32)>, ContractError> {
        if self.packages.len() < 2 {
            return Err(ContractError::PlanTooSmall(self.packages.len()));
        }
        if self.packages.len() as u32 > self.limits.max_packages {
            return Err(ContractError::PlanTooLarge(
                self.packages.len(),
                self.limits.max_packages,
            ));
        }
        if self.limits.attempts_per_package < 1 {
            return Err(ContractError::BadAttempts(self.limits.attempts_per_package));
        }
        // Both limits are contract-supplied, and under
        // `"decomposition": "propose"` the whole plan is model output.
        // The scheduler multiplies them to size the worst case against
        // the agent cap; unbounded, that product is what overflows
        // (R11). Bounding each factor here means the plan is refused
        // with a message naming the field, before anything is dispatched.
        if self.limits.max_packages > MAX_PLAN_PACKAGES {
            return Err(ContractError::PlanLimitTooLarge {
                field: "max_packages",
                value: self.limits.max_packages,
                max: MAX_PLAN_PACKAGES,
            });
        }
        if self.limits.attempts_per_package > MAX_ATTEMPTS_PER_PACKAGE {
            return Err(ContractError::PlanLimitTooLarge {
                field: "attempts_per_package",
                value: self.limits.attempts_per_package,
                max: MAX_ATTEMPTS_PER_PACKAGE,
            });
        }
        if self.integration_acceptance.is_empty() {
            return Err(ContractError::PlanMissingIntegrationAcceptance);
        }
        let mut ids = std::collections::BTreeSet::new();
        for package in &self.packages {
            if package.id.trim().is_empty() || !ids.insert(package.id.as_str()) {
                return Err(ContractError::PlanDuplicatePackage(package.id.clone()));
            }
            if !is_valid_package_id(&package.id) {
                return Err(ContractError::PlanBadPackageId(package.id.clone()));
            }
            if package.objective.trim().is_empty() {
                return Err(ContractError::PlanPackageIncomplete(
                    package.id.clone(),
                    "objective",
                ));
            }
            if !is_valid_package_objective(&package.objective) {
                return Err(ContractError::PlanBadPackageObjective(package.id.clone()));
            }
            if package.write_scope.is_empty() {
                return Err(ContractError::PlanPackageIncomplete(
                    package.id.clone(),
                    "write_scope",
                ));
            }
            if package.acceptance.is_empty() {
                return Err(ContractError::PlanPackageIncomplete(
                    package.id.clone(),
                    "acceptance",
                ));
            }
        }
        for package in &self.packages {
            for dependency in &package.depends_on {
                if dependency == &package.id || !ids.contains(dependency.as_str()) {
                    return Err(ContractError::PlanBadDependency(
                        package.id.clone(),
                        dependency.clone(),
                    ));
                }
            }
        }
        // Kahn's algorithm, waves = longest path from a root.
        let index_of = |id: &str| {
            self.packages
                .iter()
                .position(|p| p.id == id)
                .expect("every depends_on entry names a listed package: checked above")
        };
        let mut indegree: Vec<usize> = self.packages.iter().map(|p| p.depends_on.len()).collect();
        let mut wave: Vec<u32> = vec![0; self.packages.len()];
        let mut order = Vec::new();
        let mut ready: Vec<usize> = (0..self.packages.len())
            .filter(|&i| indegree[i] == 0)
            .collect();
        while let Some(current) = ready.first().copied() {
            ready.remove(0);
            order.push((current, wave[current]));
            for (i, package) in self.packages.iter().enumerate() {
                if package.depends_on.iter().any(|d| index_of(d) == current) {
                    indegree[i] -= 1;
                    wave[i] = wave[i].max(wave[current] + 1);
                    if indegree[i] == 0 {
                        ready.push(i);
                    }
                }
            }
        }
        if order.len() != self.packages.len() {
            return Err(ContractError::PlanCycle);
        }
        Ok(order)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Architecture {
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    /// Absent means "whatever the repository allows". A contract may
    /// narrow a grant and never broaden one (SPEC §5) — but a DEFAULT
    /// the author never wrote is not the author narrowing anything, and
    /// a hard-coded one silently capped every run at its own value: a
    /// repository that raised its wall clock to 2700 s kept watching
    /// workers die at exactly 1200, because the intersection took the
    /// contract's unwritten default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<u32>,
    /// Caps the WORK budget only (attempts, verification and review after
    /// the baseline), as the repository's `max_wall_seconds` does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_seconds: Option<u64>,
    /// Caps the run end to end, from its start: baseline, work and every
    /// wait. Absent, the total is the sum of the baseline's command
    /// timeouts, the work budget and both wait budgets (ADR-0010).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_seconds: Option<u64>,
    /// The repository's `[execution] loop_threshold` is the floor: a value
    /// of 2 or more may raise it, 0 turns the guard off for this run, and
    /// any other lower value is clamped to the repository's. It cannot
    /// turn the guard on where the repository left it unset; 1 is refused
    /// (SPEC §5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_threshold: Option<u32>,
}

/// Why a contract is rejected. Errors are hard validation failures at
/// parse time; preflight-observable problems are separate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContractError {
    UnsupportedSchemaVersion(u64),
    UnknownField(String),
    EmptyObjective,
    EmptyAcceptance,
    MissingWriteScope,
    WriteScopeOnInspect,
    /// `kind: verify` names no `candidate`.
    VerifyWithoutCandidate,
    /// `candidate` is only meaningful for `kind: verify`.
    CandidateOnNonVerify,
    /// `candidate.run` is empty.
    EmptyCandidateRun,
    /// `from_candidate` is only meaningful for `kind: change`.
    FromCandidateOnNonChange,
    /// A change that continues from a candidate is one tree; there is
    /// nothing to split.
    DecompositionOnFromCandidate,
    /// A verify applies an existing candidate; there is nothing to split.
    DecompositionOnVerify,
    /// One declared write-scope pattern cannot be used as a bound.
    BadWriteScopePattern {
        pattern: String,
        problem: ScopeProblem,
    },
    DuplicateAcceptanceCriterion(String),
    BadAttempts(u32),
    BadWallSeconds(u64),
    BadTotalSeconds(u64),
    /// `limits.loop_threshold` of 1: one failure is not a loop.
    BadLoopThreshold(u32),
    EmptyBaseRef,
    EmptyVerificationProfile,
    MalformedJson(String),
    /// Valid JSON that is not a task contract: a wrong type, a missing
    /// field, a misshapen acceptance entry. Kept apart from
    /// [`Self::MalformedJson`] so its author fixes the field it names
    /// instead of hunting for a syntax error.
    Misshapen(String),
    DecompositionOnInspect,
    PlanTooSmall(usize),
    PlanTooLarge(usize, u32),
    /// A plan's own limit is beyond what a bounded decomposition may
    /// declare, whoever wrote it.
    PlanLimitTooLarge {
        field: &'static str,
        value: u32,
        max: u32,
    },
    PlanMissingIntegrationAcceptance,
    PlanDuplicatePackage(String),
    PlanBadPackageId(String),
    PlanBadPackageObjective(String),
    PlanPackageIncomplete(String, &'static str),
    PlanBadDependency(String, String),
    PlanCycle,
    /// `task_type` is not one of the eight declarable types.
    UnknownTaskType(String),
    /// `design` is not a clean repo-relative path.
    BadDesignPath(String),
    /// `design` names a file the worker may write: a design the worker can
    /// rewrite is not an input.
    DesignInWriteScope(String),
}

impl std::fmt::Display for ContractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion(v) => {
                write!(
                    f,
                    "unsupported schema_version {v} (this greenlift understands {SCHEMA_VERSION})"
                )
            }
            Self::UnknownField(name) => write!(
                f,
                "unknown field `{name}`: contracts reject misspelled controls"
            ),
            Self::EmptyObjective => write!(f, "objective is empty"),
            Self::EmptyAcceptance => write!(f, "acceptance needs at least one criterion"),
            Self::MissingWriteScope => write!(f, "kind=change requires a non-empty write_scope"),
            Self::WriteScopeOnInspect => write!(f, "kind=inspect cannot declare a write_scope"),
            Self::VerifyWithoutCandidate => {
                write!(f, "kind=verify requires `candidate: {{ run }}`")
            }
            Self::CandidateOnNonVerify => {
                write!(f, "`candidate` is only meaningful with kind=verify")
            }
            Self::EmptyCandidateRun => write!(f, "candidate.run is empty"),
            Self::FromCandidateOnNonChange => {
                write!(f, "`from_candidate` is only meaningful with kind=change")
            }
            Self::DecompositionOnFromCandidate => {
                write!(f, "a change with `from_candidate` cannot be decomposed")
            }
            Self::DecompositionOnVerify => {
                write!(f, "kind=verify cannot be decomposed into work packages")
            }
            Self::BadWriteScopePattern { pattern, problem } => {
                write!(f, "write_scope pattern `{pattern}` {problem}")
            }
            Self::DuplicateAcceptanceCriterion(c) => {
                write!(f, "duplicate acceptance criterion: {c}")
            }
            Self::BadAttempts(n) => write!(f, "limits.attempts must be >= 1, got {n}"),
            Self::BadWallSeconds(n) => write!(f, "limits.wall_seconds must be >= 1, got {n}"),
            Self::BadTotalSeconds(n) => write!(f, "limits.total_seconds must be >= 1, got {n}"),
            Self::BadLoopThreshold(n) => write!(
                f,
                "limits.loop_threshold must be 0 (off) or >= 2, got {n}"
            ),
            Self::EmptyBaseRef => write!(f, "base_ref is empty"),
            Self::EmptyVerificationProfile => write!(f, "verification_profile is empty"),
            Self::MalformedJson(detail) => write!(f, "contract is not valid JSON: {detail}"),
            Self::Misshapen(detail) => write!(f, "contract does not match the schema: {detail}"),
            Self::DecompositionOnInspect => {
                write!(f, "kind=inspect cannot be decomposed into work packages")
            }
            Self::PlanTooSmall(n) => write!(
                f,
                "a work plan needs at least two packages, got {n}; simple tasks stay single-worker"
            ),
            Self::PlanTooLarge(n, max) => {
                write!(f, "work plan has {n} packages, more than its limit {max}")
            }
            Self::PlanLimitTooLarge { field, value, max } => write!(
                f,
                "work plan limits.{field} is {value}, more than the {max} a bounded \
                 decomposition may declare"
            ),
            Self::PlanMissingIntegrationAcceptance => write!(
                f,
                "work plan needs integration_acceptance: independent receipts are not final acceptance"
            ),
            Self::PlanDuplicatePackage(id) => write!(f, "package id `{id}` is empty or duplicated"),
            Self::PlanBadPackageId(id) => write!(
                f,
                "package id `{id}` is not [A-Za-z0-9][A-Za-z0-9_-]{{0,63}}: ids name directories on disk"
            ),
            Self::PlanBadPackageObjective(id) => write!(
                f,
                "package `{id}` objective must be a single line of at most \
                 {MAX_PACKAGE_OBJECTIVE_CHARS} characters: it is spliced into a child contract \
                 and quoted in a worker prompt"
            ),
            Self::PlanPackageIncomplete(id, field) => {
                write!(f, "package `{id}` has no {field}")
            }
            Self::PlanBadDependency(id, dep) => write!(
                f,
                "package `{id}` depends on `{dep}`, which is itself or not a package"
            ),
            Self::PlanCycle => write!(f, "work plan dependencies form a cycle"),
            Self::UnknownTaskType(text) => write!(
                f,
                "unknown task_type `{text}`: it must be one of {}",
                TaskType::declarable_list()
            ),
            Self::BadDesignPath(path) => write!(
                f,
                "design `{path}` is not a clean repo-relative path (no leading `/`, no `.` or `..` segment)"
            ),
            Self::DesignInWriteScope(path) => write!(
                f,
                "design `{path}` is inside the write scope: the worker could rewrite its own design"
            ),
        }
    }
}

impl std::error::Error for ContractError {}

impl TaskContract {
    pub fn from_json_str(text: &str) -> Result<Self, ContractError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| ContractError::MalformedJson(e.to_string()))?;
        if let serde_json::Value::Object(map) = &value {
            let has_schema = map.contains_key("schema_version") || map.contains_key("version");
            if !has_schema {
                return Err(ContractError::UnsupportedSchemaVersion(0));
            }
        }
        // Through the wire struct rather than `TaskContract`'s own
        // `Deserialize`, so a bad write-scope pattern comes back as the
        // `ContractError` that names it instead of a serde message.
        let wire: ContractWire = serde_json::from_value(value).map_err(|e| {
            let msg = e.to_string();
            // Only the contract's own unknown field: a nested one (an
            // acceptance entry's `criterion`) keeps its full message,
            // which names the entry and the shape that would parse.
            if let Some(field) = msg
                .strip_prefix("unknown field `")
                .and_then(|rest| rest.split('`').next())
            {
                return ContractError::UnknownField(field.to_string());
            }
            ContractError::Misshapen(msg)
        })?;
        TaskContract::try_from(wire)
    }

    /// What this contract asks for: `change` or `inspect`. A verify is
    /// work of the `change` kind (see [`Task::kind`]).
    pub fn kind(&self) -> Kind {
        self.task.kind()
    }

    /// Does this contract verify an existing candidate rather than ask a
    /// worker for one?
    pub fn is_verify(&self) -> bool {
        self.task.is_verify()
    }

    /// The candidate a `kind: verify` contract names.
    pub fn candidate(&self) -> Option<&CandidateRef> {
        self.task.candidate()
    }

    /// The candidate a `kind: change` contract continues from.
    pub fn from_candidate(&self) -> Option<&CandidateRef> {
        self.task.from_candidate()
    }

    /// The candidate this contract's task tree starts with: a verify's, or
    /// a change's `from_candidate`.
    pub fn source_candidate(&self) -> Option<&CandidateRef> {
        self.task.source_candidate()
    }

    /// The declared write scope, or `None` for an inspect contract.
    pub fn write_scope(&self) -> Option<&WriteScope> {
        self.task.write_scope()
    }

    /// The declared scope patterns, empty for an inspect contract — the
    /// reading most callers want, since "no scope" and "an empty scope"
    /// mean the same thing to them.
    pub fn scope_patterns(&self) -> &[String] {
        self.task
            .write_scope()
            .map_or(&[], |scope| scope.patterns())
    }

    /// Everything a contract must satisfy beyond what its types already
    /// guarantee. The kind/scope agreement is not checked here: it is
    /// unrepresentable (see [`Task`]).
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(ContractError::UnsupportedSchemaVersion(self.schema_version));
        }
        if self.objective.trim().is_empty() {
            return Err(ContractError::EmptyObjective);
        }
        if self.acceptance.is_empty() {
            return Err(ContractError::EmptyAcceptance);
        }
        if self.base_ref.trim().is_empty() {
            return Err(ContractError::EmptyBaseRef);
        }
        if self.verification_profile.trim().is_empty() {
            return Err(ContractError::EmptyVerificationProfile);
        }
        // A limit the contract WRITES must still be a limit; one it does
        // not write is the repository's to set.
        if let Some(attempts) = self.limits.attempts {
            if attempts < 1 {
                return Err(ContractError::BadAttempts(attempts));
            }
        }
        if let Some(wall_seconds) = self.limits.wall_seconds {
            if wall_seconds < 1 {
                return Err(ContractError::BadWallSeconds(wall_seconds));
            }
        }
        if let Some(total_seconds) = self.limits.total_seconds {
            if total_seconds < 1 {
                return Err(ContractError::BadTotalSeconds(total_seconds));
            }
        }
        if self.limits.loop_threshold == Some(1) {
            return Err(ContractError::BadLoopThreshold(1));
        }
        let mut seen = std::collections::BTreeSet::new();
        for criterion in &self.acceptance {
            if !seen.insert(criterion.statement().trim()) {
                return Err(ContractError::DuplicateAcceptanceCriterion(
                    criterion.statement().to_string(),
                ));
            }
        }
        match &self.task {
            Task::Change { from_candidate, .. } => {
                if from_candidate.is_some() && self.decomposition.is_some() {
                    return Err(ContractError::DecompositionOnFromCandidate);
                }
            }
            Task::Inspect => {
                if self.decomposition.is_some() {
                    return Err(ContractError::DecompositionOnInspect);
                }
            }
            Task::Verify { .. } => {
                if self.decomposition.is_some() {
                    return Err(ContractError::DecompositionOnVerify);
                }
            }
        }
        if let Some(Decomposition::Plan(plan)) = &self.decomposition {
            plan.validate()?;
        }
        if let Some(design) = &self.design {
            let clean = !design.trim().is_empty()
                && !design.starts_with('/')
                && !std::path::Path::new(design).is_absolute()
                && !design
                    .split(['/', '\\'])
                    .any(|segment| segment.is_empty() || segment == "." || segment == "..");
            if !clean {
                return Err(ContractError::BadDesignPath(design.clone()));
            }
            if self
                .write_scope()
                .is_some_and(|scope| scope.is_match(design))
            {
                return Err(ContractError::DesignInWriteScope(design.clone()));
            }
        }
        Ok(())
    }

    /// The acceptance list's own text, for a prompt or a report that
    /// quotes criteria rather than judging their evidence.
    pub fn acceptance_statements(&self) -> Vec<String> {
        self.acceptance
            .iter()
            .map(|criterion| criterion.statement().to_string())
            .collect()
    }

    /// Canonical form: the fully materialized struct, not the source text.
    /// Two contracts that differ only in omitted defaults or key order
    /// hash identically, because defaults apply identically.
    pub fn canonical_value(&self) -> serde_json::Value {
        serde_json::to_value(self).expect("TaskContract serializes")
    }

    /// The frozen hash, taken before the first worker. Stored in the
    /// ledger and repeated in every receipt for this task.
    pub fn hash(&self) -> String {
        canonical_json_hash(&self.canonical_value())
    }
}

/// Which control groups differ between two contract revisions. The spec's
/// revision-forcing controls (objective, scope, acceptance, budget) are
/// distinguished from advisory fields so callers can require renewed
/// verification for the former (SPEC §4).
///
/// `scope` covers the declared write scope AND the decomposition: a work
/// plan partitions that scope among packages, so replacing the plan
/// changes what may be written and by whom (P13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChangedControls {
    pub objective: bool,
    pub scope: bool,
    pub acceptance: bool,
    pub budget: bool,
    pub base: bool,
    pub other: bool,
}

impl ChangedControls {
    pub fn requires_new_revision(&self) -> bool {
        self.objective || self.scope || self.acceptance || self.budget || self.base
    }

    pub fn any(&self) -> bool {
        self.requires_new_revision() || self.other
    }
}

pub fn changed_controls(old: &TaskContract, new: &TaskContract) -> ChangedControls {
    ChangedControls {
        objective: old.objective != new.objective,
        scope: old.task != new.task || old.decomposition != new.decomposition,
        acceptance: old.acceptance != new.acceptance,
        budget: old.limits != new.limits,
        base: old.base_ref != new.base_ref,
        other: old.verification_profile != new.verification_profile
            || old.review != new.review
            || old.architecture != new.architecture
            || old.risk_hints != new.risk_hints
            || old.read_hints != new.read_hints
            || old.task_type != new.task_type
            || old.design != new.design,
    }
}

/// What decides a run's task identity (SPEC's task spine): a contract
/// may declare one directly, a `--revise` flag may name one, or neither
/// is given and a fresh identity is derived from the repository and the
/// contract's own hash. A child (package) run is never linked this way —
/// it always inherits its parent's task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskLink {
    /// The contract's own `task_id`, with no `--revise` flag given.
    Declared(TaskId),
    /// A `--revise` flag, agreeing with the contract's `task_id` when
    /// one is declared.
    Revises(TaskId),
    /// Neither a declared task nor a `--revise` flag: a brand new task.
    Fresh,
}

/// A contract's declared task and a `--revise` flag name different
/// tasks. Refused before any dispatch, naming both, rather than picking
/// one silently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDisagreement {
    pub declared: TaskId,
    pub revise: TaskId,
}

impl std::fmt::Display for TaskDisagreement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the contract declares task {} but --revise names {}; a run cannot belong to both",
            self.declared, self.revise
        )
    }
}

impl std::error::Error for TaskDisagreement {}

/// Decide a run's [`TaskLink`] from what the contract declares and what
/// `--revise` names. Pure: whether either id names a task that actually
/// exists is the ledger's answer, not this function's — a caller checks
/// that separately once a [`TaskLink::Declared`] or [`TaskLink::Revises`]
/// comes back.
pub fn resolve_task_link(
    declared: Option<&TaskId>,
    revise: Option<&TaskId>,
) -> Result<TaskLink, TaskDisagreement> {
    match (declared, revise) {
        (None, None) => Ok(TaskLink::Fresh),
        (Some(declared), None) => Ok(TaskLink::Declared(declared.clone())),
        (None, Some(revise)) => Ok(TaskLink::Revises(revise.clone())),
        (Some(declared), Some(revise)) if declared == revise => {
            Ok(TaskLink::Revises(revise.clone()))
        }
        (Some(declared), Some(revise)) => Err(TaskDisagreement {
            declared: declared.clone(),
            revise: revise.clone(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"{
      "schema_version": 1,
      "kind": "change",
      "objective": "Preserve quotes and backslashes in amont list JSON output",
      "base_ref": "HEAD",
      "write_scope": ["crates/amont-runtime/**", "crates/amont/**"],
      "read_hints": ["crates/amont-runtime", "crates/amont"],
      "acceptance": [
        "Output parses as JSON and preserves original string values",
        "Existing fields and exit semantics remain unchanged",
        "The commit path acquires no external dependencies"
      ],
      "verification_profile": "rust-change",
      "architecture": {"keys": [], "scope": null},
      "risk_hints": ["public-output-contract"],
      "limits": {"attempts": 3, "wall_seconds": 1200},
      "review": "required"
    }"#;

    const VERIFY: &str = r#"{
      "schema_version": 1,
      "kind": "verify",
      "objective": "Verify the candidate of an earlier run",
      "base_ref": "HEAD",
      "write_scope": ["src/**"],
      "candidate": {"run": "run-65dc62a01e3d1-bf16", "index": 2},
      "acceptance": ["the checks pass"],
      "verification_profile": "p"
    }"#;

    #[test]
    fn a_verify_contract_names_its_candidate_and_round_trips() {
        let contract = TaskContract::from_json_str(VERIFY).expect("parses");
        assert!(contract.is_verify());
        assert_eq!(contract.kind(), Kind::Change, "judged as a change");
        assert_eq!(contract.scope_patterns(), ["src/**".to_string()]);
        let candidate = contract.candidate().expect("names a candidate");
        assert_eq!(candidate.run, "run-65dc62a01e3d1-bf16");
        assert_eq!(candidate.index, Some(2));
        let again = TaskContract::from_json_str(&serde_json::to_string(&contract).expect("json"))
            .expect("round-trips");
        assert_eq!(again, contract);
        assert_eq!(again.canonical_value()["kind"], "verify");
        // `index` is optional and absent from the canonical form when absent.
        let latest = VERIFY.replace(r#", "index": 2"#, "");
        let latest = TaskContract::from_json_str(&latest).expect("parses");
        assert_eq!(latest.candidate().expect("named").index, None);
        assert!(latest.canonical_value()["candidate"]
            .as_object()
            .expect("object")
            .get("index")
            .is_none());
    }

    #[test]
    fn a_verify_without_a_candidate_or_a_candidate_on_another_kind_is_refused() {
        let without = VERIFY.replace(
            r#""candidate": {"run": "run-65dc62a01e3d1-bf16", "index": 2},"#,
            "",
        );
        assert_eq!(
            TaskContract::from_json_str(&without).expect_err("refused"),
            ContractError::VerifyWithoutCandidate
        );
        let on_change = VERIFY.replace(r#""kind": "verify""#, r#""kind": "change""#);
        assert_eq!(
            TaskContract::from_json_str(&on_change).expect_err("refused"),
            ContractError::CandidateOnNonVerify
        );
        let empty = VERIFY.replace("run-65dc62a01e3d1-bf16", " ");
        assert_eq!(
            TaskContract::from_json_str(&empty).expect_err("refused"),
            ContractError::EmptyCandidateRun
        );
        let unscoped = VERIFY.replace(r#""write_scope": ["src/**"],"#, "");
        assert_eq!(
            TaskContract::from_json_str(&unscoped).expect_err("refused"),
            ContractError::MissingWriteScope
        );
    }

    #[test]
    fn parses_the_spec_example() {
        let c = TaskContract::from_json_str(EXAMPLE).expect("spec example parses");
        assert_eq!(c.kind(), Kind::Change);
        assert_eq!(c.review, Review::Required);
        assert_eq!(
            c.limits.attempts,
            Some(3),
            "the spec example writes its limits, so they narrow"
        );
        assert_eq!(
            c.scope_patterns(),
            ["crates/amont-runtime/**", "crates/amont/**"]
        );
        assert!(c.architecture.keys.is_empty());
        assert_eq!(c.architecture.scope, None);
    }

    /// A contract's acceptance entry is either a bare string, exactly as
    /// today, or a declared criterion carrying its own evidence — the two
    /// forms parse from one untagged field (SPEC §4, §10).
    #[test]
    fn a_declared_criterion_parses_alongside_bare_strings() {
        let json = r#"{
          "schema_version": 1,
          "kind": "change",
          "objective": "Reject malformed input",
          "base_ref": "HEAD",
          "write_scope": ["src/**"],
          "acceptance": [
            "it builds",
            {
              "statement": "the api rejects malformed input",
              "id": "rejects-malformed",
              "mandatory": true,
              "evidence": {"kind": "check", "name": "make check"}
            },
            {
              "statement": "a regression test exists",
              "mandatory": false,
              "evidence": {"kind": "test", "authorship": "model_added"}
            }
          ],
          "verification_profile": "rust-change"
        }"#;
        let c = TaskContract::from_json_str(json).expect("parses");
        assert_eq!(
            c.acceptance_statements(),
            [
                "it builds",
                "the api rejects malformed input",
                "a regression test exists"
            ]
        );
        assert_eq!(c.acceptance[1].id(), "rejects-malformed");
        assert!(c.acceptance[0].mandatory());
        assert!(!c.acceptance[2].mandatory());
        assert_eq!(
            c.acceptance[1].evidence(),
            Some(&crate::acceptance::Evidence::Check {
                name: "make check".into()
            })
        );
    }

    fn contract_with_acceptance(acceptance: &str) -> String {
        format!(
            r#"{{"schema_version": 1, "kind": "change", "objective": "o",
                "base_ref": "HEAD", "write_scope": ["src/**"],
                "acceptance": {acceptance}, "verification_profile": "p"}}"#
        )
    }

    /// The shapes orchestrating sessions actually sent (transcripts,
    /// 2026-10/11): each used to come back as "data did not match any
    /// variant of untagged enum AcceptanceEntry", naming nothing. Each
    /// now names the entry, the field or kind at fault, and the shape
    /// that parses — and a nested unknown field is never reported as the
    /// contract's own.
    #[test]
    fn a_misshapen_acceptance_entry_names_the_entry_the_fault_and_the_shape() {
        let cases = [
            (
                r#"["it builds", {"criterion": "x", "evidence": {"kind": "check", "name": "c"}}]"#,
                "unknown field `criterion`",
            ),
            (
                r#"[{"statement": "x", "evidence": {"kind": "report"}}]"#,
                "unknown variant `report`",
            ),
            (r#"[{"statement": "x"}]"#, "missing field `evidence`"),
            (r#"[42]"#, "got a number"),
        ];
        for (index, (acceptance, fault)) in cases.into_iter().enumerate() {
            let error = TaskContract::from_json_str(&contract_with_acceptance(acceptance))
                .expect_err("refused");
            let ContractError::Misshapen(msg) = &error else {
                panic!("case {index}: expected Misshapen, got {error:?}");
            };
            assert!(msg.contains(fault), "case {index}: {msg}");
            assert!(
                msg.contains("\"statement\""),
                "case {index} names the shape: {msg}"
            );
            assert!(!msg.contains("untagged enum"), "case {index}: {msg}");
        }
        let error = TaskContract::from_json_str(&contract_with_acceptance(
            r#"["a", {"criterion": "x", "evidence": {"kind": "check", "name": "c"}}]"#,
        ))
        .expect_err("refused");
        assert!(error.to_string().contains("acceptance[1]"), "{error}");
    }

    /// P5: a scope is untrusted input. A pattern that cannot bound
    /// anything is refused where the contract is parsed, naming the
    /// pattern — not after a worker ran, as a git error.
    #[test]
    fn a_scope_pattern_that_cannot_bound_anything_is_refused_by_name() {
        let with_scope = |scope: &str| {
            EXAMPLE.replace(
                "[\"crates/amont-runtime/**\", \"crates/amont/**\"]",
                &format!("[{scope}]"),
            )
        };
        for (scope, problem) in [
            ("\"/etc/**\"", ScopeProblem::Absolute),
            ("\"../other-repo/**\"", ScopeProblem::LeavesTheScope),
            ("\"src/../../x\"", ScopeProblem::LeavesTheScope),
            ("\"   \"", ScopeProblem::Empty),
        ] {
            let error = TaskContract::from_json_str(&with_scope(scope)).unwrap_err();
            let ContractError::BadWriteScopePattern {
                pattern,
                problem: found,
            } = &error
            else {
                panic!("scope {scope} must be refused, got {error:?}");
            };
            assert_eq!(found, &problem);
            assert!(
                scope.contains(pattern.as_str()),
                "the error names the pattern: {error}"
            );
        }
        // A glob globset cannot compile.
        let error = TaskContract::from_json_str(&with_scope("\"src/[unclosed/**\"")).unwrap_err();
        assert!(
            matches!(
                &error,
                ContractError::BadWriteScopePattern {
                    problem: ScopeProblem::NotAGlob(_),
                    ..
                }
            ),
            "got {error:?}"
        );
        assert!(error.to_string().contains("src/[unclosed/**"), "{error}");
    }

    #[test]
    fn a_compiled_scope_matches_repository_relative_paths() {
        let scope =
            WriteScope::compile(vec!["crates/**".into(), "Cargo.toml".into()]).expect("compiles");
        assert!(scope.is_match("crates/greenlift/src/main.rs"));
        assert!(scope.is_match("Cargo.toml"));
        assert!(!scope.is_match("docs/x.md"));
        assert_eq!(scope.patterns(), ["crates/**", "Cargo.toml"]);
    }

    #[test]
    fn rejects_unknown_fields() {
        let bad = EXAMPLE.replace(
            "\"kind\": \"change\"",
            "\"kind\": \"change\", \"effort\": \"high\"",
        );
        assert_eq!(
            TaskContract::from_json_str(&bad).unwrap_err(),
            ContractError::UnknownField("effort".into())
        );
    }

    #[test]
    fn rejects_wrong_schema_version() {
        let bad = EXAMPLE.replace("schema_version\": 1", "schema_version\": 2");
        assert_eq!(
            TaskContract::from_json_str(&bad).unwrap_err(),
            ContractError::UnsupportedSchemaVersion(2)
        );
    }

    #[test]
    fn accepts_version_alias() {
        let aliased = EXAMPLE.replace("schema_version", "version");
        let c = TaskContract::from_json_str(&aliased).expect("version alias parses");
        assert_eq!(c.schema_version, 1);
    }

    #[test]
    fn change_requires_write_scope() {
        let bad = EXAMPLE.replace(
            "\"write_scope\": [\"crates/amont-runtime/**\", \"crates/amont/**\"],",
            "",
        );
        assert_eq!(
            TaskContract::from_json_str(&bad).unwrap_err(),
            ContractError::MissingWriteScope
        );
    }

    /// P11: an inspect with a scope is not something `validate` catches,
    /// it is something no constructor produces. The wire form is still
    /// refused by name, for a contract file that spells it.
    #[test]
    fn inspect_rejects_write_scope() {
        let bad = EXAMPLE.replace("\"kind\": \"change\"", "\"kind\": \"inspect\"");
        assert_eq!(
            TaskContract::from_json_str(&bad).unwrap_err(),
            ContractError::WriteScopeOnInspect
        );
        let mut c = TaskContract::from_json_str(EXAMPLE).expect("parses");
        c.task = Task::Inspect;
        assert_eq!(c.write_scope(), None);
        assert!(c.scope_patterns().is_empty());
        c.validate().expect("inspect without write scope validates");
    }

    #[test]
    fn rejects_empty_and_duplicate_acceptance() {
        let mut c = TaskContract::from_json_str(EXAMPLE).expect("parses");
        c.acceptance.clear();
        assert_eq!(c.validate().unwrap_err(), ContractError::EmptyAcceptance);
        c.acceptance = vec!["same".into(), "same".into()];
        assert_eq!(
            c.validate().unwrap_err(),
            ContractError::DuplicateAcceptanceCriterion("same".into())
        );
    }

    #[test]
    fn hash_is_stable_under_key_order_and_materialized_defaults() {
        let a = TaskContract::from_json_str(EXAMPLE).expect("parses");
        let reordered: serde_json::Value = serde_json::from_str(&EXAMPLE.replace(
            "{\n      \"schema_version\": 1,\n      \"kind\": \"change\",",
            "{\n      \"kind\": \"change\",\n      \"schema_version\": 1,",
        ))
        .expect("parses");
        let b: TaskContract = serde_json::from_value(reordered).expect("parses");
        assert_eq!(a.hash(), b.hash());

        let minimal = r#"{
          "schema_version": 1, "kind": "inspect",
          "objective": "o", "base_ref": "HEAD",
          "acceptance": ["evidence"], "verification_profile": "p"
        }"#;
        let m1 = TaskContract::from_json_str(minimal).expect("parses");
        let mut m2 = m1.clone();
        m2.limits = Limits::default();
        assert_eq!(m1.hash(), m2.hash(), "omitted limits hash as their default");
        assert_eq!(m1.review, Review::Optional);
    }

    fn plan_with_ids(first: &str, second: &str) -> WorkPlan {
        let package = |id: &str| WorkPackage {
            id: id.into(),
            objective: "do the thing".into(),
            write_scope: vec!["src/**".into()],
            depends_on: Vec::new(),
            acceptance: vec!["it builds".into()],
        };
        WorkPlan {
            packages: vec![package(first), package(second)],
            integration_acceptance: vec!["the whole thing builds".into()],
            limits: PlanLimits::default(),
        }
    }

    /// R11: the scheduler sizes a plan's worst case as `packages x
    /// attempts_per_package`. Both factors are contract-supplied — and
    /// under `"decomposition": "propose"` they are model output — so a
    /// plan that declares limits beyond a bounded decomposition is
    /// refused here, before anything multiplies them.
    #[test]
    fn a_plans_own_limits_are_bounded() {
        let mut plan = plan_with_ids("api", "web");
        plan.limits.attempts_per_package = u32::MAX;
        let err = plan.validate().expect_err("an unbounded attempt count");
        assert!(
            matches!(
                err,
                ContractError::PlanLimitTooLarge {
                    field: "attempts_per_package",
                    ..
                }
            ),
            "{err}"
        );
        assert!(err.to_string().contains("attempts_per_package"), "{err}");

        let mut plan = plan_with_ids("api", "web");
        plan.limits.max_packages = u32::MAX;
        let err = plan.validate().expect_err("an unbounded package count");
        assert!(
            matches!(
                err,
                ContractError::PlanLimitTooLarge {
                    field: "max_packages",
                    ..
                }
            ),
            "{err}"
        );

        // The defaults, and the outer bounds themselves, are fine.
        let mut plan = plan_with_ids("api", "web");
        plan.limits.max_packages = MAX_PLAN_PACKAGES;
        plan.limits.attempts_per_package = MAX_ATTEMPTS_PER_PACKAGE;
        plan.validate().expect("the bounds themselves are allowed");
    }

    // SPEC §19 + the scheduler: a package id is a directory name on disk,
    // and under `"decomposition": "propose"` it is model output.
    #[test]
    fn plan_package_ids_are_safe_path_components() {
        plan_with_ids("api", "web-ui_2")
            .validate()
            .expect("ordinary ids validate");

        for bad in ["../x", "/abs", "a/b", ".hidden", "-lead", "x y", "é"] {
            assert_eq!(
                plan_with_ids(bad, "ok").validate().unwrap_err(),
                ContractError::PlanBadPackageId(bad.into()),
                "id `{bad}` must be refused"
            );
        }
        // Empty is caught by the earlier empty/duplicate rule.
        assert_eq!(
            plan_with_ids("", "ok").validate().unwrap_err(),
            ContractError::PlanDuplicatePackage(String::new())
        );
        // 64 characters is the ceiling; 65 is refused.
        let long = "a".repeat(64);
        plan_with_ids(&long, "ok")
            .validate()
            .expect("64 characters fit");
        let too_long = "a".repeat(65);
        assert_eq!(
            plan_with_ids(&too_long, "ok").validate().unwrap_err(),
            ContractError::PlanBadPackageId(too_long)
        );
    }

    #[test]
    fn revision_classification() {
        let base = TaskContract::from_json_str(EXAMPLE).expect("parses");
        let mut new = base.clone();
        assert!(!changed_controls(&base, &new).any());
        new.objective = "different".into();
        assert!(changed_controls(&base, &new).objective);
        new = base.clone();
        new.limits.attempts = Some(2);
        assert!(changed_controls(&base, &new).budget);
        new = base.clone();
        new.read_hints.push("extra".into());
        let changed = changed_controls(&base, &new);
        assert!(changed.other && !changed.requires_new_revision());
        new = base.clone();
        new.base_ref = "main".into();
        assert!(changed_controls(&base, &new).requires_new_revision());
    }

    /// P13: a work plan partitions the declared scope among packages, so
    /// replacing it changes who may write what. It used to land in no
    /// group at all, and the revision read as unchanged.
    #[test]
    fn a_changed_decomposition_is_a_scope_change() {
        let base = TaskContract::from_json_str(EXAMPLE).expect("parses");
        let mut new = base.clone();
        new.decomposition = Some(Decomposition::Mode(DecompositionMode::Propose));
        let changed = changed_controls(&base, &new);
        assert!(changed.scope, "a new decomposition is a scope change");
        assert!(changed.requires_new_revision());

        let mut narrowed = base.clone();
        narrowed.task = Task::change(vec!["crates/amont/**".into()]).expect("compiles");
        assert!(changed_controls(&base, &narrowed).scope);
    }

    /// The canonical hash of a contract that declares neither a
    /// `task_id` nor a single declared acceptance criterion must not
    /// move. `task_id` is omitted from the wire form when absent, and an
    /// acceptance entry written as a bare string still serializes as
    /// that string — untagged — so every hash minted before either
    /// package stays valid.
    /// The pinned value was read off the BASE commit (2f37f80), before
    /// this work existed: a golden hash a candidate pins from its own
    /// output cannot tell "unchanged" from "changed and re-pinned".
    #[test]
    fn example_contract_hash_is_unchanged_by_task_linking_or_criteria() {
        let c = TaskContract::from_json_str(EXAMPLE).expect("parses");
        assert_eq!(
            c.hash(),
            "f7dc319ede171adadcff2b569e6fc88459a1884d321240d66eb10bf25efd94bd"
        );
    }

    /// `task_id` round-trips through the wire form, and is omitted
    /// entirely — not written as `null` — when the contract declares
    /// none.
    #[test]
    fn task_id_is_omitted_when_absent_and_round_trips_when_present() {
        let without = TaskContract::from_json_str(EXAMPLE).expect("parses");
        assert_eq!(without.task_id, None);
        let value = without.canonical_value();
        assert!(
            !value.as_object().expect("object").contains_key("task_id"),
            "an absent task_id must not appear in the canonical form at all: {value}"
        );

        let mut with = without.clone();
        with.task_id = Some(TaskId::from_stored("task-declared0000"));
        let text = serde_json::to_string(&with).expect("serializes");
        let parsed = TaskContract::from_json_str(&text).expect("round-trips");
        assert_eq!(parsed.task_id, with.task_id);
    }

    /// The full (contract declares a task or not) x (flag given or not)
    /// x (they agree or not) matrix `resolve_task_link` decides.
    #[test]
    fn resolve_task_link_covers_every_combination() {
        let a = TaskId::from_stored("task-aaaaaaaaaaaaaaaa");
        let b = TaskId::from_stored("task-bbbbbbbbbbbbbbbb");

        // Neither declares nor revises: a fresh task.
        assert_eq!(resolve_task_link(None, None), Ok(TaskLink::Fresh));

        // Declares, no flag: the declared task.
        assert_eq!(
            resolve_task_link(Some(&a), None),
            Ok(TaskLink::Declared(a.clone()))
        );

        // No declaration, a flag: revises the named task.
        assert_eq!(
            resolve_task_link(None, Some(&a)),
            Ok(TaskLink::Revises(a.clone()))
        );

        // Both, and they agree: revises the (shared) task.
        assert_eq!(
            resolve_task_link(Some(&a), Some(&a)),
            Ok(TaskLink::Revises(a.clone()))
        );

        // Both, and they disagree: refused, naming both.
        let err = resolve_task_link(Some(&a), Some(&b)).unwrap_err();
        assert_eq!(
            err,
            TaskDisagreement {
                declared: a.clone(),
                revise: b.clone(),
            }
        );
        assert!(err.to_string().contains(a.as_str()));
        assert!(err.to_string().contains(b.as_str()));
    }

    const TYPED_BASE: &str = r#"{
      "schema_version": 1,
      "kind": "change",
      "objective": "Preserve quotes",
      "base_ref": "HEAD",
      "write_scope": ["src/**"],
      "acceptance": ["it builds"],
      "verification_profile": "rust-change"__EXTRA__
    }"#;

    fn typed(extra: &str) -> Result<TaskContract, ContractError> {
        TaskContract::from_json_str(&TYPED_BASE.replace("__EXTRA__", extra))
    }

    #[test]
    fn a_contract_with_each_task_type_round_trips() {
        for task_type in TaskType::DECLARABLE {
            let extra = format!(r#", "task_type": "{}""#, task_type.as_str());
            let contract = typed(&extra).expect("a declared type parses");
            assert_eq!(contract.task_type, Some(task_type));
            let again: TaskContract =
                serde_json::from_value(contract.canonical_value()).expect("round trips");
            assert_eq!(again, contract);
            assert_eq!(again.canonical_value()["task_type"], task_type.as_str());
        }
    }

    #[test]
    fn an_unknown_or_unclassified_task_type_is_refused_naming_the_eight() {
        for text in ["chore", "unclassified", "Feature", ""] {
            let err = typed(&format!(r#", "task_type": "{text}""#)).unwrap_err();
            assert_eq!(err, ContractError::UnknownTaskType(text.to_string()));
            let message = err.to_string();
            for declared in TaskType::DECLARABLE {
                assert!(
                    message.contains(declared.as_str()),
                    "`{message}` names {declared}"
                );
            }
        }
    }

    #[test]
    fn the_stored_spellings_include_unclassified_and_the_taxonomy_is_versioned() {
        assert_eq!(TASK_TYPE_TAXONOMY_VERSION, 1);
        assert_eq!(
            TaskType::parse_stored("unclassified"),
            Some(TaskType::Unclassified)
        );
        assert_eq!(TaskType::parse_declared("unclassified"), None);
        assert_eq!(
            TaskType::parse_stored("review-fix"),
            Some(TaskType::ReviewFix)
        );
    }

    /// The hash of this contract, taken by the code before `task_type` and
    /// `design` existed.
    #[test]
    fn a_typeless_and_designless_contract_hashes_as_it_always_did() {
        let contract = typed("").expect("parses");
        let canonical = contract.canonical_value();
        assert!(canonical.get("task_type").is_none());
        assert!(canonical.get("design").is_none());
        let before = TaskContract::from_json_str(
            r#"{"schema_version":1,"kind":"change","objective":"Preserve quotes","base_ref":"HEAD","write_scope":["src/**"],"acceptance":["it builds"],"verification_profile":"rust-change"}"#,
        )
        .expect("parses");
        assert_eq!(
            before.hash(),
            "f75e729fd56b6ff44e96fffd7036a09b7fd53a2008665c2d3c541ff232a84baf"
        );
    }

    #[test]
    fn a_type_or_a_design_changes_the_hash() {
        let plain = typed("").expect("parses").hash();
        let with_type = typed(r#", "task_type": "ui""#).expect("parses").hash();
        let with_design = typed(r#", "design": "docs/d.md""#).expect("parses").hash();
        assert_ne!(plain, with_type);
        assert_ne!(plain, with_design);
    }

    #[test]
    fn a_design_inside_the_write_scope_or_not_a_clean_path_is_refused() {
        assert_eq!(
            typed(r#", "design": "src/design.md""#).unwrap_err(),
            ContractError::DesignInWriteScope("src/design.md".into())
        );
        for bad in ["/etc/d.md", "../d.md", "docs//d.md", "./d.md", " "] {
            assert_eq!(
                typed(&format!(r#", "design": "{bad}""#)).unwrap_err(),
                ContractError::BadDesignPath(bad.into()),
                "{bad}"
            );
        }
        assert!(typed(r#", "design": "docs/plans/d.md""#).is_ok());
    }
}
