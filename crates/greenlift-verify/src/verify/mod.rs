//! Verification and acceptance (SPEC §10, §18).
//!
//! Verification runs after all candidate-writing descendants have stopped
//! or relinquished their write leases, against an immutable copy of the
//! candidate — a verification worktree checked out at the candidate SHA,
//! so no concurrent worker can modify what is being verified. Record
//! identity, base SHA, contract hash, policy hash, commands, exit
//! statuses, timeouts and log hashes. Preflight captures baseline
//! failures; existing failures are never silently waived. A skipped,
//! inert, unavailable or untrusted required check is a gap, not a pass.
//! An accepted receipt is bound to one candidate and does not authorize
//! merge or survive edits.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use greenlift_admission::workspace::{Git, WorkspaceError};
use greenlift_core::acceptance::{AcceptanceEntry, Evidence};
use greenlift_core::contract::Kind;
use greenlift_core::procs::Ended;
use greenlift_policy::policy::{named_command, DependencyMode, Integrations, VerificationProfile};

mod amont;
mod baseline;
mod end;
mod follow;
mod heavy;
mod holdout_run;
mod junit;
mod receipt;
mod run;
mod settle;
pub mod stamps;
#[cfg(all(test, unix))]
mod terminal_tests;

pub use amont::*;
pub use baseline::*;
pub use end::CheckEnd;
pub use heavy::{
    ancestor_holds_slots, child_environment, default_heavy_commands, dispatch_id, heavy_cap,
    host_plan, host_queue_for, host_share, logical_cores, overweight, parallelism,
    queue_ended_reason, stall_window_for, Admitted, Ask, HeavyAdmission, HostMarker, HostPlan,
    HostQueue, HostSlots, HostSlotsOff, Jitter, Judged, KeptSlot, LeaseStop, Placement,
    SeededJitter, SetupSlot, Sleeper, SlotLineEnd, ThreadSleeper, Tries, ANNOUNCE_EVERY,
    HOST_SLOT_ENV, LEASE_HEARTBEAT_EVERY, UNATTRIBUTED_SESSION_PREFIX,
};
pub use holdout_run::{HoldoutAttempt, HoldoutRun, HoldoutTest, HoldoutVerdict};
pub use junit::{parse_junit, parse_report, JunitArtifact, JunitError, JunitReport, TestOutcome};
pub use receipt::*;
pub use run::*;
pub use settle::*;

/// Why verification could not be carried out as the policy declares it.
/// Distinct from a check that RAN and failed: this is the plan itself
/// being unusable, which blocks rather than fails (SPEC §10).
#[derive(Debug)]
pub enum VerifyError {
    /// A verification-input pattern is not a glob. Named, and blocking —
    /// the same treatment `check_scope` gives a malformed write scope,
    /// because a pattern nobody can compile protects nothing (audit V8).
    BadPattern {
        pattern: String,
        detail: String,
    },
    /// A command declares a timeout of zero. A check that is given no
    /// time is not a check; it was quietly rounded up to one second.
    ZeroTimeout {
        argv: Vec<String>,
    },
    /// The command was not admitted: a queue outlasted a budget, the
    /// run was cancelled in it, or the coordinator refused or was
    /// unreachable. Nothing was started.
    Lease(LeaseStop),
    Io(std::io::Error),
}

impl VerifyError {
    /// Does this error say the disk is full (SPEC §10)?
    pub fn is_storage_full(&self) -> bool {
        matches!(self, VerifyError::Io(e) if greenlift_core::storage_full::is_full(e))
    }
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadPattern { pattern, detail } => write!(
                f,
                "verification input pattern `{pattern}` is not a valid glob: {detail}"
            ),
            Self::ZeroTimeout { argv } => write!(
                f,
                "the verification command `{}` declares timeout_seconds = 0; give it a time or remove it",
                argv.join(" ")
            ),
            Self::Lease(stop) => write!(f, "{stop}"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for VerifyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::BadPattern { .. } | Self::ZeroTimeout { .. } | Self::Lease(_) => None,
        }
    }
}

impl From<std::io::Error> for VerifyError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckOutcome {
    pub label: String,
    pub argv: Vec<String>,
    /// How the check's process ended. A status of zero is the only pass;
    /// a timeout, a cancellation and a signal are each a distinct
    /// failure, which `exit: None, timed_out: false` could not say. A
    /// receipt written before this field existed reads as unrecorded,
    /// which never passes (#108).
    pub ended: CheckEnd,
    pub log_path: String,
    pub log_sha256: String,
    /// The command's JUnit report, when it declared one: the per-test
    /// results, or the recorded fact that the file was missing or
    /// unparseable. Absent for a command that declared none, and for a
    /// receipt written before this field existed. It never changes
    /// `ended`, which stays the command's own exit status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub junit: Option<JunitReport>,
    /// Every attempt of a check that was run again (`retry`), in order,
    /// the last one being what the fields above describe. Empty for a check
    /// that ran once, so older receipts read and write unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attempts: Vec<Attempt>,
    /// A check that failed and then passed on a retry: a pass, marked.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flaky: bool,
    /// Why a flaky pass was marked: `timed_out_then_passed` when the check
    /// ended on its own time limit and passed on the one extra run. Absent
    /// for an ordinary declared-retry flake.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flaky_reason: Option<String>,
    /// The time limit this run started with, in milliseconds: the check's
    /// own, or less when a run budget clipped it. Zero in a receipt written
    /// before this field existed.
    #[serde(default)]
    pub applied_limit_ms: u64,
    /// The applied limit was below the check's own: a budget cut it, so a
    /// timeout is the budget's and the check is not run again for it.
    #[serde(default)]
    pub clipped: bool,
    /// When this run waited, started and ended (the last attempt's, as for
    /// the fields above). Absent in a receipt written before timings were
    /// recorded, and for an outcome that never ran here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<CheckTiming>,
    /// The log prefix of the attempt that actually ran this check
    /// (`attempt1`) when this verification carried the pass over from it
    /// instead of running it: same candidate, nothing to learn from a
    /// second run. Absent for a check run here, and in every receipt written
    /// before carrying existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried_from: Option<String>,
    /// The gate ids an `amont run --stamp` command passed under `warn`,
    /// when that is why it exited 4 (greengate#566, f167): such a check is a
    /// pass although its status is not zero. Empty for every other check,
    /// and in a receipt written before this field existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passed_under_warn: Vec<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// One run of a check that was run more than once: how it ended and the
/// hash of its own log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub ended: CheckEnd,
    pub log_path: String,
    pub log_sha256: String,
    /// The limit this attempt started with, in milliseconds.
    #[serde(default)]
    pub applied_limit_ms: u64,
    /// A run budget cut the limit below the check's own.
    #[serde(default)]
    pub clipped: bool,
    /// This attempt's own timing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<CheckTiming>,
}

/// When one run of a check waited for admission, started and ended:
/// wall-clock instants in RFC 3339 UTC, and the two durations a report
/// aggregates. Without them no saving from skipping or caching a check can
/// be measured (decisions `one-verdict-per-tree`, t09).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckTiming {
    /// Just before the run asked for admission (tokens, host slots, disk).
    pub queued_at: String,
    /// When admission returned; absent when the run was cancelled queued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admitted_at: Option<String>,
    /// When the command was spawned; absent when it never was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// When the run ended and its tokens went back.
    pub ended_at: String,
    /// Milliseconds between `queued_at` and admission.
    #[serde(default)]
    pub slot_wait_ms: u64,
    /// Milliseconds the command itself ran.
    #[serde(default)]
    pub run_ms: u64,
    /// The outcome was reused, not run now (a cached baseline, or the
    /// base's outcome for a candidate identical to it): the instants are
    /// the original run's.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cached: bool,
}

/// Now, as the RFC 3339 UTC instant a [`CheckTiming`] records.
fn wall_clock() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

impl CheckOutcome {
    fn attempt(&self) -> Attempt {
        Attempt {
            ended: self.ended,
            log_path: self.log_path.clone(),
            log_sha256: self.log_sha256.clone(),
            applied_limit_ms: self.applied_limit_ms,
            clipped: self.clipped,
            timing: self.timing.clone(),
        }
    }

    /// The same outcome, reused rather than run now: its timing (and each
    /// attempt's) is marked `cached`, so a report never counts it as work.
    pub fn reused(mut self) -> Self {
        let mark = |timing: &mut Option<CheckTiming>| {
            if let Some(timing) = timing {
                timing.cached = true;
            }
        };
        mark(&mut self.timing);
        for attempt in &mut self.attempts {
            mark(&mut attempt.timing);
        }
        self
    }

    /// The same pass, carried from the attempt `from` that ran it rather
    /// than run now: marked `cached` like a reuse, and naming that attempt.
    /// A pass already carried keeps the attempt that ran it, so a chain of
    /// carries names the origin and never an intermediate attempt.
    pub fn carried(mut self, from: &str) -> Self {
        let origin = self.carried_from.take().unwrap_or_else(|| from.to_string());
        let mut carried = self.reused();
        carried.carried_from = Some(origin);
        carried
    }

    /// A check fails unless its process exited 0, or it is an `amont run
    /// --stamp` whose only unstamped gates passed under `warn` (f167).
    pub fn failed(&self) -> bool {
        let warn_pass = self.ended.recorded() == Some(Ended::Exited(stamps::EXIT_UNSTAMPED))
            && !self.passed_under_warn.is_empty();
        !self.ended.succeeded() && !warn_pass
    }

    /// The failing tests of this check's COMPLETE JUnit report, else
    /// `None` (see [`JunitReport::complete_failing_tests`]).
    pub fn complete_failing_tests(&self) -> Option<BTreeSet<String>> {
        let exited_nonzero =
            matches!(self.ended.recorded(), Some(Ended::Exited(code)) if code != 0);
        self.junit.as_ref()?.complete_failing_tests(exited_nonzero)
    }
}

/// One failing check whose failing tests all fail at the base too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreexistingTests {
    pub check: String,
    /// The base's failing tests.
    pub base: Vec<String>,
    /// The candidate's failing tests, a subset of `base`.
    pub candidate: Vec<String>,
}

/// The guarded pre-existing shortcut (plan C1): every failure is a failed
/// check, each such check has complete JUnit at the base and on the
/// candidate with the candidate's failing tests a subset of the base's,
/// and no criterion names such a check or one of those tests. `None`
/// means today's rule applies.
pub fn guarded_preexisting(
    failures: &[String],
    base: &[CheckOutcome],
    candidate: &[CheckOutcome],
    profile: &VerificationProfile,
    acceptance: &[AcceptanceEntry],
) -> Option<Vec<PreexistingTests>> {
    let failed: Vec<&CheckOutcome> = candidate.iter().filter(|check| check.failed()).collect();
    let only_checks = !failed.is_empty()
        && failures.len() == failed.len()
        && failed.iter().all(|check| failures.contains(&check.label));
    if !only_checks {
        return None;
    }
    let mut found = Vec::new();
    for check in failed {
        let base_check = base.iter().find(|b| b.label == check.label)?;
        let base_failing = base_check.complete_failing_tests()?;
        let candidate_failing = check.complete_failing_tests()?;
        if !candidate_failing.is_subset(&base_failing) {
            return None;
        }
        found.push(PreexistingTests {
            check: check.label.clone(),
            base: base_failing.into_iter().collect(),
            candidate: candidate_failing.into_iter().collect(),
        });
    }
    let targeted = acceptance.iter().any(|entry| match entry.evidence() {
        Some(Evidence::Check { name }) => named_command(profile, name)
            .is_some_and(|spec| found.iter().any(|f| f.check == check_label(spec))),
        Some(Evidence::Test {
            name: Some(test), ..
        }) => found
            .iter()
            .any(|f| f.base.contains(test) || f.candidate.contains(test)),
        Some(Evidence::Test { name: None, .. })
        | Some(Evidence::LlmReview)
        | Some(Evidence::HumanSignOff)
        | Some(Evidence::AmontGate { .. })
        | Some(Evidence::Holdout { .. })
        | None => false,
    });
    (!targeted).then_some(found)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerificationReport {
    pub candidate_sha: String,
    pub base_sha: String,
    pub contract_hash: String,
    pub policy_hash: String,
    pub checks: Vec<CheckOutcome>,
    /// Required checks that were skipped, inert, unavailable or
    /// untrusted: gaps, never passes (SPEC §10).
    pub gaps: Vec<String>,
    /// Gaps about the profile's own checks that an inspection does not
    /// judge: its report is the deliverable (SPEC §10). Visible, never
    /// a pass.
    #[serde(default)]
    pub gaps_not_judged: Vec<String>,
    /// What the report is read with that is not a gap in the profile's
    /// checks: a note on how the run was judged (SPEC §10).
    #[serde(default)]
    pub notes: Vec<String>,
    /// Failures that also failed at the base: visible, not waived
    /// automatically (SPEC §10).
    pub baseline_failures: Vec<String>,
    pub amont_bypasses: Vec<String>,
    pub amont_downgrades: Vec<String>,
    /// Verification inputs the candidate changed (build manifests, tests,
    /// the commands themselves): reviewed explicitly, never silently
    /// accepted (SPEC §10).
    #[serde(default)]
    pub verification_inputs_changed: Vec<String>,
    /// Optional integrations that were not available: reported, never
    /// counted as passed (SPEC §5).
    #[serde(default)]
    pub integration_gaps: Vec<String>,
    /// Whether the baseline results came from the cache (SPEC §18) or a
    /// fresh run at the base.
    #[serde(default)]
    pub baseline_cached: bool,
    /// Why the baseline was not cacheable, when the profile asked for
    /// caching and the toolchain could not be identified (audit V2).
    #[serde(default)]
    pub baseline_cache_refused: Option<CacheRefused>,
    /// Whether the baseline run was skipped because amont reported every
    /// profile gate stamped or attested on the base tree (t04): a proven
    /// base is green, so it has no pre-existing failures.
    #[serde(default)]
    pub baseline_proven: bool,
    /// Whether no base run happened up front (ADR-0013): the base was
    /// neither cached nor proven, so it was checked only on a red
    /// candidate, and only on its red checks. `baseline_failures` holds
    /// what that on-demand run found.
    #[serde(default)]
    pub baseline_deferred: bool,
}
impl VerificationReport {
    pub fn accepted(&self) -> bool {
        self.gaps.is_empty() && self.checks.iter().all(|check| !check.failed())
    }

    /// An inspection is accepted when nothing is a gap and every failed
    /// check already failed at the base: it changes nothing, so a base
    /// failure is not its to repair (SPEC §10).
    pub fn accepted_inspection(&self) -> bool {
        self.gaps.is_empty() && self.new_failures().is_empty()
    }

    /// The acceptance rule of this kind of contract.
    pub fn accepted_for(&self, kind: Kind) -> bool {
        match kind {
            Kind::Change => self.accepted(),
            Kind::Inspect => self.accepted_inspection(),
        }
    }

    pub fn new_failures(&self) -> Vec<String> {
        new_failure_labels(&self.checks, &self.baseline_failures)
    }
}

/// The checks that failed and did not fail at the base: the one
/// definition of a new failure (SPEC §10).
pub fn new_failure_labels(checks: &[CheckOutcome], baseline_failures: &[String]) -> Vec<String> {
    checks
        .iter()
        .filter(|check| check.failed())
        .filter(|check| !baseline_failures.contains(&check.label))
        .map(|check| check.label.clone())
        .collect()
}

/// What verification IS, as opposed to what it tests: build manifests,
/// lockfiles, toolchain pins, the check runner's own configuration, and
/// any repository-relative program the profile runs. A candidate that
/// edits one of these does not pass the checks — it changes them, and
/// the tree the checks ran on is no longer the tree the policy
/// described. SPEC §9 puts that in the user's hands ("changes protected
/// verification → needs_decision"): no model review can settle whether
/// relaxing a lockfile or a build flag is what the task wanted.
/// Matched by BASENAME at any depth: a monorepo keeps its manifests in
/// `apps/web/package.json` and `services/api/go.mod`, and a root-anchored
/// list left a candidate free to edit those and be accepted without the
/// user ever deciding on it (audit V9). The bare spellings are kept
/// beside the `**/` ones so a root-level file matches whatever a glob
/// engine does with a leading `**/`.
pub const POLICY_VERIFICATION_INPUTS: &[&str] = &[
    "Makefile",
    "makefile",
    "GNUmakefile",
    "justfile",
    "**/Makefile",
    "**/makefile",
    "**/GNUmakefile",
    "**/justfile",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rust-toolchain",
    "**/Cargo.toml",
    "**/Cargo.lock",
    "**/rust-toolchain.toml",
    "**/rust-toolchain",
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    "**/package.json",
    "**/package-lock.json",
    "**/npm-shrinkwrap.json",
    "**/pnpm-lock.yaml",
    "**/pnpm-workspace.yaml",
    "**/yarn.lock",
    "**/bun.lock",
    "**/bun.lockb",
    "pyproject.toml",
    "requirements*.txt",
    "uv.lock",
    "poetry.lock",
    "Pipfile",
    "Pipfile.lock",
    "**/pyproject.toml",
    "**/requirements*.txt",
    "**/uv.lock",
    "**/poetry.lock",
    "**/Pipfile",
    "**/Pipfile.lock",
    "go.mod",
    "go.sum",
    "**/go.mod",
    "**/go.sum",
    "Gemfile",
    "Gemfile.lock",
    "**/Gemfile",
    "**/Gemfile.lock",
    "composer.json",
    "composer.lock",
    "**/composer.json",
    "**/composer.lock",
    "**/pytest.ini",
    "**/tox.ini",
];

/// The test tree: the cases and fixtures the checks execute. SPEC §10
/// explicitly invites candidates to add regression tests ("requested
/// behavior may need new regression tests"), so an edit here is normal
/// work — it just cannot go in unlooked-at, because a deleted or
/// loosened test weakens the contract as surely as a changed command.
/// That is the "explicit review" of §10, not a `needs_decision`.
pub const TEST_TREE_INPUTS: &[&str] = &[
    "**/tests/**",
    "**/test/**",
    "**/__tests__/**",
    "**/*_test.*",
    "**/*.test.*",
    "**/*.spec.*",
    "**/test_*.*",
    "**/conftest.py",
    "**/fixtures/**",
];

/// The policy-class patterns for a profile: the built-in list, the
/// profile's own `inputs` declarations (the repository naming what its
/// verdict depends on), and each command's program when it lives in the
/// repository (`./scripts/check.sh`) — the commands' own inputs.
pub fn verification_inputs(profile: &VerificationProfile) -> Vec<String> {
    let mut patterns: Vec<String> = POLICY_VERIFICATION_INPUTS
        .iter()
        .map(|p| p.to_string())
        .collect();
    patterns.extend(profile.inputs.iter().cloned());
    // A repository-relative setup program (`./scripts/bootstrap.sh`) is
    // verification too: it decides what the commands run against.
    for command in profile.setup.iter().chain(&profile.commands) {
        if let Some(program) = command.argv.first() {
            let relative = program.trim_start_matches("./");
            if program.starts_with("./") || program.contains('/') && !program.starts_with('/') {
                patterns.push(relative.to_string());
            }
        }
    }
    patterns.sort();
    patterns.dedup();
    patterns
}

/// Verification inputs a candidate touched, split by what the two
/// classes mean for the run. Only path classes are detectable: a
/// `#[cfg(test)]` module inside a source file is a test too, and nothing
/// here can see it — which is why `tests` is a review, not a proof.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TouchedInputs {
    /// Changes the user decides on (`needs_decision`).
    pub policy: Vec<String>,
    /// Changes a reviewer judges (review required).
    pub tests: Vec<String>,
}

impl TouchedInputs {
    pub fn is_empty(&self) -> bool {
        self.policy.is_empty() && self.tests.is_empty()
    }

    /// Every touched input, policy class first — what the receipt
    /// records and what a reviewer is shown.
    pub fn all(&self) -> Vec<String> {
        let mut all = self.policy.clone();
        all.extend(self.tests.iter().cloned());
        all
    }
}

/// Compile a pattern list. A pattern that will not compile BLOCKS, with
/// its own text in the message: dropping it silently left the input it
/// was written to protect unprotected, while `check_scope` refuses the
/// very same mistake in a write scope (audit V8).
pub fn matcher(patterns: &[String]) -> Result<globset::GlobSet, VerifyError> {
    let mut builder = globset::GlobSetBuilder::new();
    for pattern in patterns {
        let glob = globset::GlobBuilder::new(pattern)
            .literal_separator(true)
            .build()
            .map_err(|e| VerifyError::BadPattern {
                pattern: pattern.clone(),
                detail: e.to_string(),
            })?;
        builder.add(glob);
    }
    builder.build().map_err(|e| VerifyError::BadPattern {
        pattern: patterns.join(", "),
        detail: e.to_string(),
    })
}

/// The matcher over [`TEST_TREE_INPUTS`], shared by the classification of
/// a candidate's changes and the scope-overflow rule that widens for tests.
pub fn test_tree_matcher() -> Result<globset::GlobSet, VerifyError> {
    matcher(
        &TEST_TREE_INPUTS
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>(),
    )
}

/// Which of `changed` are verification inputs, and of which class. A
/// path in both classes (a `tests/Cargo.toml`) is policy: the stricter
/// outcome wins.
pub fn classify_verification_inputs(
    profile: &VerificationProfile,
    changed: &[String],
) -> Result<TouchedInputs, VerifyError> {
    classify_with_holdout_inputs(profile, &[], changed)
}

/// [`classify_verification_inputs`] for a run whose contract names
/// holdouts: the globs their declarations list join the policy class
/// (ADR-0045).
pub fn classify_with_holdout_inputs(
    profile: &VerificationProfile,
    holdout_inputs: &[String],
    changed: &[String],
) -> Result<TouchedInputs, VerifyError> {
    let mut patterns = verification_inputs(profile);
    patterns.extend(holdout_inputs.iter().cloned());
    let policy_set = matcher(&patterns)?;
    let test_set = test_tree_matcher()?;
    let mut touched = TouchedInputs::default();
    for path in changed {
        if policy_set.is_match(path.as_str()) {
            touched.policy.push(path.clone());
        } else if test_set.is_match(path.as_str()) {
            touched.tests.push(path.clone());
        }
    }
    Ok(touched)
}

/// What one candidate's verification established: the checks that ran,
/// the required checks that are gaps, and what amont's inventory declares
/// about itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Verified {
    pub checks: Vec<CheckOutcome>,
    pub gaps: Vec<String>,
    /// The acceptance gaps among `gaps`, kept typed. `gaps` holds every
    /// gap as the sentence that goes into the report; a caller deciding
    /// what to DO about one reads this instead of the prose.
    pub acceptance_gaps: Vec<AcceptanceGap>,
    pub amont_bypasses: Vec<String>,
    pub amont_downgrades: Vec<String>,
    /// What amont answered about every gate a declared criterion named,
    /// keyed by gate name — settlement reads this, never `accepted`
    /// (SPEC §10, §18).
    pub gate_coverage: BTreeMap<String, Result<bool, AttestError>>,
    /// What each holdout run established (ADR-0045).
    pub holdouts: Vec<HoldoutRun>,
    /// A setup step timed out while a run budget was exhausted: the clock
    /// cut it, so the candidate is kept and the run ends on that budget.
    pub setup_cut_by_budget: bool,
}

/// Verification needs a working tree at an exact SHA that no worker can
/// touch: a throwaway worktree checked out at the candidate commit, then
/// removed. If creation fails the outcome is blocked, not a pass.
pub fn verification_worktree<'a>(
    git: &'a dyn Git,
    repo_dir: &Path,
    candidate_sha: &str,
    path: &Path,
) -> Result<VerificationWorktree<'a>, WorkspaceError> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    git.run(
        repo_dir,
        &[
            "worktree",
            "add",
            "--detach",
            &path.to_string_lossy(),
            candidate_sha,
        ],
    )?;
    Ok(VerificationWorktree {
        git,
        repo_dir: repo_dir.to_path_buf(),
        path: path.to_path_buf(),
        released: false,
    })
}

/// A throwaway worktree at one candidate SHA. The lifetime is the
/// borrowed git port's, not a phantom: this value really does hold the
/// thing it needs to release itself.
pub struct VerificationWorktree<'a> {
    git: &'a dyn Git,
    repo_dir: PathBuf,
    path: PathBuf,
    released: bool,
}

impl VerificationWorktree<'_> {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Remove the worktree and prune its registration, reporting what
    /// git said. A verification worktree is throwaway by design — it
    /// exists for the length of one profile run and nothing is ever
    /// integrated from it — so releasing it is what keeps `git worktree
    /// list` from growing an entry per attempt; but a release that FAILS
    /// leaves a directory and a registration behind, and the caller is
    /// the only one who can put that in the run's record.
    pub fn release(&mut self) -> Result<(), WorkspaceError> {
        if self.released {
            return Ok(());
        }
        self.released = true;
        let removed = self.git.run(
            &self.repo_dir,
            &[
                "worktree",
                "remove",
                "--force",
                &self.path.to_string_lossy(),
            ],
        );
        // Prune whatever the removal left, including the administrative
        // entry for a directory that vanished from underneath us, and
        // report the first failure rather than the last.
        let pruned = self.git.run(&self.repo_dir, &["worktree", "prune"]);
        removed.and(pruned).map(|_| ())
    }
}

impl Drop for VerificationWorktree<'_> {
    fn drop(&mut self) {
        // Last resort: `release` is the way this is meant to end, and
        // the runner calls it. Reaching here means an early return or a
        // panic got there first, so the failure has nobody left to
        // return to — it is reported on stderr rather than discarded.
        if let Err(e) = self.release() {
            eprintln!(
                "greenlift: the verification worktree {} could not be released: {e}",
                self.path.display()
            );
        }
    }
}

/// Integration availability recorded into the report: required gaps block,
/// optional gaps are visible and never passes (SPEC §5). `available` is
/// asked about the BINARY the declaration names (`bin = …` overrides the
/// default), not the integration's config name.
pub fn integration_gaps(
    integrations: &Integrations,
    available: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut gaps = Vec::new();
    for (name, dependency) in integrations.entries() {
        let Some(dependency) = dependency else {
            continue;
        };
        let bin = dependency
            .bin()
            .unwrap_or(greenlift_policy::tooling::default_bin(name));
        let installed = available(bin);
        match dependency.mode() {
            DependencyMode::Required if !installed => gaps.push(format!(
                "{name}: required integration unavailable (binary `{bin}` not on PATH)"
            )),
            DependencyMode::Optional if !installed => gaps.push(format!(
                "{name}: optional integration not installed (reported, not passed)"
            )),
            // Present, or switched off in policy: an integration the run
            // does not consult is not a gap in the run.
            DependencyMode::Required | DependencyMode::Optional | DependencyMode::Off => {}
        }
    }
    gaps
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use greenlift_policy::policy::CommandSpec;

    use super::*;

    pub(super) fn command(argv: &[&str], timeout_seconds: u64) -> CommandSpec {
        CommandSpec {
            name: None,
            argv: argv.iter().map(|a| a.to_string()).collect(),
            timeout_seconds,
            junit: None,
            weight: None,
            retry: None,
            env: Default::default(),
            reuse: None,
        }
    }

    #[test]
    fn a_check_outcome_without_the_new_fields_still_parses() {
        let dir = temp_dir("old-receipt");
        let ran =
            run_command(&dir, &command(&["true"], 10), &dir.join("logs"), "c", "s").expect("runs");
        let mut old = serde_json::to_value(&ran).unwrap();
        for key in ["applied_limit_ms", "clipped", "flaky_reason"] {
            old.as_object_mut().unwrap().remove(key);
        }
        let outcome: CheckOutcome = serde_json::from_value(old).expect("an old receipt parses");
        assert_eq!(outcome.applied_limit_ms, 0);
        assert!(!outcome.clipped);
        assert_eq!(outcome.flaky_reason, None);
        let mut old_attempt = serde_json::to_value(ran.attempt()).unwrap();
        for key in ["applied_limit_ms", "clipped"] {
            old_attempt.as_object_mut().unwrap().remove(key);
        }
        let attempt: Attempt = serde_json::from_value(old_attempt).expect("an old attempt parses");
        assert!(!attempt.clipped);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn verification_inputs_split_policy_from_the_test_tree() {
        let profile = VerificationProfile {
            setup: vec![command(&["./scripts/bootstrap.sh"], 10)],
            commands: vec![
                command(&["./scripts/check.sh"], 10),
                command(&["make", "check"], 10),
            ],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: vec!["ci/**".into()],
            cache_baseline: false,
        };
        let touched = classify_verification_inputs(
            &profile,
            &[
                "src/lib.rs".into(),
                "Makefile".into(),
                "crates/x/Cargo.toml".into(),
                "tests/smoke.rs".into(),
                "src/foo_test.go".into(),
                "tests/test_parser.py".into(),
                "scripts/check.sh".into(),
                "scripts/bootstrap.sh".into(),
                "ci/lint.yml".into(),
                "docs/README.md".into(),
            ],
        )
        .expect("the built-in patterns compile");
        assert_eq!(
            touched.policy,
            vec![
                "Makefile",
                "crates/x/Cargo.toml",
                "scripts/check.sh",
                "scripts/bootstrap.sh",
                "ci/lint.yml",
            ],
            "build manifests, the profile's declared inputs and the commands' own programs"
        );
        assert_eq!(
            touched.tests,
            vec!["tests/smoke.rs", "src/foo_test.go", "tests/test_parser.py"],
            "the test tree is work SPEC §10 invites, not a policy change"
        );
        assert_eq!(touched.all().len(), 8);
        assert!(
            classify_verification_inputs(&profile, &["src/lib.rs".into()])
                .expect("compiles")
                .is_empty()
        );
    }

    /// V9: a monorepo keeps its manifests below the root. Editing
    /// `apps/web/package.json` changes what the checks build as surely
    /// as editing the root one, and the root-anchored list accepted it
    /// without the user deciding anything.
    #[test]
    fn a_nested_manifest_is_a_policy_change_at_any_depth() {
        let profile = VerificationProfile::default();
        let touched = classify_verification_inputs(
            &profile,
            &[
                "apps/web/package.json".into(),
                "services/api/go.mod".into(),
                "libs/py/pyproject.toml".into(),
                "libs/py/requirements-dev.txt".into(),
                "tools/Makefile".into(),
                "crates/x/rust-toolchain.toml".into(),
                "apps/web/pnpm-lock.yaml".into(),
                "package.json".into(),
                "Makefile".into(),
                "apps/web/src/index.ts".into(),
            ],
        )
        .expect("the built-in patterns compile");
        assert_eq!(
            touched.policy,
            vec![
                "apps/web/package.json",
                "services/api/go.mod",
                "libs/py/pyproject.toml",
                "libs/py/requirements-dev.txt",
                "tools/Makefile",
                "crates/x/rust-toolchain.toml",
                "apps/web/pnpm-lock.yaml",
                "package.json",
                "Makefile",
            ],
            "manifests and lockfiles are policy wherever they live"
        );
        assert!(touched.tests.is_empty());
    }

    /// V8: a pattern nobody can compile protects nothing. Dropping it
    /// silently left the input it was written for unguarded, while
    /// `check_scope` refuses the same mistake in a write scope.
    #[test]
    fn a_malformed_input_pattern_blocks_and_names_itself() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: Vec::new(),
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: vec!["ci/[unclosed".into()],
            cache_baseline: false,
        };
        let error = classify_verification_inputs(&profile, &["ci/lint.yml".into()])
            .expect_err("a pattern that will not compile blocks the run");
        assert!(
            matches!(&error, VerifyError::BadPattern { pattern, .. } if pattern == "ci/[unclosed"),
            "{error:?}"
        );
        assert!(error.to_string().contains("ci/[unclosed"), "{error}");
    }

    /// A path both classes could claim is judged by the stricter one:
    /// a manifest inside the test tree still decides what gets built.
    #[test]
    fn a_manifest_in_the_test_tree_is_a_policy_change() {
        let profile = VerificationProfile::default();
        let touched = classify_verification_inputs(&profile, &["tests/fixtures/Cargo.toml".into()])
            .expect("compiles");
        assert_eq!(touched.policy, vec!["tests/fixtures/Cargo.toml"]);
        assert!(touched.tests.is_empty());
    }

    /// Unique fixture directories under parallel test threads.
    pub(super) fn temp_dir(tag: &str) -> greenlift_core::test_support::TempDir {
        greenlift_core::test_support::temp_dir(&format!("verify-{tag}"))
    }

    #[test]
    fn a_verification_worktree_releases_itself_when_its_checks_are_done() {
        let dir = temp_dir("worktree");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).expect("mkdir");
        let no_hooks = dir.join("no-hooks");
        std::fs::create_dir_all(&no_hooks).expect("mkdir");
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .expect("git");
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["config", "core.hooksPath", &no_hooks.to_string_lossy()]);
        git(&["config", "user.email", "t@t"]);
        git(&["config", "user.name", "t"]);
        std::fs::write(repo.join("f.txt"), "base\n").expect("write");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "base"]);
        let head = git(&["rev-parse", "HEAD"]);
        let system = greenlift_admission::workspace::SystemGit;
        let path = dir.join("verify/verify-1");
        {
            // The caller releases it and sees what git said; releasing
            // twice is not an error, and `Drop` has nothing left to do.
            let mut holder = verification_worktree(&system, &repo, &head, &path).expect("worktree");
            assert!(holder.path().join("f.txt").is_file());
            assert!(git(&["worktree", "list"]).contains("verify-1"));
            holder.release().expect("released, and git said so");
            assert!(!path.exists(), "release is what removes it");
            holder.release().expect("releasing twice is not an error");
        }
        assert!(
            !git(&["worktree", "list"]).contains("verify-1"),
            "the throwaway worktree is gone, administrative entry included"
        );

        // And a holder nobody releases is still cleaned up by `Drop`:
        // the last resort, not the way it is meant to end.
        let dropped = dir.join("verify/verify-2");
        {
            let _holder = verification_worktree(&system, &repo, &head, &dropped).expect("worktree");
            assert!(git(&["worktree", "list"]).contains("verify-2"));
        }
        assert!(!dropped.exists());
        assert!(!git(&["worktree", "list"]).contains("verify-2"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn releasing_one_holdout_copy_leaves_the_overlay_of_another_in_place() {
        let dir = temp_dir("overlay-copies");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).expect("mkdir");
        let no_hooks = dir.join("no-hooks");
        std::fs::create_dir_all(&no_hooks).expect("mkdir");
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .expect("git");
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["config", "core.hooksPath", &no_hooks.to_string_lossy()]);
        git(&["config", "user.email", "t@t"]);
        git(&["config", "user.name", "t"]);
        std::fs::write(repo.join("f.txt"), "base\n").expect("write");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "base"]);
        let head = git(&["rev-parse", "HEAD"]);
        let system = greenlift_admission::workspace::SystemGit;

        let overlay = "tests/holdout.rs";
        let mut first_copy =
            verification_worktree(&system, &repo, &head, &dir.join("copies/copy-0")).expect("copy");
        let second_copy =
            verification_worktree(&system, &repo, &head, &dir.join("copies/copy-1")).expect("copy");
        let stores = dir.join("stores");
        std::fs::create_dir_all(&stores).expect("mkdir");
        for (copy, content) in [
            (&first_copy, "first overlay\n"),
            (&second_copy, "second overlay\n"),
        ] {
            let source = stores.join(content.trim());
            std::fs::write(&source, content).expect("store file");
            greenlift_admission::holdout::copy_into(&source, &copy.path().join(overlay))
                .expect("overlay");
        }

        first_copy.release().expect("released");
        assert!(!dir.join("copies/copy-0").exists());
        assert_eq!(
            std::fs::read_to_string(second_copy.path().join(overlay)).expect("overlay survives"),
            "second overlay\n"
        );
        drop(second_copy);
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn accepted_requires_checks_pass_and_no_gaps() {
        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks: vec![CheckOutcome {
                carried_from: None,
                passed_under_warn: Vec::new(),
                label: "cmd0".into(),
                argv: vec!["make".into(), "check".into()],
                ended: Ended::Exited(0).into(),
                log_path: "x.log".into(),
                log_sha256: "h".into(),
                junit: None,
                attempts: Vec::new(),
                flaky: false,
                flaky_reason: None,
                applied_limit_ms: 0,
                clipped: false,
                timing: None,
            }],
            gaps: vec![],
            baseline_failures: vec![],
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: vec![],
            amont_downgrades: vec![],
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        assert!(report.accepted());
        assert!(report.new_failures().is_empty());

        let blocked = VerificationReport {
            gaps: vec!["declared-rubocop: status `inert`".into()],
            ..report
        };
        assert!(!blocked.accepted(), "a gap is never a pass");
    }

    pub(super) fn named(name: &str, argv: &[&str], timeout_seconds: u64) -> CommandSpec {
        CommandSpec {
            name: Some(name.to_string()),
            argv: argv.iter().map(|a| a.to_string()).collect(),
            timeout_seconds,
            junit: None,
            weight: None,
            retry: None,
            env: Default::default(),
            reuse: None,
        }
    }

    /// A mandatory declared criterion — the default a bare string has
    /// always had.
    pub(super) fn declared(
        statement: &str,
        evidence: greenlift_core::acceptance::Evidence,
    ) -> AcceptanceEntry {
        AcceptanceEntry::Declared(greenlift_core::acceptance::DeclaredCriterion {
            statement: statement.to_string(),
            id: None,
            mandatory: true,
            evidence,
        })
    }

    pub(super) fn reported(tests: &[(&str, TestOutcome)]) -> Option<JunitReport> {
        Some(JunitReport::Reported {
            tests: tests
                .iter()
                .map(|(id, outcome)| (id.to_string(), *outcome))
                .collect(),
            artifact: None,
            totals_consistent: true,
        })
    }

    #[test]
    fn baseline_failures_are_visible_but_not_waived() {
        let failing_check = CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: "flaky".into(),
            argv: vec![],
            ended: Ended::Exited(1).into(),
            log_path: "f.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        };
        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks: vec![failing_check],
            gaps: vec![],
            baseline_failures: vec!["flaky".into()],
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: vec![],
            amont_downgrades: vec![],
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        assert!(!report.accepted(), "baseline failures are not auto-waived");
        assert!(
            report.new_failures().is_empty(),
            "the pre-existing failure is visible, not new"
        );
        assert!(
            report.accepted_inspection(),
            "an inspection does not repair what failed at the base"
        );
        assert!(report.accepted_for(Kind::Inspect));
        assert!(!report.accepted_for(Kind::Change));
        let new_failure = VerificationReport {
            baseline_failures: Vec::new(),
            ..report.clone()
        };
        assert!(
            !new_failure.accepted_inspection(),
            "a failure that is not at the base still fails an inspection"
        );
        let gapped = VerificationReport {
            gaps: vec!["gap".into()],
            ..report
        };
        assert!(!gapped.accepted_inspection(), "a gap is never a pass");
    }

    #[test]
    fn optional_integration_gaps_are_reported_not_passed() {
        let integrations = greenlift_policy::policy::Integrations {
            greentopo: Some(greenlift_policy::policy::Dependency::Mode(
                DependencyMode::Required,
            )),
            amont: Some(greenlift_policy::policy::Dependency::Mode(
                DependencyMode::Optional,
            )),
            amont_agent: None,
        };
        let gaps = integration_gaps(&integrations, &|name| name == "greentopo");
        assert_eq!(
            gaps,
            vec!["amont: optional integration not installed (reported, not passed)"],
            "required-but-missing is NOT a gap here because greentopo is available"
        );
        let none = integration_gaps(&integrations, &|_| false);
        assert_eq!(none.len(), 2, "required missing + optional missing");
        assert_eq!(
            none[0],
            "greentopo: required integration unavailable (binary `greentopo` not on PATH)"
        );
    }

    /// The `amont_agent` key (its name until the census) is satisfied by the
    /// `greenbelay` binary and by nothing else (ADR-0071).
    #[test]
    fn the_agent_integration_is_found_by_the_greenbelay_binary() {
        let integrations = greenlift_policy::policy::Integrations {
            greentopo: None,
            amont: None,
            amont_agent: Some(greenlift_policy::policy::Dependency::Mode(
                DependencyMode::Required,
            )),
        };
        assert!(integration_gaps(&integrations, &|bin| bin == "greenbelay").is_empty());
        let missing = integration_gaps(&integrations, &|bin| bin == "amont-agent");
        assert_eq!(
            missing,
            vec!["amont_agent: required integration unavailable (binary `greenbelay` not on PATH)"]
        );
    }
}
