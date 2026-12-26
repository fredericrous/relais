// holds-until: 2027-03-31 — directory package kept whole until relais-modularise splits it
//! Context packages (SPEC §7, §18).
//!
//! The manifest carries contract hash, base SHA, policy hash, tool
//! versions, source paths and fingerprints, architecture evidence and
//! the verification plan. Workers get the objective, acceptance criteria,
//! necessary constraints, a small set of entry points and exact failure
//! evidence — large files and logs are referenced by path and range.
//! Required constraints that exceed the context budget are a sizing
//! problem, never silently truncated. greentopo verdicts (active, undecided,
//! contradiction, retired, unknown) and greentopo tool failures stay distinct;
//! only a contradiction blocks affected work, and a missing answer gates
//! only tasks that depend on it.

pub mod candidates;
pub mod guidance;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};

use greenlift_admission::workspace::Git;
use greenlift_core::contract::TaskContract;
use greenlift_core::ids::sha256_hex;
use greenlift_policy::policy::{DependencyMode, RepoPolicy};
pub use guidance::{
    Guidance, GuidanceGap, GuidanceSource, RankedKey, Relevant, RelevantQuery, RuleRef, Rules,
    GUIDANCE_BUDGET_BYTES,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GreentopoVerdict {
    Active {
        adr: String,
        /// What was decided, in the record's words — the constraint the
        /// worker is handed (SPEC §7: "necessary constraints").
        #[serde(default)]
        choice: Option<String>,
        #[serde(default)]
        reason: Option<String>,
    },
    Undecided,
    Contradiction {
        /// The ADR ids of the competing heads.
        #[serde(default)]
        heads: Vec<String>,
        /// Each scope and the ADR it answered with (aval 1.11.0 cross-scope).
        #[serde(default)]
        by_scope: Vec<ScopedHead>,
    },
    Retired {
        adr: String,
    },
    Unknown,
    /// No `greentopo` anywhere on PATH, confirmed before the spawn. Not a
    /// verdict and not a pass: the key was not checked (ADR-0047).
    NotInstalled,
    /// Exit 1/2/3 from greentopo: a tool or corpus failure, NOT a verdict.
    /// Kept distinct so a broken corpus can never read as a decision
    /// (SPEC §7).
    ToolFailure {
        exit: i32,
        detail: String,
    },
}

/// One scope of a cross-scope contradiction and the ADR it answered with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopedHead {
    pub scope: String,
    pub adr: String,
}

fn string_field(entry: &serde_json::Value, field: &str) -> Option<String> {
    entry
        .get(field)
        .and_then(|text| text.as_str())
        .map(str::to_string)
}

/// The longest stretch of greentopo's own text a [`GreentopoVerdict::ToolFailure`]
/// detail carries, in characters, before escaping.
const DETAIL_CHARS: usize = 200;

/// `text` cut to [`DETAIL_CHARS`] characters, then each control or
/// bidirectional formatting character escaped, so none reaches a terminal
/// and an escape is never cut in half.
fn clipped(text: &str) -> String {
    let mut out: String = text
        .chars()
        .take(DETAIL_CHARS)
        .map(|c| {
            if c.is_control() || is_bidi_format(c) {
                c.escape_debug().to_string()
            } else {
                c.to_string()
            }
        })
        .collect();
    if text.chars().nth(DETAIL_CHARS).is_some() {
        out.push_str("...");
    }
    out
}

/// The `error` of a greentopo `--json` error document, `{"ok": false,
/// "error": "...", ...}`, when `document` is one.
fn error_of(document: &serde_json::Value) -> Option<String> {
    if document.get("ok") != Some(&serde_json::Value::Bool(false)) {
        return None;
    }
    document.get("error")?.as_str().map(str::to_string)
}

/// [`error_of`] for one line of text that may be a JSON error document.
fn error_document(line: &str) -> Option<String> {
    error_of(&serde_json::from_str(line.trim()).ok()?)
}

/// The zero-width, line-separator and bidirectional formatting characters,
/// which `char::is_control` misses and which can make
/// a terminal show text other than what was written.
fn is_bidi_format(character: char) -> bool {
    matches!(
        character,
        '\u{061C}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// Whether `exit_code` is a verdict, written on stdout (SEMANTICS.md §14):
/// 0 is `active`; 4–7 are `undecided`, `contradiction`, `retired` and
/// `unknown`. Every other exit is a failure.
fn is_verdict_exit(exit_code: i32) -> bool {
    matches!(exit_code, 0 | 4..=7)
}

/// The message of a failed `greentopo resolve --json`, in order: the error
/// document on stderr (greentopo 4.x writes it there, one line, so the scan
/// runs from the last line back past any warning before it); the document
/// on stdout (greentopo 3.x); the first non-empty stderr line (a usage error
/// is plain text even under `--json`); else stdout, which did not parse.
fn failure_detail(exit_code: i32, stdout: &str, stderr: &str) -> String {
    let from_stderr = stderr.lines().rev().find_map(error_document);
    if let Some(error) = from_stderr.or_else(|| error_document(stdout)) {
        return clipped(&error);
    }
    match stderr.lines().map(str::trim).find(|line| !line.is_empty()) {
        Some(line) => format!("greentopo resolve exited {exit_code}: {}", clipped(line)),
        None => format!(
            "greentopo resolve exited {exit_code}: unparseable output: \"{}\"",
            clipped(stdout)
        ),
    }
}

/// Parse `greentopo resolve <key> --json` (SEMANTICS.md is the normative
/// contract). A verdict (exit 0, 4–7) is read from stdout and carries
/// `state`; any other exit is a [`GreentopoVerdict::ToolFailure`] with the
/// process exit code, its message read as [`failure_detail`] says, whatever
/// stdout holds.
pub fn parse_greentopo_output(exit_code: i32, stdout: &str, stderr: &str) -> GreentopoVerdict {
    if !is_verdict_exit(exit_code) {
        return GreentopoVerdict::ToolFailure {
            exit: exit_code,
            detail: failure_detail(exit_code, stdout, stderr),
        };
    }
    let value: serde_json::Value = match serde_json::from_str(stdout.trim()) {
        Ok(value) => value,
        Err(_) => {
            return GreentopoVerdict::ToolFailure {
                exit: exit_code,
                detail: format!(
                    "greentopo resolve exited {exit_code}: unparseable output: \"{}\"",
                    clipped(stdout)
                ),
            }
        }
    };
    if let Some(error) = error_of(&value) {
        return GreentopoVerdict::ToolFailure {
            exit: exit_code,
            detail: clipped(&error),
        };
    }
    match value.get("state").and_then(|s| s.as_str()) {
        Some("active") => GreentopoVerdict::Active {
            adr: value
                .get("adr")
                .and_then(|a| a.as_str())
                .unwrap_or("?")
                .to_string(),
            choice: value
                .get("choice")
                .and_then(|c| c.as_str())
                .map(str::to_string),
            reason: value
                .get("reason")
                .and_then(|r| r.as_str())
                .map(str::to_string),
        },
        Some("undecided") => GreentopoVerdict::Undecided,
        Some("contradiction") => GreentopoVerdict::Contradiction {
            heads: value
                .get("heads")
                .and_then(|heads| heads.as_array())
                .map(|heads| {
                    heads
                        .iter()
                        .filter_map(|head| string_field(head, "adr"))
                        .collect()
                })
                .unwrap_or_default(),
            by_scope: value
                .get("by_scope")
                .and_then(|rows| rows.as_array())
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| {
                            Some(ScopedHead {
                                scope: string_field(row, "scope")?,
                                adr: string_field(row, "adr")?,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        },
        Some("retired") => GreentopoVerdict::Retired {
            adr: value
                .get("adr")
                .and_then(|a| a.as_str())
                .unwrap_or("?")
                .to_string(),
        },
        Some("unknown") => GreentopoVerdict::Unknown,
        other => GreentopoVerdict::ToolFailure {
            exit: exit_code,
            detail: format!("greentopo emitted an unrecognized state: {other:?}"),
        },
    }
}

/// Who disagrees: each scope with its ADR when greentopo named the scopes,
/// else the head ADR ids.
pub fn contradiction_detail(heads: &[String], by_scope: &[ScopedHead]) -> String {
    if !by_scope.is_empty() {
        let rows: Vec<String> = by_scope
            .iter()
            .map(|row| format!("{} at scope {}", row.adr, row.scope))
            .collect();
        return rows.join(", ");
    }
    if heads.is_empty() {
        return "no heads named".to_string();
    }
    format!("heads {}", heads.join(", "))
}

/// What the decision corpus currently says. The interface belongs to
/// greenlift — the runner asks a `DecisionResolver`, never `greentopo` — so a
/// test supplies verdicts without a corpus on disk and a second corpus
/// tool would cost nobody a change of import (boundaries.own-the-interface).
pub trait DecisionResolver {
    /// Resolve one decision key, optionally within a scope.
    fn resolve(&self, key: &str, scope: Option<&str>) -> GreentopoVerdict;

    /// The active constraint rules, for the index and the reviewer. A
    /// failure is a gap, never a verdict: guidance does not block a run.
    /// The default knows none, so a resolver that only answers keys
    /// (a closure, a test) needs nothing more.
    fn constraint_rules(&self) -> Result<Rules, GuidanceGap> {
        Ok(Rules::default())
    }

    /// greentopo's advisory ranking for a query. Same failure policy.
    fn relevant(&self, _query: &RelevantQuery) -> Result<Relevant, GuidanceGap> {
        Ok(Relevant::default())
    }

    /// The ranked keys that apply to the paths a candidate patch changes,
    /// for the reviewer. Same failure policy; the default knows none.
    fn decisions_for(&self, _paths: &[String]) -> Result<Vec<RankedKey>, GuidanceGap> {
        Ok(Vec::new())
    }

    /// greenspotter's candidate lines between a run's base and a candidate
    /// commit, for the reviewer. Same failure policy; the default knows none.
    fn candidates_for(
        &self,
        _base: &str,
        _head: &str,
    ) -> Result<candidates::CandidateList, GuidanceGap> {
        Ok(candidates::CandidateList::default())
    }
}

/// A closure is a resolver: the shape tests and the CLI both already use.
impl<F> DecisionResolver for F
where
    F: Fn(&str, Option<&str>) -> GreentopoVerdict,
{
    fn resolve(&self, key: &str, scope: Option<&str>) -> GreentopoVerdict {
        self(key, scope)
    }
}

/// The `greentopo` binary on this machine — the one place it is spawned.
pub struct GreentopoCli {
    root: PathBuf,
    /// The `[integrations] greentopo` `bin` override, when one is declared.
    bin: Option<String>,
    cancel: Option<Arc<AtomicBool>>,
    /// The constraint index is the same for every package of a run, so it
    /// is fetched once per `GreentopoCli` (one per run) and shared.
    rules: OnceLock<Result<Rules, GuidanceGap>>,
    /// The greenspotter program: `GREENLIFT_GREENSPOTTER`, else `greenspotter` from PATH.
    greenspotter: String,
    /// The fleet decisions directory a repository without a corpus of its
    /// own takes its code rules from: `GREENLIFT_FLEET_DECISIONS`, if set.
    /// Unset, the decisions pack embedded in this binary is the source.
    fleet_decisions: Option<PathBuf>,
    /// Where the embedded pack is materialised, keyed by its content hash.
    fleet_cache: Option<PathBuf>,
}

impl GreentopoCli {
    /// The declared `bin`, else the key's binary, `greentopo`.
    fn program(&self) -> &str {
        self.bin
            .as_deref()
            .unwrap_or(greenlift_policy::tooling::default_bin(
                greenlift_policy::policy::TOPO_KEY,
            ))
    }

    /// Resolve decisions for the corpus rooted at `root`.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            bin: None,
            cancel: None,
            rules: OnceLock::new(),
            greenspotter: greenspotter_program(),
            fleet_decisions: fleet_decisions_dir(),
            fleet_cache: default_fleet_cache(),
        }
    }

    /// The same, with the run's cancel flag: a corpus tool that hangs
    /// stops when the run does (audit V6).
    pub fn watching(root: PathBuf, cancel: Arc<AtomicBool>) -> Self {
        Self {
            root,
            bin: None,
            cancel: Some(cancel),
            rules: OnceLock::new(),
            greenspotter: greenspotter_program(),
            fleet_decisions: fleet_decisions_dir(),
            fleet_cache: default_fleet_cache(),
        }
    }

    /// The same, resolving keys with the declared `[integrations] greentopo`
    /// `bin` instead of `greentopo` from PATH.
    pub fn with_bin(mut self, bin: Option<&str>) -> Self {
        self.bin = bin.map(str::to_string);
        self
    }

    /// The same, materialising the embedded fleet pack under `dir`.
    pub fn with_fleet_cache(mut self, dir: PathBuf) -> Self {
        self.fleet_cache = Some(dir);
        self
    }

    /// The same, spawning `program` for greenspotter.
    pub fn with_greenspotter(mut self, program: impl Into<String>) -> Self {
        self.greenspotter = program.into();
        self
    }
}

/// The fleet decisions directory: the one place the environment is read
/// for it.
fn fleet_decisions_dir() -> Option<PathBuf> {
    std::env::var_os(FLEET_DECISIONS_ENV)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// Names the directory of the fleet decisions corpus; an explicit override
/// of the embedded pack.
pub const FLEET_DECISIONS_ENV: &str = "GREENLIFT_FLEET_DECISIONS";

/// The fleet decisions pack this repository vendors, embedded at build time.
const EMBEDDED_FLEET_PACK: &[u8] = include_bytes!("../../../../.adr/packs/decisions.pack");

const FLEET_PACK_FILE: &str = "decisions.pack";

fn default_fleet_cache() -> Option<PathBuf> {
    greenlift_core::paths::state_dir()
        .ok()
        .map(|state| state.join("fleet-decisions"))
}

/// Write `pack` and a minimal `.adr.yaml` naming it into
/// `<cache>/<sha256 of pack>/` once, and return that directory. An existing
/// complete directory is reused; a half-written one is never visible,
/// because the directory is built aside and renamed into place.
fn materialise_fleet_pack(cache: &Path, pack: &[u8]) -> std::io::Result<PathBuf> {
    let key = sha256_hex(pack)[..16].to_string();
    let target = cache.join(&key);
    if target.join(".adr.yaml").is_file() {
        return Ok(target);
    }
    static ASIDE_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = ASIDE_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let aside = cache.join(format!("{key}.tmp-{}-{sequence}", std::process::id()));
    let written = std::fs::create_dir_all(&aside)
        .and_then(|()| std::fs::write(aside.join(FLEET_PACK_FILE), pack))
        .and_then(|()| {
            std::fs::write(
                aside.join(".adr.yaml"),
                format!("packs:\n  - {FLEET_PACK_FILE}\nkeys:\n"),
            )
        });
    if let Err(error) = written {
        // The half-written aside directory is this call's own: dropped so
        // the cache never keeps one. Its removal failing changes nothing the
        // caller can act on; the write error is what it is told.
        let _ = std::fs::remove_dir_all(&aside); // best-effort: the write error is the one reported
        return Err(error);
    }
    match std::fs::rename(&aside, &target) {
        Ok(()) => Ok(target),
        Err(_) if target.join(".adr.yaml").is_file() => match std::fs::remove_dir_all(&aside) {
            Ok(()) => Ok(target),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(target),
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    }
}

/// The program that answers `greenspotter candidates`: the one place the
/// environment is read for it.
fn greenspotter_program() -> String {
    std::env::var(candidates::GREENSPOTTER_ENV)
        .ok()
        .filter(|program| !program.is_empty())
        .unwrap_or_else(|| "greenspotter".to_string())
}

impl DecisionResolver for GreentopoCli {
    fn resolve(&self, key: &str, scope: Option<&str>) -> GreentopoVerdict {
        greentopo_resolve_in(
            &self.root,
            key,
            scope,
            self.bin.as_deref(),
            std::env::var_os("PATH").unwrap_or_default(),
            self.cancel.as_deref(),
        )
    }

    fn constraint_rules(&self) -> Result<Rules, GuidanceGap> {
        self.rules
            .get_or_init(|| {
                let program = self.program().to_string();
                let ask_in = |dir: &Path| {
                    let dir = dir.to_path_buf();
                    let program = program.clone();
                    move |args: &[String]| {
                        guidance::run_greentopo(
                            &program,
                            args,
                            &dir,
                            GuidanceSource::Index,
                            greenlift_policy::tooling::GUIDANCE_TIMEOUT,
                            self.cancel.as_deref(),
                        )
                    }
                };
                let in_repository = ask_in(&self.root);
                let mut cache_failure = None;
                let fleet_dir = self.fleet_decisions.clone().or_else(|| {
                    let cache = self.fleet_cache.as_deref()?;
                    match materialise_fleet_pack(cache, EMBEDDED_FLEET_PACK) {
                        Ok(dir) => Some(dir),
                        Err(error) => {
                            cache_failure = Some(format!(
                                "the embedded fleet pack could not be written under {}: {error}",
                                cache.display()
                            ));
                            None
                        }
                    }
                });
                let in_fleet = fleet_dir.as_deref().map(ask_in);
                guidance::fetch_rules_or_fleet(
                    &in_repository,
                    in_fleet
                        .as_ref()
                        .map(|ask| ask as guidance::GreentopoRun<'_>),
                )
                .map_err(|gap| match cache_failure {
                    Some(failure) if gap.cause == guidance::GapCause::Exited(3) => {
                        GuidanceGap::new(
                            gap.source,
                            gap.cause,
                            format!("{}; {failure}", gap.detail),
                        )
                    }
                    _ => gap,
                })
            })
            .clone()
    }

    fn relevant(&self, query: &RelevantQuery) -> Result<Relevant, GuidanceGap> {
        guidance::run_greentopo(
            self.program(),
            &guidance::relevant_args(query),
            &self.root,
            GuidanceSource::Relevant,
            greenlift_policy::tooling::GUIDANCE_TIMEOUT,
            self.cancel.as_deref(),
        )
        .and_then(|stdout| guidance::parse_relevant_output(&stdout))
    }

    fn decisions_for(&self, paths: &[String]) -> Result<Vec<RankedKey>, GuidanceGap> {
        guidance::fetch_decisions(
            &|args| {
                guidance::run_greentopo(
                    self.program(),
                    args,
                    &self.root,
                    GuidanceSource::Decisions,
                    greenlift_policy::tooling::GUIDANCE_TIMEOUT,
                    self.cancel.as_deref(),
                )
            },
            paths,
        )
    }

    fn candidates_for(
        &self,
        base: &str,
        head: &str,
    ) -> Result<candidates::CandidateList, GuidanceGap> {
        candidates::fetch_candidates(
            &self.greenspotter,
            &self.root,
            base,
            head,
            self.cancel.as_deref(),
        )
    }
}

/// Invoke `greentopo resolve KEY --json` in a repository. The exit-code contract
/// is part of greentopo's stable interface: 0 active, 4 undecided,
/// 5 contradiction, 6 retired, 7 unknown, 1/2/3 tool or corpus failure.
///
/// Bounded and cancellable: a corpus tool that never answers is a tool
/// failure, not a run that waits out its wall clock (audit V6).
pub fn greentopo_resolve(
    repo_dir: &Path,
    key: &str,
    scope: Option<&str>,
    bin: Option<&str>,
    cancel: Option<&AtomicBool>,
) -> GreentopoVerdict {
    greentopo_resolve_in(
        repo_dir,
        key,
        scope,
        bin,
        std::env::var_os("PATH").unwrap_or_default(),
        cancel,
    )
}

/// [`greentopo_resolve`] with the search path given, so a test controls it
/// without touching the process environment. The spawned command sees the
/// same path the lookup used.
pub fn greentopo_resolve_in(
    repo_dir: &Path,
    key: &str,
    scope: Option<&str>,
    bin: Option<&str>,
    path: std::ffi::OsString,
    cancel: Option<&AtomicBool>,
) -> GreentopoVerdict {
    // greentopo takes no `--` separator, so a key that looks like a flag would
    // be parsed as one. Such a key is a mapping error, reported as the
    // tool failure it would otherwise become in a less legible form.
    if key.starts_with('-') || key.trim().is_empty() {
        return GreentopoVerdict::ToolFailure {
            exit: 2,
            detail: format!("decision key `{key}` is not a key greentopo can be asked for"),
        };
    }
    // `repo_dir` must be a directory that can be entered. Statting `.` inside
    // it needs search permission on the directory itself, and on every parent.
    // Left to the spawn, a missing one fails with the same NotFound as a
    // missing program and a permission failure falls to the launch hint, which
    // would point at the wrong cause.
    match std::fs::metadata(repo_dir.join(".")) {
        Ok(metadata) if metadata.is_dir() => {}
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return GreentopoVerdict::ToolFailure {
                exit: -1,
                detail: format!(
                    "greentopo cannot run in {}: permission denied, the directory or one of its parents cannot be searched",
                    repo_dir.display()
                ),
            };
        }
        _ => {
            return GreentopoVerdict::ToolFailure {
                exit: -1,
                detail: format!(
                    "greentopo cannot run in {}: it is not a directory or does not exist",
                    repo_dir.display()
                ),
            };
        }
    }
    // Absence is confirmed only when nothing was declared and no PATH entry
    // named `greentopo` exists in any form: a non-executable file
    // or a dangling link is a broken install, which keeps blocking. The
    // directory to run in was checked above.
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let extensions =
        greenlift_policy::tooling::path_extensions(std::env::var_os("PATHEXT").as_ref());
    let default_program =
        greenlift_policy::tooling::default_bin(greenlift_policy::policy::TOPO_KEY);
    let confirmed_absent = bin.is_none() && {
        greenlift_policy::tooling::resolve_in(
            default_program,
            &dirs,
            &extensions,
            &greenlift_policy::tooling::exists_in_any_form,
        )
        .is_none()
    };
    let program = bin.unwrap_or(default_program);
    let mut command = std::process::Command::new(program);
    command
        .arg("resolve")
        .arg(key)
        .arg("--json")
        .env("PATH", &path)
        .current_dir(repo_dir);
    if let Some(scope) = scope {
        command.arg("--scope").arg(scope);
    }
    match greenlift_core::procs::run_with_timeout(
        command,
        greenlift_policy::tooling::PROBE_TIMEOUT,
        None,
        cancel,
    ) {
        Ok(end) => match end.ended {
            greenlift_core::procs::Ended::Exited(code) => {
                parse_greentopo_output(code, &end.stdout, &end.stderr)
            }
            other => GreentopoVerdict::ToolFailure {
                exit: -1,
                detail: format!(
                    "greentopo (`{program}`) did not answer: {}",
                    other.describe()
                ),
            },
        },
        Err(greenlift_core::procs::RunError::Spawn(e))
            if confirmed_absent && e.kind() == std::io::ErrorKind::NotFound =>
        {
            GreentopoVerdict::NotInstalled
        }
        Err(e) => GreentopoVerdict::ToolFailure {
            exit: -1,
            detail: format!(
                "greentopo (`{program}`) could not be launched: {e}; {}",
                greentopo_launch_hint(program, bin)
            ),
        },
    }
}

/// What to check when greentopo could not be launched, by where the
/// program came from: a declared `bin` plays PATH no part; otherwise
/// `greentopo` was found on PATH in some form and did not start.
fn greentopo_launch_hint(program: &str, declared_bin: Option<&str>) -> String {
    match declared_bin {
        Some(declared) => format!(
            "check that `{declared}`, the `bin` declared under [integrations] in greenlift.toml, exists and runs"
        ),
        None => format!(
            "check that `{program}` on PATH runs, or set `bin` under [integrations] in greenlift.toml"
        ),
    }
}

/// Architecture evidence assembled for a contract: explicit keys from the
/// contract plus repo path-to-key mappings whose paths the declared scope
/// could touch. Unlisted keys never block unrelated work (SPEC §7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchitectureEvidence {
    pub resolved: Vec<(String, GreentopoVerdict)>,
}

/// Why a context package could not be assembled. Sizing is a distinct
/// outcome from missing evidence (SPEC §7).
#[derive(Debug, Clone, PartialEq)]
pub enum ContextError {
    /// Required constraints exceed the configured budget. Never
    /// truncated, never silently dropped.
    SizingProblem {
        required_bytes: usize,
        budget_bytes: usize,
    },
    /// A contradiction on a key the task depends on blocks affected work.
    ContradictionBlocked {
        key: String,
        heads: Vec<String>,
        by_scope: Vec<ScopedHead>,
    },
    /// The task depends on a key greentopo cannot currently answer.
    NeedsDecision {
        key: String,
        verdict: GreentopoVerdict,
    },
    ToolFailure {
        key: String,
        detail: String,
    },
}

impl std::fmt::Display for ContextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SizingProblem {
                required_bytes,
                budget_bytes,
            } => write!(
                f,
                "sizing problem: required context is {required_bytes} bytes against a {budget_bytes}-byte budget; raise the budget or split the task"
            ),
            Self::ContradictionBlocked {
                key,
                heads,
                by_scope,
            } => write!(
                f,
                "greentopo reports a contradiction on `{key}` ({}); affected work is blocked until it is resolved",
                contradiction_detail(heads, by_scope)
            ),
            Self::NeedsDecision { key, verdict } => write!(
                f,
                "the task depends on `{key}` but greentopo's answer is {verdict:?}; needs_decision"
            ),
            Self::ToolFailure { key, detail } => {
                write!(f, "greentopo tool failure while resolving `{key}`: {detail}")
            }
        }
    }
}

impl std::error::Error for ContextError {}

/// A source file's identity at the base revision: git's own blob id,
/// which is a content hash the repository already computed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileFingerprint {
    pub path: String,
    pub blob: String,
}

/// How many files a context package fingerprints at most; beyond that
/// the manifest names the hint and says it was truncated rather than
/// growing without bound.
pub const FINGERPRINT_CAP: usize = 400;

/// One read hint's outcome: the blobs it resolved to, and whether the
/// cap cut the listing short. Truncation is a FLAG, not a fingerprint
/// row with a sentence where a path belongs — a consumer reading the
/// manifest had no way to tell that row from a file (style, audit §2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HintFingerprints {
    pub hint: String,
    pub files: Vec<FileFingerprint>,
    /// `FINGERPRINT_CAP` was reached: the hint points at more than the
    /// manifest records.
    pub truncated: bool,
}

/// A read hint the repository cannot resolve at the base revision — a
/// path that does not exist there, or a `git` that would not answer.
/// The worker would be pointed at nothing, so this is a preflight
/// problem, not an empty fingerprint list (audit V15).
#[derive(Debug, Clone, PartialEq)]
pub struct UnresolvableHint {
    pub hint: String,
    pub detail: String,
}

/// Every read hint that could not be resolved, named.
#[derive(Debug, Clone, PartialEq)]
pub struct UnresolvableHints(pub Vec<UnresolvableHint>);

impl std::fmt::Display for UnresolvableHints {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let listed: Vec<String> = self
            .0
            .iter()
            .map(|hint| format!("`{}` ({})", hint.hint, hint.detail))
            .collect();
        write!(
            f,
            "the contract's read hints do not resolve in the tree they are read from: {}",
            listed.join(", ")
        )
    }
}

impl std::error::Error for UnresolvableHints {}

/// What the read hints resolved to, hint by hint.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Fingerprinted {
    pub hints: Vec<HintFingerprints>,
}

impl Fingerprinted {
    /// Every fingerprint, in hint order.
    pub fn files(&self) -> Vec<FileFingerprint> {
        self.hints
            .iter()
            .flat_map(|hint| hint.files.iter().cloned())
            .collect()
    }

    /// The hints the cap cut short, by name.
    pub fn truncated_hints(&self) -> Vec<String> {
        self.hints
            .iter()
            .filter(|hint| hint.truncated)
            .map(|hint| hint.hint.clone())
            .collect()
    }
}

/// Fingerprint the files under each read hint in `hint_tree` (the base
/// revision, or the merged candidate tree under `from_candidate`), from the
/// tree itself (`git ls-tree`), so what the worker was pointed at is
/// recorded exactly as it was — whatever the working tree does later.
/// Git is the injected port, which is also what keeps the `GIT_*`
/// scrubbing `git::git_command` does on this path (audit V7).
pub fn fingerprint_hints(
    git: &dyn Git,
    repo_dir: &Path,
    hint_tree: &str,
    hints: &[String],
) -> Result<Fingerprinted, UnresolvableHints> {
    let mut resolved = Vec::new();
    let mut unresolvable = Vec::new();
    let mut counted = 0usize;
    for hint in hints {
        let listing = match git.run(
            repo_dir,
            &["ls-tree", "-r", hint_tree, "--", hint.trim_end_matches('/')],
        ) {
            Ok(listing) => listing,
            Err(e) => {
                unresolvable.push(UnresolvableHint {
                    hint: hint.clone(),
                    detail: e.to_string(),
                });
                continue;
            }
        };
        let mut files = Vec::new();
        let mut truncated = false;
        for line in listing.lines() {
            // `<mode> <type> <object>\t<path>`
            let Some((meta, path)) = line.split_once('\t') else {
                continue;
            };
            let mut fields = meta.split_whitespace();
            let (_mode, kind, object) = (fields.next(), fields.next(), fields.next());
            if kind != Some("blob") {
                continue;
            }
            let Some(object) = object else { continue };
            files.push(FileFingerprint {
                path: path.to_string(),
                blob: object.to_string(),
            });
            counted += 1;
            if counted >= FINGERPRINT_CAP {
                truncated = true;
                break;
            }
        }
        // A hint that names nothing in the tree points the worker at
        // nothing: said so, rather than silently contributing no rows.
        if files.is_empty() && !truncated {
            unresolvable.push(UnresolvableHint {
                hint: hint.clone(),
                detail: format!("no file under it exists at {hint_tree}"),
            });
            continue;
        }
        resolved.push(HintFingerprints {
            hint: hint.clone(),
            files,
            truncated,
        });
        if counted >= FINGERPRINT_CAP {
            break;
        }
    }
    if unresolvable.is_empty() {
        Ok(Fingerprinted { hints: resolved })
    } else {
        Err(UnresolvableHints(unresolvable))
    }
}

/// The program design a contract names, as it was at the base revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignInput {
    pub path: String,
    pub text: String,
}

/// Why a contract's design could not be read at preflight. Each is a
/// refusal of the contract, before any worker is paid for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesignError {
    /// No such file at the base revision, or git would not answer.
    Missing { path: String, detail: String },
    /// A design file handed in from disk ([`read_design_file`]) that
    /// could not be read.
    FileUnreadable { path: String, detail: String },
    /// Over [`greenlift_core::contract::MAX_DESIGN_BYTES`].
    TooLarge { path: String, bytes: usize },
    /// Not UTF-8: it could not be put verbatim in a prompt.
    NotText { path: String },
}

impl std::fmt::Display for DesignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing { path, detail } => {
                write!(
                    f,
                    "the design `{path}` cannot be read at the base revision: {detail}"
                )
            }
            Self::FileUnreadable { path, detail } => {
                write!(f, "the design file `{path}` cannot be read: {detail}")
            }
            Self::TooLarge { path, bytes } => write!(
                f,
                "the design `{path}` is {bytes} bytes, over the {} byte limit",
                greenlift_core::contract::MAX_DESIGN_BYTES
            ),
            Self::NotText { path } => write!(f, "the design `{path}` is not UTF-8 text"),
        }
    }
}

impl std::error::Error for DesignError {}

/// Read the contract's design from `base_sha` itself (`git show`), never
/// from the working tree, so the worker is handed what the base revision
/// holds whatever the tree does later. The size is asked first so an
/// oversized file is never loaded.
pub fn read_design(
    git: &dyn Git,
    repo_dir: &Path,
    base_sha: &str,
    path: &str,
) -> Result<DesignInput, DesignError> {
    let object = format!("{base_sha}:{path}");
    let missing = |detail: String| DesignError::Missing {
        path: path.to_string(),
        detail,
    };
    let size_text = git
        .run(repo_dir, &["cat-file", "-s", &object])
        .map_err(|e| missing(e.to_string()))?;
    let bytes: usize = size_text
        .trim()
        .parse()
        .map_err(|_| missing(format!("git answered `{}` for its size", size_text.trim())))?;
    if bytes > greenlift_core::contract::MAX_DESIGN_BYTES {
        return Err(DesignError::TooLarge {
            path: path.to_string(),
            bytes,
        });
    }
    let text = git
        .run(repo_dir, &["show", &object])
        .map_err(|e| missing(e.to_string()))?;
    // `git` text comes back lossy: a length that differs from the blob's
    // means a byte was replaced.
    if text.len() != bytes {
        return Err(DesignError::NotText {
            path: path.to_string(),
        });
    }
    Ok(DesignInput {
        path: path.to_string(),
        text,
    })
}

/// Read a design handed in from disk (`greenlift dataset replay --design`),
/// under the same limits a contract's design meets: at most
/// [`greenlift_core::contract::MAX_DESIGN_BYTES`], UTF-8 text. The size is asked
/// first so an oversized file is never loaded.
pub fn read_design_file(path: &Path) -> Result<DesignInput, DesignError> {
    let shown = path.display().to_string();
    let unreadable = |e: std::io::Error| DesignError::FileUnreadable {
        path: shown.clone(),
        detail: e.to_string(),
    };
    let bytes = std::fs::metadata(path).map_err(unreadable)?.len();
    let bytes = usize::try_from(bytes).unwrap_or(usize::MAX);
    if bytes > greenlift_core::contract::MAX_DESIGN_BYTES {
        return Err(DesignError::TooLarge { path: shown, bytes });
    }
    let raw = std::fs::read(path).map_err(unreadable)?;
    let text = String::from_utf8(raw).map_err(|_| DesignError::NotText {
        path: shown.clone(),
    })?;
    Ok(DesignInput { path: shown, text })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolVersions {
    pub greenlift: String,
    pub greentopo: Option<String>,
    pub amont: Option<String>,
    #[serde(default)]
    pub claude_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextManifest {
    pub contract_hash: String,
    pub base_sha: String,
    pub policy_hash: String,
    pub tool_versions: ToolVersions,
    pub fingerprints: Vec<FileFingerprint>,
    /// Read hints whose listing hit `FINGERPRINT_CAP`: the worker was
    /// pointed at more than this manifest records.
    #[serde(default)]
    pub truncated_hints: Vec<String>,
    /// The environment variables a greenlift-launched worker was given, by
    /// NAME. A new manifest records none: the agent inherits the session's
    /// environment. Kept so an older manifest, which lists names, parses.
    #[serde(default)]
    pub worker_env: Vec<String>,
    pub architecture: ArchitectureEvidence,
    pub verification_profile: String,
    /// Constraints included verbatim; the manifest reports their size so
    /// the sizing problem is observable before dispatch.
    pub constraints: Vec<String>,
    pub budget_bytes: usize,
    /// What the worker actually receives, measured: objective,
    /// acceptance criteria, constraints and entry points together. The
    /// budget is checked against this, not against the constraints
    /// alone, so a sizing problem is raised on the real prompt.
    #[serde(default)]
    pub package_bytes: usize,
    /// Whether a turn ceiling was enforceable on this run's harness
    /// ("harness" or "unavailable"). SPEC §11 lists turns among the
    /// ceilings; Claude Code 2.1.x takes no turn flag, so this manifest
    /// records which it was instead of implying one was applied.
    #[serde(default)]
    pub turn_ceiling: String,
    /// Always "none asked for": greenlift keeps no OS sandbox. The record stays
    /// so a reader of an older manifest, or an older reader of this one,
    /// still parses it.
    #[serde(default)]
    pub sandbox: SandboxRecord,
    /// What confines each way the worker can act on the machine.
    #[serde(default)]
    pub confinement: Confinement,
    /// How the worker's environment is kept from its subprocesses: `session`
    /// in a new manifest (the agent inherits the session's environment),
    /// `scrub` or `credentials-deny` in an older one, empty in one written
    /// before this was recorded.
    #[serde(default)]
    pub env_protection: String,
    /// Advisory guidance (SPEC §7): the constraint index, the full
    /// statements, greentopo's ranking and every gap. Evidence only; it is not
    /// compared and never counts toward `package_bytes`.
    #[serde(default)]
    pub guidance: Guidance,
    /// The contract's program design, verbatim as it was at the base
    /// revision. It is part of the package the worker receives, so its
    /// bytes count in `package_bytes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<String>,
    /// SHA-256 of `design`; the contract hash covers only the path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_sha256: Option<String>,
    /// The holdouts the contract's criteria name, resolved at preflight
    /// (ADR-0045): name, store commit and digest, never the store, path
    /// or overlay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holdouts: Vec<greenlift_admission::holdout::HoldoutRecord>,
    /// Decision keys the task depends on that were not checked because
    /// greentopo is not installed and not required (ADR-0047). Reported through
    /// a guidance gap; never read as resolved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchecked_keys: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxRecord {
    pub requested: bool,
    pub verified: Option<String>,
}

/// The mechanism that bounds each channel: `session` (the Claude Code
/// session's own sandbox and permissions, which a native agent runs
/// under). Older manifests hold `os` (greenlift's former OS sandbox),
/// `worktree` (the file tools' own path rule), `allowlist` (permission
/// rules greenlift once passed) or `none`; empty fields are a manifest from
/// before this was recorded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confinement {
    pub bash: String,
    pub file_tools: String,
    pub web: String,
    pub mcp: String,
}

impl Confinement {
    /// The session bounds every channel: greenlift applies no confinement of
    /// its own to a native agent.
    fn session() -> Self {
        let all = |mechanism: &str| Self {
            bash: mechanism.into(),
            file_tools: mechanism.into(),
            web: mechanism.into(),
            mcp: mechanism.into(),
        };
        all("session")
    }
}

pub struct ContextInputs<'a> {
    pub contract: &'a TaskContract,
    pub repo: &'a RepoPolicy,
    pub contract_hash: &'a str,
    pub base_sha: &'a str,
    pub policy_hash: &'a str,
    pub fingerprints: Fingerprinted,
    pub tool_versions: ToolVersions,
    /// Whether the harness this run will dispatch on can take a turn
    /// ceiling (`greenlift_policy::backend::TurnCeiling`).
    pub turn_ceiling: greenlift_policy::backend::TurnCeiling,
    /// The decision corpus, as a port, so tests supply verdicts without
    /// invoking the real binary.
    pub resolver: &'a dyn DecisionResolver,
    /// The contract's design as read from the base revision
    /// ([`read_design`]); `None` when the contract names none.
    pub design: Option<DesignInput>,
    /// The directory name of the source repository's root (never a task
    /// worktree's directory), as greentopo's corpus names the repository.
    pub repo_name: Option<String>,
    /// Holdouts resolved at preflight; recorded in the manifest.
    pub holdouts: Vec<greenlift_admission::holdout::HoldoutRecord>,
}

/// Assemble the context manifest. Fails on contradiction (blocked), on
/// an unanswered depended-upon key (needs_decision), on tool failure,
/// and on sizing problems — in that order of precedence, since a blocked
/// task should not pay for context it cannot use.
pub fn assemble(inputs: ContextInputs<'_>) -> Result<ContextManifest, ContextError> {
    let ContextInputs {
        contract,
        repo,
        contract_hash,
        base_sha,
        policy_hash,
        fingerprints,
        tool_versions,
        turn_ceiling,
        resolver,
        design,
        repo_name,
        holdouts,
    } = inputs;

    let manifest_greentopo_version = tool_versions.greentopo.clone();
    let mut keys: Vec<String> = contract.architecture.keys.clone();
    for mapping in &repo.architecture.mapping {
        let touched = contract
            .scope_patterns()
            .iter()
            .any(|scope| scope_could_touch(scope, &mapping.paths));
        if touched {
            keys.extend(mapping.keys.iter().cloned());
        }
    }
    keys.sort();
    keys.dedup();

    let greentopo_mode = repo.integrations.greentopo.as_ref().map(|d| d.mode());
    let mut unchecked_keys: Vec<String> = Vec::new();
    let mut resolved = Vec::new();
    for key in &keys {
        let verdict = resolver.resolve(key, contract.architecture.scope.as_deref());
        match &verdict {
            GreentopoVerdict::Contradiction { heads, by_scope } => {
                return Err(ContextError::ContradictionBlocked {
                    key: key.clone(),
                    heads: heads.clone(),
                    by_scope: by_scope.clone(),
                })
            }
            GreentopoVerdict::Undecided
            | GreentopoVerdict::Unknown
            | GreentopoVerdict::Retired { .. } => {
                return Err(ContextError::NeedsDecision {
                    key: key.clone(),
                    verdict: verdict.clone(),
                })
            }
            GreentopoVerdict::ToolFailure { detail, .. } => {
                return Err(ContextError::ToolFailure {
                    key: key.clone(),
                    detail: detail.clone(),
                })
            }
            // Confirmed absent and not required: the key is reported as
            // unchecked, never as resolved (ADR-0047).
            GreentopoVerdict::NotInstalled
                if matches!(greentopo_mode, None | Some(DependencyMode::Optional)) =>
            {
                unchecked_keys.push(key.clone());
                continue;
            }
            GreentopoVerdict::NotInstalled => {
                return Err(ContextError::ToolFailure {
                    key: key.clone(),
                    detail: "greentopo is not installed".to_string(),
                })
            }
            GreentopoVerdict::Active { .. } => {}
        }
        resolved.push((key.clone(), verdict));
    }

    let mut guidance = gather_guidance(
        resolver,
        &RelevantQuery {
            paths: guidance::query_paths(contract.scope_patterns(), &contract.read_hints),
            text: contract.objective.clone(),
        },
        &keys,
        manifest_greentopo_version,
    );
    guidance.repo_name = repo_name;
    if !unchecked_keys.is_empty() {
        guidance.record(GuidanceGap::new(
            GuidanceSource::DecisionKeys,
            guidance::GapCause::NotLaunched,
            guidance::key_list(&unchecked_keys),
        ));
    }

    // The constraint is the decision in the record's own words — what
    // `greentopo resolve --json` carries as `choice` and `reason`; the full
    // body stays behind `greentopo show ADR` for the worker to fetch on demand.
    let constraints: Vec<String> = resolved
        .iter()
        .filter_map(|(key, verdict)| match verdict {
            GreentopoVerdict::Active {
                adr,
                choice,
                reason,
            } => Some(match (choice, reason) {
                (Some(choice), Some(reason)) => {
                    format!("`{key}` ({adr}): {choice} — because {reason}")
                }
                (Some(choice), None) => format!("`{key}` ({adr}): {choice}"),
                (None, Some(_) | None) => {
                    format!("`{key}` is decided by {adr} (run `greentopo show {adr}` for the text)")
                }
            }),
            // Only an Active verdict carries a constraint: Undecided and
            // Unknown decide nothing, Retired decides nothing any more,
            // and Contradiction/ToolFailure were already refused above.
            GreentopoVerdict::Undecided
            | GreentopoVerdict::Unknown
            | GreentopoVerdict::Retired { .. }
            | GreentopoVerdict::Contradiction { .. }
            | GreentopoVerdict::NotInstalled
            | GreentopoVerdict::ToolFailure { .. } => None,
        })
        .collect();

    // The budget bounds the package the worker receives (SPEC §7:
    // "the objective, acceptance criteria, necessary constraints, a
    // small set of entry points"), not the constraints alone — an
    // objective or an acceptance list that alone overruns the budget is
    // just as much a sizing problem, and counting a subset raised it on
    // the wrong number. Large files and logs are referenced by path, so
    // they are not part of this sum by design.
    let package_bytes = contract.objective.len()
        + contract
            .acceptance
            .iter()
            .map(|criterion| criterion.statement().len())
            .sum::<usize>()
        + constraints
            .iter()
            .map(|constraint| constraint.len())
            .sum::<usize>()
        + contract
            .read_hints
            .iter()
            .map(|hint| hint.len())
            .sum::<usize>()
        + design.as_ref().map_or(0, |design| design.text.len());

    let manifest = ContextManifest {
        contract_hash: contract_hash.to_string(),
        base_sha: base_sha.to_string(),
        policy_hash: policy_hash.to_string(),
        tool_versions,
        fingerprints: fingerprints.files(),
        truncated_hints: fingerprints.truncated_hints(),
        // The agent inherits the session's environment; greenlift names none.
        worker_env: Vec::new(),
        architecture: ArchitectureEvidence { resolved },
        verification_profile: contract.verification_profile.clone(),
        constraints: constraints.clone(),
        budget_bytes: repo.context.budget_bytes,
        package_bytes,
        turn_ceiling: turn_ceiling.as_str().to_string(),
        sandbox: SandboxRecord::default(),
        confinement: Confinement::session(),
        env_protection: "session".to_string(),
        guidance,
        design_sha256: design.as_ref().map(|d| sha256_hex(d.text.as_bytes())),
        design: design.map(|d| d.text),
        holdouts,
        unchecked_keys,
    };

    if manifest.package_bytes > manifest.budget_bytes {
        return Err(ContextError::SizingProblem {
            required_bytes: manifest.package_bytes,
            budget_bytes: manifest.budget_bytes,
        });
    }
    Ok(manifest)
}

/// Ask the resolver for the advisory guidance. Nothing here can fail a
/// run: each failure becomes a gap, and guidance over its own budget is
/// trimmed (`guidance::fit_budget`). Keys already binding are not repeated
/// in the relevant block.
pub fn gather_guidance(
    resolver: &dyn DecisionResolver,
    query: &RelevantQuery,
    binding_keys: &[String],
    greentopo_version: Option<String>,
) -> Guidance {
    let mut guidance = Guidance {
        greentopo_version,
        ..Guidance::default()
    };
    let mut greentopo_missing = false;
    match resolver.constraint_rules() {
        Ok(rules) => {
            guidance.index = rules
                .rules
                .iter()
                .filter(|rule| !rules.code_rules.iter().any(|code| code.id == rule.id))
                .map(|rule| rule.id.clone())
                .collect();
            guidance.rules = rules.rules;
            guidance.omitted = rules.omitted;
            guidance.code_rules = rules.code_rules;
            guidance.gaps.extend(rules.notes);
        }
        Err(gap) => {
            greentopo_missing = gap.is_not_launched();
            guidance.record(gap);
        }
    }
    // A greentopo that will not launch fails the second question the same
    // way: one gap, not two.
    if !greentopo_missing {
        match resolver.relevant(query) {
            Ok(relevant) => {
                guidance.relevant_keys = relevant
                    .keys
                    .into_iter()
                    .filter(|ranked| !binding_keys.contains(&ranked.key))
                    .collect();
                guidance.relevant_rules = relevant.rules;
            }
            Err(gap) => guidance.record(gap),
        }
    }
    guidance::fit_budget(&mut guidance, GUIDANCE_BUDGET_BYTES);
    guidance
}

/// Same conservative overlap logic as the router, applied between the
/// contract's declared scope and a repo architecture mapping's paths.
fn scope_could_touch(scope: &str, mapping_paths: &[String]) -> bool {
    mapping_paths
        .iter()
        .any(|pattern| greenlift_core::contract::scope::scope_could_touch(scope, pattern))
}

/// Hash a context manifest for the ledger: content-addressed evidence.
pub fn manifest_hash(manifest: &ContextManifest) -> String {
    sha256_hex(&serde_json::to_vec(manifest).expect("manifest serializes"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_policy::policy::ArchitectureConfig;

    /// `baseline_key` takes any `Serialize` since the verify cut: a real
    /// `ToolVersions` must key exactly as its four-field JSON object does, or
    /// every cached baseline would be retired silently.
    #[test]
    fn tool_versions_key_a_baseline_as_their_json_object_does() {
        let tools = ToolVersions {
            greenlift: "0.1.0".into(),
            greentopo: None,
            amont: Some("amont 1.36.1".into()),
            claude_code: None,
        };
        let object = serde_json::json!({
            "greenlift": "0.1.0",
            "greentopo": null,
            "amont": "amont 1.36.1",
            "claude_code": null,
        });
        let profile = greenlift_policy::policy::VerificationProfile::default();
        let toolchain = greenlift_verify::verify::Toolchain {
            programs: Vec::new(),
            os: "linux".into(),
            arch: "x86_64".into(),
        };
        let real = greenlift_verify::verify::baseline_key("t", &profile, &tools, &toolchain);
        assert_eq!(
            real,
            greenlift_verify::verify::baseline_key("t", &profile, &object, &toolchain)
        );
    }

    #[test]
    fn the_candidates_program_defaults_to_greenspotter() {
        assert_eq!(candidates::GREENSPOTTER_ENV, "GREENLIFT_GREENSPOTTER");
        if std::env::var_os(candidates::GREENSPOTTER_ENV).is_none() {
            assert_eq!(greenspotter_program(), "greenspotter");
        }
    }

    fn contract(architecture_keys: &[&str]) -> TaskContract {
        let mut c = TaskContract::from_json_str(
            &serde_json::json!({
                "schema_version": 1,
                "kind": "change",
                "objective": "Fix JSON escaping",
                "base_ref": "HEAD",
                "write_scope": ["crates/amont/**"],
                "acceptance": ["output parses"],
                "verification_profile": "rust-change",
            })
            .to_string(),
        )
        .expect("contract parses");
        c.architecture.keys = architecture_keys.iter().map(|k| k.to_string()).collect();
        c
    }

    fn repo() -> RepoPolicy {
        RepoPolicy::from_toml_str(greenlift_policy::policy::INIT_TEMPLATE).expect("policy parses")
    }

    fn inputs<'a>(
        contract: &'a TaskContract,
        repo: &'a RepoPolicy,
        resolver: &'a dyn DecisionResolver,
    ) -> ContextInputs<'a> {
        ContextInputs {
            contract,
            repo,
            contract_hash: "chash",
            base_sha: "deadbeef",
            policy_hash: "phash",
            fingerprints: Fingerprinted {
                hints: vec![HintFingerprints {
                    hint: "crates/amont/src".into(),
                    files: vec![FileFingerprint {
                        path: "crates/amont/src/main.rs".into(),
                        blob: "abc".into(),
                    }],
                    truncated: false,
                }],
            },
            tool_versions: ToolVersions {
                greenlift: "0.1.0".into(),
                greentopo: Some("1.3.2".into()),
                amont: Some("1.36.0".into()),
                claude_code: None,
            },
            turn_ceiling: greenlift_policy::backend::TurnCeiling::Unavailable,
            resolver,
            design: None,
            repo_name: Some("greenlift".into()),
            holdouts: Vec::new(),
        }
    }

    fn active(key: &str, _scope: Option<&str>) -> GreentopoVerdict {
        let _ = key;
        GreentopoVerdict::Active {
            adr: "ADR-0021".into(),
            choice: None,
            reason: None,
        }
    }

    #[test]
    fn parses_each_verdict_state_from_greentopo_json() {
        assert_eq!(
            parse_greentopo_output(
                0,
                r#"{"state":"active","exit":0,"key":"storage.object-store","adr":"ADR-0021",
                    "choice":"RGW behind Ceph","reason":"one storage plane"}"#,
                ""
            ),
            GreentopoVerdict::Active {
                adr: "ADR-0021".into(),
                choice: Some("RGW behind Ceph".into()),
                reason: Some("one storage plane".into()),
            }
        );
        assert_eq!(
            parse_greentopo_output(4, r#"{"state":"undecided","exit":4,"key":"k"}"#, ""),
            GreentopoVerdict::Undecided
        );
        assert_eq!(
            parse_greentopo_output(
                5,
                r#"{"state":"contradiction","exit":5,"heads":[{"adr":"ADR-0001"},{"adr":"ADR-0002"}]}"#,
                ""
            ),
            GreentopoVerdict::Contradiction {
                heads: vec!["ADR-0001".into(), "ADR-0002".into()],
                by_scope: Vec::new(),
            }
        );
        assert_eq!(
            parse_greentopo_output(6, r#"{"state":"retired","exit":6,"adr":"ADR-0002"}"#, ""),
            GreentopoVerdict::Retired {
                adr: "ADR-0002".into()
            }
        );
        assert_eq!(
            parse_greentopo_output(7, r#"{"state":"unknown","exit":7,"key":"k"}"#, ""),
            GreentopoVerdict::Unknown
        );
    }

    #[test]
    fn tool_failures_stay_distinct_from_verdicts() {
        assert_eq!(
            parse_greentopo_output(
                3,
                r#"{"ok":false,"exit":3,"error":"unreadable corpus"}"#,
                ""
            ),
            GreentopoVerdict::ToolFailure {
                exit: 3,
                detail: "unreadable corpus".into()
            }
        );
        assert_eq!(
            parse_greentopo_output(1, "not json at all", ""),
            GreentopoVerdict::ToolFailure {
                exit: 1,
                detail: "greentopo resolve exited 1: unparseable output: \"not json at all\""
                    .into()
            }
        );
        let verdict = parse_greentopo_output(0, r#"{"state":"weird"}"#, "");
        assert!(
            matches!(verdict, GreentopoVerdict::ToolFailure { .. }),
            "{verdict:?}"
        );
    }

    fn failure(exit: i32, detail: &str) -> GreentopoVerdict {
        GreentopoVerdict::ToolFailure {
            exit,
            detail: detail.into(),
        }
    }

    const BOOM: &str = r#"{"error":"boom","exit":3,"findings":[],"ok":false}"#;

    /// greentopo 4.x writes the error document of a failure on stderr and
    /// leaves stdout empty, whichever of exits 1, 2 and 3 it ended with.
    #[test]
    fn a_4x_failure_reads_its_message_from_stderr() {
        for exit in [1, 2, 3] {
            assert_eq!(
                parse_greentopo_output(exit, "", &format!("{BOOM}\n")),
                failure(exit, "boom")
            );
        }
    }

    /// greentopo 3.x wrote the same document on stdout.
    #[test]
    fn a_3x_failure_reads_its_message_from_stdout() {
        assert_eq!(parse_greentopo_output(3, BOOM, ""), failure(3, "boom"));
    }

    #[test]
    fn stderr_wins_when_both_streams_hold_a_document() {
        let stdout = r#"{"error":"from stdout","exit":3,"ok":false}"#;
        let stderr = r#"{"error":"from stderr","exit":3,"ok":false}"#;
        assert_eq!(
            parse_greentopo_output(3, stdout, stderr),
            failure(3, "from stderr")
        );
    }

    #[test]
    fn a_warning_line_before_the_document_does_not_hide_it() {
        let stderr = format!("warning: corpus has 2 drafts\n{BOOM}\n");
        assert_eq!(parse_greentopo_output(3, "", &stderr), failure(3, "boom"));
    }

    /// A usage error is plain text on stderr even under `--json`: its first
    /// non-empty line is the message, and only that line.
    #[test]
    fn a_plain_text_usage_error_gives_its_first_line() {
        let stderr = "\nerror: unexpected argument '--frob'\n\nUsage: greentopo resolve <KEY>\n";
        assert_eq!(
            parse_greentopo_output(2, "", stderr),
            failure(
                2,
                "greentopo resolve exited 2: error: unexpected argument '--frob'"
            )
        );
    }

    #[test]
    fn a_long_or_escaped_stderr_line_is_capped_and_escaped() {
        let long = "x".repeat(10 * 1024);
        let GreentopoVerdict::ToolFailure { detail, .. } = parse_greentopo_output(2, "", &long)
        else {
            panic!("a failure");
        };
        assert_eq!(
            detail,
            format!(
                "greentopo resolve exited 2: {}...",
                "x".repeat(DETAIL_CHARS)
            )
        );
        let ansi = "\u{1b}[31merror\u{1b}[0m: bad";
        let GreentopoVerdict::ToolFailure { detail, .. } = parse_greentopo_output(2, "", ansi)
        else {
            panic!("a failure");
        };
        assert!(!detail.contains('\u{1b}'), "{detail}");
        assert!(detail.contains("\\u{1b}[31merror"), "{detail}");
        let GreentopoVerdict::ToolFailure { detail, .. } =
            parse_greentopo_output(2, "", "error: \u{202E}txt.exe")
        else {
            panic!("a failure");
        };
        assert!(!detail.contains('\u{202E}'), "{detail}");
        let document = r#"{"error":"\u001b[31mred","exit":3,"ok":false}"#;
        assert_eq!(
            parse_greentopo_output(3, "", document),
            failure(3, "\\u{1b}[31mred")
        );
    }

    #[test]
    fn an_unparseable_stdout_is_capped_too() {
        let long = "y".repeat(10 * 1024);
        assert_eq!(
            parse_greentopo_output(1, &long, ""),
            failure(
                1,
                &format!(
                    "greentopo resolve exited 1: unparseable output: \"{}...\"",
                    "y".repeat(DETAIL_CHARS)
                )
            )
        );
    }

    /// An exit outside 0 and 4–7 is never a verdict, and its exit code is the
    /// process's, not the document's `exit` field.
    #[test]
    fn a_non_verdict_exit_is_a_failure_whatever_stdout_says() {
        assert_eq!(
            parse_greentopo_output(137, "", "Killed\n"),
            failure(137, "greentopo resolve exited 137: Killed")
        );
        let verdict = r#"{"state":"active","exit":0,"adr":"ADR-0021"}"#;
        assert!(matches!(
            parse_greentopo_output(3, verdict, ""),
            GreentopoVerdict::ToolFailure { exit: 3, .. }
        ));
        assert_eq!(
            parse_greentopo_output(2, "", r#"{"error":"boom","exit":3,"ok":false}"#),
            failure(2, "boom")
        );
    }

    /// A verdict is read from stdout; noise on stderr changes nothing.
    #[test]
    fn a_verdict_ignores_stderr() {
        assert_eq!(
            parse_greentopo_output(
                4,
                r#"{"state":"undecided","exit":4,"key":"k"}"#,
                &format!("warning: slow corpus\n{BOOM}\n")
            ),
            GreentopoVerdict::Undecided
        );
    }

    /// A fake greentopo at `dir/greentopo` running `body`.
    #[cfg(unix)]
    fn fake_greentopo(dir: &Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let greentopo = dir.join("greentopo");
        std::fs::write(&greentopo, format!("#!/bin/sh\n{body}\n")).expect("write");
        std::fs::set_permissions(&greentopo, std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
        greenlift_core::test_support::prime_script(&greentopo);
    }

    /// Through the real caller: the document on stderr is the message, and
    /// with a different document on each stream the stderr one wins, so a
    /// caller that swapped the two streams fails here.
    #[cfg(unix)]
    #[test]
    fn the_caller_hands_both_streams_to_the_parser() {
        let dir = greenlift_core::test_support::temp_dir("greentopo-stderr-doc");
        fake_greentopo(&dir, &format!("printf '%s\\n' '{BOOM}' >&2\nexit 3"));
        assert_eq!(resolve_with_path(&dir, None, &dir), failure(3, "boom"));

        let both = greenlift_core::test_support::temp_dir("greentopo-both-docs");
        fake_greentopo(
            &both,
            concat!(
                r#"printf '%s\n' '{"error":"stdout-message","exit":3,"ok":false}'"#,
                "\n",
                r#"printf '%s\n' '{"error":"stderr-message","exit":3,"ok":false}' >&2"#,
                "\nexit 3"
            ),
        );
        assert_eq!(
            resolve_with_path(&both, None, &both),
            failure(3, "stderr-message")
        );
    }

    #[test]
    fn active_decisions_assemble_into_constraints() {
        let c = contract(&["storage.object-store"]);
        let r = repo();
        let manifest = assemble(inputs(&c, &r, &active)).expect("assembles");
        assert_eq!(manifest.architecture.resolved.len(), 1);
        assert_eq!(manifest.constraints.len(), 1);
        assert_eq!(manifest.base_sha, "deadbeef");
        assert_eq!(manifest.fingerprints[0].path, "crates/amont/src/main.rs");
        let hash = manifest_hash(&manifest);
        assert_eq!(hash.len(), 64);
    }

    #[test]
    fn contradiction_blocks_affected_work() {
        let c = contract(&["api.gateway"]);
        let r = repo();
        let contradiction = |_: &str, _: Option<&str>| GreentopoVerdict::Contradiction {
            heads: vec!["ADR-0001".into(), "ADR-0002".into()],
            by_scope: Vec::new(),
        };
        let err = assemble(inputs(&c, &r, &contradiction)).unwrap_err();
        assert_eq!(
            err,
            ContextError::ContradictionBlocked {
                key: "api.gateway".into(),
                heads: vec!["ADR-0001".into(), "ADR-0002".into()],
                by_scope: Vec::new(),
            }
        );
    }

    #[test]
    fn a_cross_scope_contradiction_names_each_scope_and_adr() {
        let two_adrs = parse_greentopo_output(
            5,
            r#"{"state":"contradiction","exit":5,"matched_scope":null,"heads":[{"adr":"ADR-0010"},{"adr":"ADR-0020"}],"by_scope":[{"scope":"duro-stack","adr":"ADR-0010"},{"scope":"*","adr":"ADR-0020"}]}"#,
            "",
        );
        let one_adr = parse_greentopo_output(
            5,
            r#"{"state":"contradiction","exit":5,"matched_scope":null,"heads":[{"adr":"ADR-0010"}],"by_scope":[{"scope":"duro-stack","adr":"ADR-0010"},{"scope":"*","adr":"ADR-0010"}]}"#,
            "",
        );
        for verdict in [two_adrs, one_adr] {
            let GreentopoVerdict::Contradiction { heads, by_scope } = verdict else {
                panic!("expected a contradiction");
            };
            let message = ContextError::ContradictionBlocked {
                key: "stack.sql-layer".into(),
                heads,
                by_scope,
            }
            .to_string();
            assert!(message.contains("scope duro-stack"), "{message}");
            assert!(message.contains("scope *"), "{message}");
            assert!(message.contains("ADR-0010"), "{message}");
            assert!(!message.contains("0 heads"), "{message}");
        }
    }

    #[test]
    fn a_contradiction_without_by_scope_names_the_head_ids() {
        let message = ContextError::ContradictionBlocked {
            key: "k".into(),
            heads: vec!["ADR-0001".into(), "ADR-0002".into()],
            by_scope: Vec::new(),
        }
        .to_string();
        assert!(message.contains("ADR-0001, ADR-0002"), "{message}");
    }

    #[test]
    fn undecided_gates_only_tasks_that_depend_on_it() {
        let c = contract(&[]);
        let r = repo();
        // No keys: an unrelated undecided key cannot block anything.
        let undecided = |_: &str, _: Option<&str>| GreentopoVerdict::Undecided;
        assemble(inputs(&c, &r, &undecided)).expect("no keys means no dependency");

        let dependent = contract(&["api.gateway"]);
        let err = assemble(inputs(&dependent, &r, &undecided)).unwrap_err();
        assert!(matches!(err, ContextError::NeedsDecision { .. }), "{err:?}");
    }

    #[test]
    fn tool_failure_is_not_a_verdict() {
        let c = contract(&["k"]);
        let r = repo();
        let broken = |_: &str, _: Option<&str>| GreentopoVerdict::ToolFailure {
            exit: 3,
            detail: "unreadable".into(),
        };
        let err = assemble(inputs(&c, &r, &broken)).unwrap_err();
        assert!(matches!(err, ContextError::ToolFailure { .. }), "{err:?}");
    }

    fn repo_with_greentopo(mode: Option<greenlift_policy::policy::DependencyMode>) -> RepoPolicy {
        let mut r = repo();
        r.integrations.greentopo = mode.map(greenlift_policy::policy::Dependency::Mode);
        r
    }

    fn not_installed(_: &str, _: Option<&str>) -> GreentopoVerdict {
        GreentopoVerdict::NotInstalled
    }

    fn assert_unchecked(
        keys: &[&str],
        mode: Option<greenlift_policy::policy::DependencyMode>,
    ) -> String {
        let c = contract(keys);
        let r = repo_with_greentopo(mode);
        let manifest = assemble(inputs(&c, &r, &not_installed)).expect("absence does not block");
        assert_eq!(
            manifest.unchecked_keys,
            keys.iter().map(|k| k.to_string()).collect::<Vec<_>>()
        );
        assert!(manifest.architecture.resolved.is_empty());
        let gaps: Vec<_> = manifest
            .guidance
            .gaps
            .iter()
            .filter(|g| g.source == GuidanceSource::DecisionKeys)
            .collect();
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        gaps[0].describe()
    }

    #[test]
    fn not_installed_with_optional_greentopo_reports_the_key_unchecked() {
        let described = assert_unchecked(
            &["k"],
            Some(greenlift_policy::policy::DependencyMode::Optional),
        );
        assert_eq!(
            described,
            "greentopo: not installed, decision keys k not checked (reported, not passed)"
        );
    }

    #[test]
    fn not_installed_with_greentopo_unset_reports_the_key_unchecked() {
        let described = assert_unchecked(&["k"], None);
        assert_eq!(
            described,
            "greentopo: not installed, decision keys k not checked (reported, not passed)"
        );
    }

    #[test]
    fn not_installed_with_required_greentopo_blocks() {
        let c = contract(&["k"]);
        let r = repo_with_greentopo(Some(greenlift_policy::policy::DependencyMode::Required));
        let err = assemble(inputs(&c, &r, &not_installed)).unwrap_err();
        assert!(matches!(err, ContextError::ToolFailure { .. }), "{err:?}");
    }

    #[test]
    fn not_installed_with_greentopo_off_blocks() {
        let c = contract(&["k"]);
        let r = repo_with_greentopo(Some(greenlift_policy::policy::DependencyMode::Off));
        let err = assemble(inputs(&c, &r, &not_installed)).unwrap_err();
        assert!(matches!(err, ContextError::ToolFailure { .. }), "{err:?}");
    }

    #[test]
    fn tool_failure_blocks_even_with_optional_greentopo() {
        let c = contract(&["k"]);
        let r = repo_with_greentopo(Some(greenlift_policy::policy::DependencyMode::Optional));
        let broken = |_: &str, _: Option<&str>| GreentopoVerdict::ToolFailure {
            exit: 3,
            detail: "unreadable".into(),
        };
        let err = assemble(inputs(&c, &r, &broken)).unwrap_err();
        assert!(matches!(err, ContextError::ToolFailure { .. }), "{err:?}");
    }

    #[test]
    fn unchecked_keys_beyond_five_are_summarised() {
        let described = assert_unchecked(
            &["k1", "k2", "k3", "k4", "k5", "k6", "k7"],
            Some(greenlift_policy::policy::DependencyMode::Optional),
        );
        assert_eq!(
            described,
            "greentopo: not installed, decision keys k1, k2, k3, k4, k5 and 2 more not checked (reported, not passed)"
        );
    }

    fn resolve_with_path(repo_dir: &Path, bin: Option<&str>, path_dir: &Path) -> GreentopoVerdict {
        greentopo_resolve_in(
            repo_dir,
            "k",
            None,
            bin,
            path_dir.as_os_str().to_owned(),
            None,
        )
    }

    #[test]
    fn an_empty_path_with_no_declared_bin_is_not_installed() {
        let dir = greenlift_core::test_support::temp_dir("greentopo-absent");
        assert_eq!(
            resolve_with_path(&dir, None, &dir),
            GreentopoVerdict::NotInstalled
        );
    }

    // Unix only: the fake greentopo is a `sh` script made executable by mode.
    #[cfg(unix)]
    #[test]
    fn a_repository_without_a_corpus_takes_the_embedded_fleet_pack_by_default() {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("greentopo-fleet");
        let repository = dir.join("repository");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&repository).expect("repository");
        let fake = dir.join("fake-greentopo");
        let script = "#!/bin/sh\nif [ -f .adr.yaml ] && grep -q decisions.pack .adr.yaml && [ -s decisions.pack ]; then\n  printf '%s' '{\"rules\":[{\"active\":true,\"adopts\":\"ADR-0011\",\"body\":\"B\",\"file\":\"aval.pack\",\"governs\":\"code\",\"id\":\"names.reveal-intent\",\"level\":\"constraint\",\"pack\":\"decisions\",\"source\":\"x\",\"statement\":\"S\"}]}'\nelse\n  exit 3\nfi\n";
        std::fs::write(&fake, script).expect("fake greentopo");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        // Its first exec on macOS is assessed, past the 5 s guidance
        // timeout under load: run it once before anything is timed.
        greenlift_core::test_support::prime_script(&fake);
        let mut cli = GreentopoCli::new(repository)
            .with_bin(fake.to_str())
            .with_fleet_cache(cache.clone());
        cli.fleet_decisions = None;
        let rules = cli.constraint_rules().expect("the fleet's rules");
        assert_eq!(rules.code_rules.len(), 1);
        assert_eq!(rules.code_rules[0].id, "names.reveal-intent");
        let materialised: Vec<_> = std::fs::read_dir(&cache).expect("cache").collect();
        assert_eq!(materialised.len(), 1);
    }

    #[test]
    fn two_first_writers_of_the_fleet_cache_both_get_the_directory() {
        let dir = greenlift_core::test_support::temp_dir("fleet-race");
        let cache = dir.join("cache");
        let writers: Vec<_> = (0..8)
            .map(|_| {
                let cache = cache.clone();
                std::thread::spawn(move || materialise_fleet_pack(&cache, EMBEDDED_FLEET_PACK))
            })
            .collect();
        for writer in writers {
            let materialised = writer.join().expect("writer").expect("the directory");
            assert!(materialised.join(".adr.yaml").is_file());
        }
    }

    #[test]
    fn a_real_greentopo_reads_the_materialised_fleet_pack() {
        let dir = greenlift_core::test_support::temp_dir("fleet-real-greentopo");
        let materialised =
            materialise_fleet_pack(&dir.join("cache"), EMBEDDED_FLEET_PACK).expect("materialised");
        let output = match std::process::Command::new("greentopo")
            .args(["rules", "--level", "constraint", "--full", "--json"])
            .current_dir(&materialised)
            .output()
        {
            Ok(output) => output,
            // no greentopo installed here: the fake-greentopo tests still cover the wiring
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                eprintln!(
                    "skipped: no greentopo on PATH; the fake-greentopo tests cover the wiring"
                );
                return;
            }
            Err(error) => panic!("greentopo did not run: {error}"),
        };
        assert!(output.status.success(), "{output:?}");
        let rules = guidance::parse_rules_output(&String::from_utf8_lossy(&output.stdout))
            .expect("greentopo's rules");
        assert!(!rules.code_rules.is_empty());
    }

    #[test]
    fn a_declared_bin_that_does_not_exist_is_a_tool_failure() {
        let dir = greenlift_core::test_support::temp_dir("greentopo-bin");
        let verdict = resolve_with_path(&dir, Some("/nonexistent/greentopo"), &dir);
        assert!(
            matches!(verdict, GreentopoVerdict::ToolFailure { .. }),
            "{verdict:?}"
        );
    }

    /// A declared `bin` that fails to launch points at the declaration,
    /// never at PATH, which plays no part in it.
    #[test]
    fn a_declared_bin_launch_failure_names_the_declaration_not_path() {
        let dir = greenlift_core::test_support::temp_dir("greentopo-bin-hint");
        let GreentopoVerdict::ToolFailure { detail, .. } =
            resolve_with_path(&dir, Some("/nonexistent/greentopo"), &dir)
        else {
            panic!("a declared bin that does not exist is a tool failure");
        };
        assert!(
            detail.ends_with(
                "check that `/nonexistent/greentopo`, the `bin` declared under [integrations] in greenlift.toml, exists and runs"
            ),
            "{detail}"
        );
        assert!(!detail.contains("PATH"), "{detail}");
    }

    #[test]
    fn the_launch_hint_follows_where_the_program_came_from() {
        assert_eq!(
            greentopo_launch_hint("/opt/bin/greentopo", Some("/opt/bin/greentopo")),
            "check that `/opt/bin/greentopo`, the `bin` declared under [integrations] in greenlift.toml, exists and runs"
        );
        assert_eq!(
            greentopo_launch_hint("greentopo", None),
            "check that `greentopo` on PATH runs, or set `bin` under [integrations] in greenlift.toml"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_greentopo_only_path_is_not_confirmed_absent() {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("greentopo-only");
        let greentopo = dir.join("greentopo");
        std::fs::write(&greentopo, "#!/bin/sh\nexit 3\n").expect("write");
        std::fs::set_permissions(&greentopo, std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
        greenlift_core::test_support::prime_script(&greentopo);
        let verdict = resolve_with_path(&dir, None, &dir);
        // exit 3 from the fake greentopo: it was the program spawned, and
        // its absence was not confirmed.
        assert!(
            !matches!(verdict, GreentopoVerdict::NotInstalled),
            "greentopo is installed, so its absence is not confirmed: {verdict:?}"
        );
        assert_eq!(verdict, parse_greentopo_output(3, "", ""), "{verdict:?}");
    }

    /// The old `aval` binary is never spawned: with only it on PATH,
    /// greentopo is not installed.
    #[cfg(unix)]
    #[test]
    fn only_aval_on_path_is_not_installed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("aval-only-old-binary");
        let fake = dir.join("aval");
        std::fs::write(&fake, "#!/bin/sh\nexit 0\n").expect("write");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        greenlift_core::test_support::prime_script(&fake);
        assert_eq!(
            resolve_with_path(&dir, None, &dir),
            GreentopoVerdict::NotInstalled
        );
    }

    /// A broken install keeps blocking (ADR-0073): a dangling `greentopo`
    /// link is present, so its failure to start is a tool failure.
    #[cfg(unix)]
    #[test]
    fn a_dangling_greentopo_is_a_tool_failure_not_absence() {
        let dir = greenlift_core::test_support::temp_dir("greentopo-dangling");
        std::os::unix::fs::symlink(dir.join("gone"), dir.join("greentopo")).expect("link");
        let verdict = resolve_with_path(&dir, None, &dir);
        let GreentopoVerdict::ToolFailure { detail, .. } = verdict else {
            panic!("expected a tool failure, got {verdict:?}");
        };
        assert!(
            detail.ends_with(
                "check that `greentopo` on PATH runs, or set `bin` under [integrations] in greenlift.toml"
            ),
            "{detail}"
        );
    }

    #[test]
    fn a_missing_repo_dir_is_a_tool_failure_not_absence() {
        let dir = greenlift_core::test_support::temp_dir("greentopo-nodir");
        let missing = dir.join("missing");
        let verdict = resolve_with_path(&missing, None, &dir);
        let GreentopoVerdict::ToolFailure { detail, .. } = verdict else {
            panic!("expected a tool failure, got {verdict:?}");
        };
        assert!(detail.contains(&missing.display().to_string()), "{detail}");
        assert!(!detail.contains("greenlift.toml"), "{detail}");
        assert!(!detail.contains("PATH"), "{detail}");
        assert!(!detail.contains("could not be launched"), "{detail}");
    }

    #[test]
    fn a_file_repo_dir_is_a_tool_failure_naming_it() {
        let dir = greenlift_core::test_support::temp_dir("greentopo-filedir");
        let file = dir.join("not-a-dir");
        std::fs::write(&file, "").expect("write");
        let verdict = resolve_with_path(&file, None, &dir);
        let GreentopoVerdict::ToolFailure { detail, .. } = verdict else {
            panic!("expected a tool failure, got {verdict:?}");
        };
        assert!(detail.contains(&file.display().to_string()), "{detail}");
        assert!(!detail.contains("could not be launched"), "{detail}");
    }

    #[cfg(unix)]
    fn assert_permission_detail(target: &Path, path_dir: &Path) {
        let verdict = resolve_with_path(target, None, path_dir);
        let GreentopoVerdict::ToolFailure { detail, .. } = verdict else {
            panic!("expected a tool failure, got {verdict:?}");
        };
        assert!(detail.contains(&target.display().to_string()), "{detail}");
        assert!(detail.contains("permission denied"), "{detail}");
        assert!(!detail.contains("could not be launched"), "{detail}");
        assert!(!detail.contains("PATH"), "{detail}");
        assert!(!detail.contains("greenlift.toml"), "{detail}");
    }

    #[cfg(unix)]
    #[test]
    fn an_unenterable_repo_dir_is_a_permission_failure_naming_it() {
        use std::os::unix::fs::PermissionsExt;
        for mode in [0o000, 0o400] {
            let root = greenlift_core::test_support::temp_dir("greentopo-perm");
            let locked = root.join("locked");
            std::fs::create_dir(&locked).expect("mkdir");
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(mode))
                .expect("chmod");
            let can_still_enter = std::fs::metadata(locked.join(".")).is_ok();
            if !can_still_enter {
                assert_permission_detail(&locked, &root);
            }
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700))
                .expect("restore");
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_unsearchable_parent_gives_the_same_permission_detail() {
        use std::os::unix::fs::PermissionsExt;
        let root = greenlift_core::test_support::temp_dir("greentopo-perm-parent");
        let parent = root.join("parent");
        let child = parent.join("child");
        std::fs::create_dir_all(&child).expect("mkdir");
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o000)).expect("chmod");
        if std::fs::metadata(child.join(".")).is_err() {
            assert_permission_detail(&child, &root);
        }
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o700)).expect("restore");
    }

    #[cfg(unix)]
    #[test]
    fn a_greentopo_with_a_missing_interpreter_is_a_tool_failure() {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("greentopo-shebang");
        let topo = dir.join("greentopo");
        std::fs::write(&topo, "#!/nonexistent/sh\n").expect("write");
        std::fs::set_permissions(&topo, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let verdict = resolve_with_path(&dir, None, &dir);
        assert!(
            matches!(verdict, GreentopoVerdict::ToolFailure { .. }),
            "{verdict:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_non_executable_greentopo_is_a_tool_failure() {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("greentopo-noexec");
        let topo = dir.join("greentopo");
        std::fs::write(&topo, "#!/bin/sh\n").expect("write");
        std::fs::set_permissions(&topo, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        let verdict = resolve_with_path(&dir, None, &dir);
        assert!(
            matches!(verdict, GreentopoVerdict::ToolFailure { .. }),
            "{verdict:?}"
        );
    }

    #[test]
    fn a_manifest_without_unchecked_keys_still_parses_as_empty() {
        let mut manifest_json = serde_json::to_value(manifest()).expect("json");
        // Empty is skipped on write; remove defensively all the same.
        manifest_json
            .as_object_mut()
            .expect("an object")
            .remove("unchecked_keys");
        let parsed: ContextManifest = serde_json::from_value(manifest_json).expect("still parses");
        assert!(parsed.unchecked_keys.is_empty());
    }

    #[test]
    fn repo_mapping_keys_are_pulled_in_when_scope_touches() {
        let mut r = repo();
        r.architecture = ArchitectureConfig {
            mapping: vec![greenlift_policy::policy::ArchitectureMapping {
                paths: vec!["crates/amont/**".into()],
                keys: vec!["output.contract".into()],
                scope: None,
            }],
        };
        let c = contract(&[]);
        let manifest = assemble(inputs(&c, &r, &active)).expect("assembles");
        assert_eq!(
            manifest.architecture.resolved[0].0, "output.contract",
            "mapping keys are resolved when the declared scope could touch their paths"
        );
    }

    #[test]
    fn oversized_constraints_are_a_sizing_problem_never_truncated() {
        let keys: Vec<String> = (0..1500).map(|i| format!("key{i}.decision")).collect();
        let c = contract(&[]);
        let mut r = repo();
        r.architecture = ArchitectureConfig {
            mapping: vec![greenlift_policy::policy::ArchitectureMapping {
                paths: vec!["crates/amont/**".into()],
                keys,
                scope: None,
            }],
        };
        let big = |_: &str, _: Option<&str>| GreentopoVerdict::Active {
            adr: "ADR-0001".into(),
            choice: None,
            reason: None,
        };
        let err = assemble(inputs(&c, &r, &big)).unwrap_err();
        assert!(
            matches!(err, ContextError::SizingProblem { required_bytes, budget_bytes }
                if required_bytes > budget_bytes),
            "{err:?}"
        );
    }

    #[test]
    fn the_budget_is_repo_policy_and_bounds_the_whole_package() {
        let mut c = contract(&[]);
        c.objective = "x".repeat(200);
        let mut r = repo();
        // Smaller than the objective alone: the old check counted only
        // constraints, of which this task has none, and passed.
        r.context.budget_bytes = 64;
        let err = assemble(inputs(&c, &r, &active)).unwrap_err();
        assert_eq!(
            err,
            ContextError::SizingProblem {
                required_bytes: c.objective.len()
                    + c.acceptance
                        .iter()
                        .map(|criterion| criterion.statement().len())
                        .sum::<usize>()
                    + c.read_hints.iter().map(String::len).sum::<usize>(),
                budget_bytes: 64,
            },
            "the objective alone overruns the configured budget"
        );

        // The same task fits under a budget the repository raised, and
        // the manifest carries both numbers as evidence.
        r.context.budget_bytes = 4096;
        let manifest = assemble(inputs(&c, &r, &active)).expect("assembles");
        assert_eq!(manifest.budget_bytes, 4096);
        assert!(manifest.package_bytes >= c.objective.len());
        assert_eq!(
            manifest.turn_ceiling, "unavailable",
            "a receipt says which turn ceiling the harness could take"
        );
    }

    fn manifest() -> ContextManifest {
        let c = contract(&[]);
        let r = repo();
        assemble(inputs(&c, &r, &active)).expect("assembles")
    }

    #[test]
    fn the_manifest_records_that_no_sandbox_was_asked_for() {
        let manifest = manifest();
        assert_eq!(
            manifest.sandbox,
            SandboxRecord {
                requested: false,
                verified: None
            }
        );
        for channel in [
            &manifest.confinement.bash,
            &manifest.confinement.file_tools,
            &manifest.confinement.web,
            &manifest.confinement.mcp,
        ] {
            assert_eq!(channel, "session");
        }
        assert_eq!(manifest.env_protection, "session");
    }

    /// A manifest a sandboxed run stored still parses, its record as written.
    #[test]
    fn a_manifest_written_under_the_os_sandbox_still_parses() {
        let mut stored = serde_json::to_value(manifest()).expect("json");
        stored["sandbox"] = serde_json::json!({"requested": true, "verified": "probe-7f3a"});
        stored["confinement"]["bash"] = serde_json::json!("os");
        stored["env_protection"] = serde_json::json!("credentials-deny");
        let parsed: ContextManifest = serde_json::from_value(stored).expect("still parses");
        assert_eq!(
            parsed.sandbox,
            SandboxRecord {
                requested: true,
                verified: Some("probe-7f3a".into())
            }
        );
        assert_eq!(parsed.confinement.bash, "os");
        assert_eq!(parsed.env_protection, "credentials-deny");
    }

    #[test]
    fn a_manifest_written_before_the_sandbox_fields_still_parses() {
        let mut older = serde_json::to_value(manifest()).expect("json");
        let fields = older.as_object_mut().expect("an object");
        for key in ["sandbox", "confinement", "env_protection"] {
            assert!(fields.remove(key).is_some(), "{key} was serialized");
        }
        let parsed: ContextManifest = serde_json::from_value(older).expect("still parses");
        assert_eq!(parsed.sandbox, SandboxRecord::default());
        assert_eq!(parsed.confinement, Confinement::default());
        assert_eq!(parsed.env_protection, "");
    }

    /// The agent inherits the session's environment, so a new manifest names
    /// no variable and records `session`.
    #[test]
    fn a_new_manifest_names_no_worker_environment() {
        let manifest = manifest();
        assert!(manifest.worker_env.is_empty());
        assert_eq!(manifest.env_protection, "session");
    }

    /// A manifest a greenlift-launched worker stored, with the names it was
    /// given and `scrub`, still parses as written.
    #[test]
    fn a_manifest_stored_with_worker_env_names_and_scrub_still_parses() {
        let mut stored = serde_json::to_value(manifest()).expect("json");
        stored["worker_env"] = serde_json::json!(["ANTHROPIC_API_KEY", "PATH"]);
        stored["env_protection"] = serde_json::json!("scrub");
        let parsed: ContextManifest = serde_json::from_value(stored).expect("still parses");
        assert_eq!(parsed.worker_env, ["ANTHROPIC_API_KEY", "PATH"]);
        assert_eq!(parsed.env_protection, "scrub");
    }

    /// A manifest written before greentopo's rename (greenlift 0.93.0 and older)
    /// still parses. Its old names are history, read as unknown, never by
    /// alias: no greentopo version, and a gap cause it does not know.
    #[test]
    fn a_manifest_written_under_the_old_names_still_parses_as_unknown() {
        let mut stored = serde_json::to_value(manifest()).expect("json");
        let tools = stored["tool_versions"].as_object_mut().expect("tools");
        tools.remove("greentopo");
        tools.insert("aval".into(), serde_json::json!("1.12.0"));
        let guidance = stored["guidance"].as_object_mut().expect("guidance");
        guidance.remove("greentopo_version");
        guidance.insert("aval_version".into(), serde_json::json!("1.12.0"));
        guidance.insert(
            "gaps".into(),
            serde_json::json!([
                {"source": "code_rules", "cause": "aval_too_old", "detail": "old"},
                {"source": "code_rules", "cause": "greentopo_too_old", "detail": "old"},
                {"source": "code_rules", "cause": "unknown_x", "detail": "newer"},
            ]),
        );
        let parsed: ContextManifest = serde_json::from_value(stored).expect("still parses");
        assert_eq!(parsed.tool_versions.greentopo, None);
        assert_eq!(parsed.guidance.greentopo_version, None);
        let causes: Vec<_> = parsed
            .guidance
            .gaps
            .iter()
            .map(|g| g.cause.clone())
            .collect();
        assert_eq!(causes, [const { guidance::GapCause::Unknown }; 3]);
        // The catch-all covers a bare-string cause only: an unknown cause
        // that carries data still fails, and the variant writes `unknown`.
        assert!(serde_json::from_str::<guidance::GapCause>(r#"{"new_cause": 5}"#).is_err());
        assert_eq!(
            serde_json::to_string(&guidance::GapCause::Unknown).expect("json"),
            "\"unknown\""
        );
    }

    /// A new manifest writes only the new names, and the causes that carry
    /// data keep their shape beside the catch-all.
    #[test]
    fn a_new_manifest_writes_the_greentopo_names() {
        let mut written = manifest();
        written.tool_versions.greentopo = Some("3.0.0".into());
        written.guidance.greentopo_version = Some("3.0.0".into());
        written.guidance.gaps = vec![
            guidance::GuidanceGap::new(
                guidance::GuidanceSource::CodeRules,
                guidance::GapCause::StalePack,
                "old",
            ),
            guidance::GuidanceGap::new(
                guidance::GuidanceSource::CodeRules,
                guidance::GapCause::Exited(3),
                "exit",
            ),
            guidance::GuidanceGap::new(
                guidance::GuidanceSource::CodeRules,
                guidance::GapCause::OverBudget {
                    measured: 9,
                    budget: 4,
                },
                "big",
            ),
        ];
        let json = serde_json::to_value(&written).expect("json");
        assert_eq!(json["tool_versions"]["greentopo"], "3.0.0");
        assert_eq!(json["guidance"]["greentopo_version"], "3.0.0");
        let gaps = &json["guidance"]["gaps"];
        assert_eq!(gaps[0]["cause"], "stale_pack");
        assert_eq!(gaps[1]["cause"], serde_json::json!({"exited": 3}));
        assert_eq!(
            gaps[2]["cause"],
            serde_json::json!({"over_budget": {"measured": 9, "budget": 4}})
        );
        assert!(!json.to_string().contains("aval"), "{json}");
        let back: ContextManifest = serde_json::from_value(json).expect("round trip");
        assert_eq!(back.guidance.gaps, written.guidance.gaps);
    }

    /// V15: a read hint that resolves to nothing used to contribute no
    /// rows and no word about it, so the worker was pointed at a path
    /// the base revision does not have and nothing said so.
    #[test]
    fn an_unresolvable_read_hint_is_a_preflight_problem() {
        let git = greenlift_admission::workspace::FakeGit::new(|_dir, args| {
            match args.last().copied() {
                Some("src") => Ok("100644 blob abc123\tsrc/main.rs\n".to_string()),
                // `ls-tree` on a path that is not in the tree prints
                // nothing and exits 0; a git that fails is an error.
                Some("gone") => Ok(String::new()),
                _ => Err(greenlift_admission::workspace::WorkspaceError::Git(
                    "fatal: not a tree object".to_string(),
                )),
            }
        });
        let resolved = fingerprint_hints(&git, Path::new("."), "base", &["src".to_string()])
            .expect("the hint resolves");
        assert_eq!(resolved.hints.len(), 1);
        assert_eq!(resolved.files().len(), 1);
        assert_eq!(resolved.files()[0].blob, "abc123");
        assert!(resolved.truncated_hints().is_empty());

        let missing = fingerprint_hints(
            &git,
            Path::new("."),
            "base",
            &["src".to_string(), "gone".to_string(), "boom".to_string()],
        )
        .expect_err("hints that name nothing are reported");
        assert_eq!(missing.0.len(), 2, "{missing}");
        assert_eq!(missing.0[0].hint, "gone");
        assert!(missing.to_string().contains("`boom`"), "{missing}");
    }

    /// `from_candidate`: a hint naming a file only the parent created
    /// resolves in the merged tree, and the fingerprint is that tree's blob.
    #[test]
    fn a_hint_resolves_in_the_tree_it_is_given_not_the_base() {
        let git = greenlift_admission::workspace::FakeGit::new(|_dir, args| match args {
            ["ls-tree", "-r", "merged", "--", "parent_only.rs"] => {
                Ok("100644 blob parentblob\tparent_only.rs\n".to_string())
            }
            _ => Ok(String::new()),
        });
        let hints = ["parent_only.rs".to_string()];
        let merged = fingerprint_hints(&git, Path::new("."), "merged", &hints)
            .expect("the merged tree has the file");
        assert_eq!(merged.files()[0].blob, "parentblob");
        let at_base = fingerprint_hints(&git, Path::new("."), "base", &hints)
            .expect_err("the base does not have it");
        assert_eq!(at_base.0[0].hint, "parent_only.rs");
    }

    /// The cap is a flag on the hint, not a fingerprint row whose `path`
    /// is a sentence about truncation.
    #[test]
    fn a_hint_over_the_cap_is_flagged_not_faked() {
        let listing: String = (0..FINGERPRINT_CAP + 10)
            .map(|i| format!("100644 blob deadbeef{i}\tsrc/file{i}.rs\n"))
            .collect();
        let git =
            greenlift_admission::workspace::FakeGit::new(move |_dir, _args| Ok(listing.clone()));
        let resolved = fingerprint_hints(&git, Path::new("."), "base", &["src".to_string()])
            .expect("resolves");
        assert_eq!(resolved.files().len(), FINGERPRINT_CAP);
        assert_eq!(resolved.truncated_hints(), vec!["src".to_string()]);
        assert!(
            resolved
                .files()
                .iter()
                .all(|file| !file.blob.is_empty() && file.path.starts_with("src/")),
            "every row is a real file"
        );
    }
    /// A resolver with canned guidance answers.
    struct Guided {
        rules: Result<Rules, GuidanceGap>,
        relevant: Result<Relevant, GuidanceGap>,
    }

    impl DecisionResolver for Guided {
        fn resolve(&self, key: &str, scope: Option<&str>) -> GreentopoVerdict {
            active(key, scope)
        }

        fn constraint_rules(&self) -> Result<Rules, GuidanceGap> {
            self.rules.clone()
        }

        fn relevant(&self, _query: &RelevantQuery) -> Result<Relevant, GuidanceGap> {
            self.relevant.clone()
        }
    }

    fn rule(id: &str) -> RuleRef {
        RuleRef {
            id: id.into(),
            level: "constraint".into(),
            statement: format!("statement of {id}"),
        }
    }

    fn ranked(key: &str, state: &str) -> RankedKey {
        RankedKey {
            key: key.into(),
            state: guidance::RankState::from(state.to_string()),
            adr: Some("ADR-0001".into()),
            choice: (state == "active").then(|| "the choice".to_string()),
            scope: None,
        }
    }

    fn good() -> Guided {
        Guided {
            rules: Ok(Rules {
                rules: vec![rule("errors.never-swallowed"), rule("errors.typed-values")],
                ..Rules::default()
            }),
            relevant: Ok(Relevant {
                keys: vec![ranked("a.b", "active"), ranked("c.d", "undecided")],
                rules: vec![rule("effects.at-the-boundary")],
            }),
        }
    }

    fn gap(source: GuidanceSource, cause: guidance::GapCause) -> GuidanceGap {
        GuidanceGap::new(source, cause, "boom")
    }

    #[test]
    fn guidance_is_recorded_and_an_undecided_ranked_key_never_blocks() {
        let c = contract(&[]);
        let r = repo();
        let manifest = assemble(inputs(&c, &r, &good())).expect("assembles");
        let g = &manifest.guidance;
        assert_eq!(g.index, ["errors.never-swallowed", "errors.typed-values"]);
        assert_eq!(g.rules.len(), 2);
        assert_eq!(g.greentopo_version.as_deref(), Some("1.3.2"));
        assert_eq!(g.relevant_keys.len(), 2, "the undecided key is recorded");
        assert_eq!(
            g.relevant_entries(&[]).len(),
            2,
            "and left out of the prompt"
        );
        assert!(g.gaps.is_empty());
        assert!(manifest.architecture.resolved.is_empty());
    }

    fn two_rules_with_note(code_rules: Vec<guidance::CodeRule>, notes: Vec<GuidanceGap>) -> Guided {
        Guided {
            rules: Ok(Rules {
                rules: vec![rule("errors.never-swallowed"), rule("errors.typed-values")],
                code_rules,
                notes,
                ..Rules::default()
            }),
            relevant: Ok(Relevant::default()),
        }
    }

    fn assert_fallback_keeps_every_id_and_names_the_fix(cause: guidance::GapCause) {
        let note = GuidanceGap::new(
            GuidanceSource::CodeRules,
            cause,
            "code rules are not carried; upgrade greentopo or run `greentopo add`",
        );
        let resolver = two_rules_with_note(Vec::new(), vec![note]);
        let manifest = assemble(inputs(&contract(&[]), &repo(), &resolver)).expect("assembles");
        let guidance = &manifest.guidance;
        assert_eq!(
            guidance.index,
            ["errors.never-swallowed", "errors.typed-values"]
        );
        let line = guidance::gap_line(&guidance.gaps).expect("the gap is reported");
        assert!(line.contains("code rules missing"), "{line}");
        assert!(
            line.contains("upgrade greentopo") || line.contains("greentopo add"),
            "{line}"
        );
        assert!(!line.contains("index missing"), "{line}");
    }

    #[test]
    fn a_code_rule_stays_out_of_the_index_but_in_the_rules() {
        let code_rule = guidance::CodeRule {
            id: "errors.typed-values".into(),
            ..guidance::CodeRule::default()
        };
        let resolver = two_rules_with_note(vec![code_rule], Vec::new());
        let manifest = assemble(inputs(&contract(&[]), &repo(), &resolver)).expect("assembles");
        let guidance = &manifest.guidance;
        assert_eq!(guidance.index, ["errors.never-swallowed"]);
        assert_eq!(guidance.rules.len(), 2);
        assert_eq!(guidance.code_rules.len(), 1);
        assert_eq!(guidance.code_rules[0].id, "errors.typed-values");
    }

    #[test]
    fn a_stale_pack_fallback_keeps_every_id_in_the_index() {
        assert_fallback_keeps_every_id_and_names_the_fix(guidance::GapCause::StalePack);
    }

    #[test]
    fn a_binding_key_is_not_repeated_among_the_relevant_ones() {
        let c = contract(&["a.b"]);
        let r = repo();
        let manifest = assemble(inputs(&c, &r, &good())).expect("assembles");
        let keys: Vec<&str> = manifest
            .guidance
            .relevant_keys
            .iter()
            .map(|ranked| ranked.key.as_str())
            .collect();
        assert_eq!(keys, ["c.d"]);
    }

    #[test]
    fn each_guidance_failure_is_a_gap_and_the_run_continues() {
        let c = contract(&[]);
        let r = repo();
        for cause in [
            guidance::GapCause::Exited(1),
            guidance::GapCause::Exited(2),
            guidance::GapCause::NoAnswer,
        ] {
            let broken = Guided {
                rules: Err(gap(GuidanceSource::Index, cause.clone())),
                relevant: Err(gap(GuidanceSource::Relevant, cause)),
            };
            let manifest = assemble(inputs(&c, &r, &broken)).expect("never blocks");
            let sources: Vec<GuidanceSource> = manifest
                .guidance
                .gaps
                .iter()
                .map(|gap| gap.source)
                .collect();
            assert_eq!(sources, [GuidanceSource::Index, GuidanceSource::Relevant]);
            assert!(manifest.guidance.index.is_empty());
            assert!(manifest.guidance.relevant_entries(&[]).is_empty());
        }
    }

    #[test]
    fn malformed_json_from_the_spawn_layer_becomes_a_gap_too() {
        let c = contract(&[]);
        let r = repo();
        let malformed = Guided {
            rules: guidance::parse_rules_output("not json"),
            relevant: guidance::parse_relevant_output("{"),
        };
        let manifest = assemble(inputs(&c, &r, &malformed)).expect("never blocks");
        assert_eq!(manifest.guidance.gaps.len(), 2);
    }

    #[test]
    fn a_greentopo_that_will_not_launch_is_one_gap() {
        let c = contract(&[]);
        let r = repo();
        let absent = Guided {
            rules: Err(gap(GuidanceSource::Index, guidance::GapCause::NotLaunched)),
            relevant: Err(gap(GuidanceSource::Relevant, guidance::GapCause::NoAnswer)),
        };
        let manifest = assemble(inputs(&c, &r, &absent)).expect("never blocks");
        assert_eq!(manifest.guidance.gaps.len(), 1);
    }

    #[test]
    fn guidance_never_raises_a_sizing_problem() {
        let c = contract(&[]);
        let mut r = repo();
        // Smaller than the guidance, large enough for the package itself.
        let package = c.objective.len()
            + c.acceptance
                .iter()
                .map(|a| a.statement().len())
                .sum::<usize>()
            + c.read_hints.iter().map(String::len).sum::<usize>();
        r.context.budget_bytes = package;
        let huge = Guided {
            rules: Ok(Rules {
                rules: (0..400).map(|i| rule(&format!("g{i}.rule-{i}"))).collect(),
                ..Rules::default()
            }),
            relevant: Ok(Relevant::default()),
        };
        let manifest = assemble(inputs(&c, &r, &huge)).expect("guidance is not package bytes");
        assert_eq!(manifest.package_bytes, package);
    }

    #[test]
    fn over_the_guidance_budget_the_ranking_is_cut_and_the_index_stays() {
        let c = contract(&[]);
        let r = repo();
        let big = Guided {
            rules: good().rules,
            relevant: Ok(Relevant {
                keys: vec![],
                rules: vec![RuleRef {
                    statement: "x".repeat(GUIDANCE_BUDGET_BYTES),
                    ..rule("big.rule")
                }],
            }),
        };
        let manifest = assemble(inputs(&c, &r, &big)).expect("assembles");
        assert_eq!(manifest.guidance.index.len(), 2);
        assert!(manifest.guidance.relevant_rules.is_empty());
        assert_eq!(manifest.guidance.gaps[0].source, GuidanceSource::Relevant);
        assert!(
            manifest.guidance.gaps[0]
                .detail
                .contains("kept 0 of 1 by rank"),
            "{:?}",
            manifest.guidance.gaps
        );
    }

    #[test]
    fn a_manifest_written_before_guidance_still_parses() {
        let mut older = serde_json::to_value(manifest()).expect("json");
        assert!(older
            .as_object_mut()
            .expect("an object")
            .remove("guidance")
            .is_some());
        let parsed: ContextManifest = serde_json::from_value(older).expect("still parses");
        assert_eq!(parsed.guidance, Guidance::default());
    }

    fn git_in(dir: &Path, args: &[&str]) {
        greenlift_admission::workspace::SystemGit
            .run(dir, args)
            .unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    }

    /// A repository whose base commit holds `docs/design.md` with
    /// `committed`, and whose working tree then differs.
    fn repo_with_design(
        committed: &str,
    ) -> (greenlift_core::test_support::TempDir, PathBuf, String) {
        let dir = greenlift_core::test_support::temp_dir("design");
        let repo = dir.join("repo");
        std::fs::create_dir_all(repo.join("docs")).expect("mkdir");
        let no_hooks = dir.join("no-hooks");
        std::fs::create_dir_all(&no_hooks).expect("mkdir");
        git_in(&repo, &["init", "-q"]);
        git_in(
            &repo,
            &["config", "core.hooksPath", &no_hooks.to_string_lossy()],
        );
        git_in(&repo, &["config", "user.email", "greenlift@test"]);
        git_in(&repo, &["config", "user.name", "greenlift test"]);
        std::fs::write(repo.join("docs/design.md"), committed).expect("write");
        git_in(&repo, &["add", "-A"]);
        git_in(&repo, &["commit", "-q", "-m", "base"]);
        let sha = greenlift_admission::workspace::SystemGit
            .run(&repo, &["rev-parse", "HEAD"])
            .expect("sha")
            .trim()
            .to_string();
        std::fs::write(repo.join("docs/design.md"), "edited after the base\n").expect("write");
        (dir, repo, sha)
    }

    #[test]
    fn a_design_is_read_from_the_base_sha_not_the_working_tree() {
        let committed = "# design\n".to_string() + &"x".repeat(10 * 1024) + "\n";
        let (_dir, repo, sha) = repo_with_design(&committed);
        let design = read_design(
            &greenlift_admission::workspace::SystemGit,
            &repo,
            &sha,
            "docs/design.md",
        )
        .expect("reads");
        assert_eq!(design.text, committed);
    }

    #[test]
    fn a_missing_or_oversized_design_is_refused() {
        let big = "y".repeat(20 * 1024);
        let (_dir, repo, sha) = repo_with_design(&big);
        let git = greenlift_admission::workspace::SystemGit;
        assert!(matches!(
            read_design(&git, &repo, &sha, "docs/design.md"),
            Err(DesignError::TooLarge { bytes, .. }) if bytes == 20 * 1024
        ));
        assert!(matches!(
            read_design(&git, &repo, &sha, "docs/absent.md"),
            Err(DesignError::Missing { .. })
        ));
    }

    /// `dataset replay --design`: a file from disk meets the contract's
    /// limits, read whole when it fits, refused when absent or oversized.
    #[test]
    fn a_design_file_is_read_whole_and_refused_when_missing_or_oversized() {
        let dir = greenlift_core::test_support::temp_dir("design-file");
        let fits = dir.join("fits.md");
        let text = "# design\n".to_string() + &"w".repeat(10 * 1024);
        std::fs::write(&fits, &text).expect("write");
        assert_eq!(read_design_file(&fits).expect("reads").text, text);

        let big = dir.join("big.md");
        std::fs::write(&big, "v".repeat(20 * 1024)).expect("write");
        assert!(matches!(
            read_design_file(&big),
            Err(DesignError::TooLarge { bytes, .. }) if bytes == 20 * 1024
        ));
        assert!(matches!(
            read_design_file(&dir.join("absent.md")),
            Err(DesignError::FileUnreadable { .. })
        ));
    }

    #[test]
    fn a_design_goes_verbatim_in_the_package_and_is_counted_and_hashed() {
        let c = contract(&[]);
        let mut r = repo();
        r.context.budget_bytes = 64 * 1024;
        let without = assemble(inputs(&c, &r, &active)).expect("assembles");
        assert_eq!(without.design, None);
        assert_eq!(without.design_sha256, None);

        let text = "# design\n".to_string() + &"z".repeat(10 * 1024);
        let mut with = inputs(&c, &r, &active);
        with.design = Some(DesignInput {
            path: "docs/design.md".into(),
            text: text.clone(),
        });
        let manifest = assemble(with).expect("assembles");
        assert_eq!(manifest.design.as_deref(), Some(text.as_str()));
        assert_eq!(manifest.package_bytes, without.package_bytes + text.len());
        assert_eq!(
            manifest.design_sha256,
            Some(sha256_hex(text.as_bytes())),
            "the manifest records the design's sha-256"
        );
    }
}
