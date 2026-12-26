//! The amont hook inventory, gate attestation and waivers.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use greenlift_core::acceptance::{AcceptanceEntry, Evidence};
use greenlift_core::procs::Ended;

use super::{repo_command, stamps};

/// The effective check inventory from `amont list --json`
/// (envelope `amont-list-v1`). Parsed defensively: the envelope's `format`
/// field is asserted before reading, and unknown check statuses are
/// treated as gaps rather than passes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AmontInventory {
    pub checks: Vec<AmontCheck>,
    pub bypasses: Vec<String>,
    pub downgrades: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AmontCheck {
    pub id: String,
    pub stage: Option<String>,
    pub source: Option<String>,
    pub effective_severity: Option<String>,
    pub status: Option<AmontStatus>,
    pub reason: Option<String>,
}

/// What amont's inventory says about a check. Docs say
/// `ready|inert|skipped|unavailable`; code has emitted `runs` — only the
/// in-force spellings count as such, and a spelling this greenlift does not
/// know is kept verbatim and treated as a gap, the conservative direction
/// (SPEC §10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmontStatus {
    Ready,
    Runs,
    Active,
    Inert,
    Skipped,
    Unavailable,
    #[serde(untagged)]
    Unknown(String),
}

impl AmontStatus {
    pub fn parse(text: &str) -> Self {
        serde_json::from_value(serde_json::Value::String(text.to_string()))
            .unwrap_or_else(|_| Self::Unknown(text.to_string()))
    }

    /// Genuinely in force, as opposed to inert, skipped, unavailable or
    /// something this greenlift cannot vouch for.
    pub fn in_force(&self) -> bool {
        matches!(self, Self::Ready | Self::Runs | Self::Active)
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Ready => "ready",
            Self::Runs => "runs",
            Self::Active => "active",
            Self::Inert => "inert",
            Self::Skipped => "skipped",
            Self::Unavailable => "unavailable",
            Self::Unknown(text) => text,
        }
    }
}

/// Why a run has no check inventory.
///
/// Every variant is fail-closed at the gate — [`amont_gaps`] turns any of
/// them into a gap for every required check, never into a pass — but
/// *which* it was is the operator's only clue, so it is carried rather
/// than dropped (`errors.never-swallowed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryError {
    /// Nothing was asked: the amont integration is off for this run, the
    /// verification worktree was not created, or a fixture names none.
    NotAsked,
    /// `amont list` could not be started, timed out, or was cancelled.
    NotRun { detail: String },
    /// It ran and did not exit 0.
    Refused { ended: String },
    /// It exited 0 and what it printed is not an `amont-list-v1`
    /// envelope this greenlift can read.
    Unreadable { detail: String },
}

impl std::fmt::Display for InventoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAsked => write!(f, "no check inventory was asked for"),
            Self::NotRun { detail } => write!(f, "`amont list --json` did not run: {detail}"),
            Self::Refused { ended } => write!(f, "`amont list --json` {ended}"),
            Self::Unreadable { detail } => {
                write!(
                    f,
                    "`amont list --json` printed no readable inventory: {detail}"
                )
            }
        }
    }
}

impl std::error::Error for InventoryError {}

/// The listing envelopes greenlift reads: greengate 4.0's, then the one
/// greengate 3.x and amont print. The only copy; the census of greengate's
/// hard rename drops the old one.
pub(crate) const LIST_FORMATS: [&str; 2] = ["greengate-list-v1", "amont-list-v1"];

/// Read a `greengate-list-v1` or `amont-list-v1` envelope. A shape this greenlift cannot read is
/// [`InventoryError::Unreadable`] naming what was wrong with it — never
/// an empty inventory, which would read as "nothing is enforced".
pub fn parse_amont_list(stdout: &str) -> Result<AmontInventory, InventoryError> {
    let unreadable = |detail: String| InventoryError::Unreadable { detail };
    let value: serde_json::Value =
        serde_json::from_str(stdout.trim()).map_err(|e| unreadable(format!("not JSON: {e}")))?;
    match value.get("format").and_then(|f| f.as_str()) {
        Some(format) if LIST_FORMATS.contains(&format) => {}
        other => {
            return Err(unreadable(format!(
                "envelope format is {}, not `{}`",
                other.unwrap_or("absent"),
                LIST_FORMATS.join("` or `")
            )))
        }
    }
    let mut checks = Vec::new();
    let listed = value
        .get("checks")
        .and_then(|checks| checks.as_array())
        .ok_or_else(|| unreadable("no `checks` array".to_string()))?;
    for check in listed {
        let id = check
            .get("id")
            .and_then(|id| id.as_str())
            .ok_or_else(|| unreadable(format!("a check has no `id`: {check}")))?
            .to_string();
        checks.push(AmontCheck {
            id,
            stage: check
                .get("stage")
                .and_then(|s| s.as_str())
                .map(String::from),
            source: check
                .get("source")
                .and_then(|s| s.as_str())
                .map(String::from),
            effective_severity: check
                .get("effective_severity")
                .and_then(|s| s.as_str())
                .map(String::from),
            status: check
                .get("status")
                .and_then(|s| s.as_str())
                .map(AmontStatus::parse),
            reason: check
                .get("reason")
                .and_then(|s| s.as_str())
                .map(String::from),
        });
    }
    let strings = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(|v| v.as_array())
            .map(|entries| entries.iter().map(|entry| entry.to_string()).collect())
            .unwrap_or_default()
    };
    Ok(AmontInventory {
        checks,
        bypasses: strings("bypasses"),
        downgrades: strings("downgrades"),
    })
}

/// Which side of a push the inventory is asked about. An enum, not a
/// `pushed: bool` at a call site where `false` says nothing about what
/// was meant (audit V14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The checks as they stand for this working tree: what a commit
    /// here would run.
    Local,
    /// The checks a push would run.
    Pushed,
}

/// How long `amont list` may take. An inventory is a question about a
/// repository, so it is bounded and cancellable like every other probe
/// (audit V6) — generously, because it walks the repository's own
/// declarations.
pub const INVENTORY_TIMEOUT: Duration = Duration::from_secs(30);

/// The effective check inventory, as a port greenlift owns. The runner asks
/// a `HookInventory`; only `AmontCli` knows the binary's name.
pub trait HookInventory {
    /// The inventory for `dir`, or why there is none — which
    /// `amont_gaps` turns into a gap for every required check, never
    /// into a pass.
    fn list(&self, dir: &Path, stage: Stage) -> Result<AmontInventory, InventoryError>;

    /// What `amont stamps --json` says `tree` (the tree checked out at `dir`
    /// when `None`) carries a verdict for, for `gates`. The default asks
    /// nothing: only `AmontCli` spawns amont.
    fn stamps(
        &self,
        _dir: &Path,
        _tree: Option<&str>,
        _gates: &[String],
    ) -> Result<stamps::Answer, stamps::StampsError> {
        Err(stamps::StampsError::NotAsked)
    }
}

/// The `amont` binary on this machine — the one place it is spawned.
#[derive(Debug, Default)]
pub struct AmontCli {
    cancel: Option<Arc<AtomicBool>>,
}

impl AmontCli {
    pub fn new() -> Self {
        Self { cancel: None }
    }

    /// The same, stopping with the run.
    pub fn watching(cancel: Arc<AtomicBool>) -> Self {
        Self {
            cancel: Some(cancel),
        }
    }
}

impl HookInventory for AmontCli {
    fn list(&self, dir: &Path, stage: Stage) -> Result<AmontInventory, InventoryError> {
        amont_list(dir, stage, self.cancel.as_deref())
    }

    fn stamps(
        &self,
        dir: &Path,
        tree: Option<&str>,
        gates: &[String],
    ) -> Result<stamps::Answer, stamps::StampsError> {
        stamps::amont_stamps(dir, tree, gates, self.cancel.as_deref())
    }
}

/// A fixed answer, for tests and for a run whose policy has the
/// integration off. `None` is [`InventoryError::NotAsked`]: nothing was
/// asked, as opposed to something asked that would not answer.
#[derive(Debug, Default)]
pub struct FixedInventory(pub Option<AmontInventory>);

impl HookInventory for FixedInventory {
    fn list(&self, _dir: &Path, _stage: Stage) -> Result<AmontInventory, InventoryError> {
        self.0.clone().ok_or(InventoryError::NotAsked)
    }
}

/// Run `amont list --json` in a directory, bounded and cancellable. A
/// probe that could not run, would not exit 0, or answered something
/// unreadable says which it was: all three fail the gate, and an
/// operator reading the gap list needs to know what to fix.
pub fn amont_list(
    repo_dir: &Path,
    stage: Stage,
    cancel: Option<&AtomicBool>,
) -> Result<AmontInventory, InventoryError> {
    let mut command = repo_command("amont");
    command.arg("list").arg("--json").current_dir(repo_dir);
    match stage {
        Stage::Pushed => {
            command.arg("--pushed");
        }
        Stage::Local => {}
    }
    let end = greenlift_core::procs::run_with_timeout(command, INVENTORY_TIMEOUT, None, cancel)
        .map_err(|e| InventoryError::NotRun {
            detail: e.to_string(),
        })?;
    if end.ended != Ended::Exited(0) {
        return Err(InventoryError::Refused {
            ended: end.ended.describe(),
        });
    }
    parse_amont_list(&end.stdout)
}

/// Gaps among the checks the run depends on: required amont checks that
/// are inert, skipped, unavailable or of unknown status are gaps, and a
/// check the inventory does not list at all is a gap too (SPEC §10).
/// No inventory at all is a gap for every required check, naming why
/// there is none.
pub fn amont_gaps(
    inventory: Result<&AmontInventory, &InventoryError>,
    required_ids: &[String],
) -> Vec<String> {
    let inventory = match inventory {
        Ok(inventory) => inventory,
        Err(e) => {
            return required_ids
                .iter()
                .map(|id| format!("{id}: inventory unavailable ({e})"))
                .collect()
        }
    };
    let mut gaps = Vec::new();
    for required in required_ids {
        match inventory.checks.iter().find(|check| &check.id == required) {
            None => gaps.push(format!("{required}: not in effective inventory")),
            Some(check) => match &check.status {
                Some(status) if status.in_force() => {}
                Some(status) => gaps.push(format!(
                    "{required}: status `{}` — a skipped, inert, unavailable or untrusted required check is a gap, not a pass",
                    status.as_str()
                )),
                None => gaps.push(format!("{required}: no status reported")),
            },
        }
    }
    gaps
}

/// The check id a `bypasses`/`downgrades` entry names. The inventory
/// keeps entries verbatim as JSON, because amont spells a bypass as a
/// bare string and a downgrade as an object (`{"id":…,"severity":…}`),
/// and neither shape is worth guessing away at parse time. A waiver is
/// written by the user as a plain check id, so this is where the two
/// meet.
pub fn waived_id(entry: &str) -> String {
    let trimmed = entry.trim();
    match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(serde_json::Value::String(id)) => id,
        Ok(serde_json::Value::Object(fields)) => fields
            .get("id")
            .and_then(|id| id.as_str())
            .unwrap_or(trimmed)
            .to_string(),
        _ => trimmed.to_string(),
    }
}

/// Bypasses and downgrades the profile has not waived, as gaps. amont's
/// inventory declares them about ITSELF: a bypassed check did not run
/// and a downgraded one cannot fail the gate, so a candidate verified
/// under either was verified by something weaker than the policy
/// describes. SPEC §10 — "a skipped, inert, unavailable or untrusted
/// required check is a gap, not a pass" — makes that a gap unless the
/// profile names the check in `amont_waivers`, which is the "waiver
/// already in policy" the same section allows.
pub fn amont_waiver_gaps(
    inventory: Result<&AmontInventory, &InventoryError>,
    waivers: &[String],
) -> Vec<String> {
    // No inventory declares no bypass and no downgrade. The missing
    // inventory is not lost here: `amont_gaps` has already turned it
    // into a gap for every required check, with the reason.
    let Ok(inventory) = inventory else {
        return Vec::new();
    };
    let mut gaps = Vec::new();
    for (kind, entries) in [
        ("bypassed", &inventory.bypasses),
        ("downgraded", &inventory.downgrades),
    ] {
        for entry in entries {
            let id = waived_id(entry);
            if waivers.iter().any(|waiver| waiver == &id) {
                continue;
            }
            gaps.push(format!(
                "{id}: {kind} in amont's effective inventory ({entry}) and not waived by the \
                 verification profile — a check that cannot fail is not a pass"
            ));
        }
    }
    gaps
}

/// The checks a profile that names none should require: everything the
/// inventory reports as in force at blocking severity. A profile with an
/// empty `amont_checks` otherwise depends on nothing, so a bypassed or
/// inert gate would be invisible to the run that relies on it (SPEC §10:
/// "use amont's effective inventory to identify checks and gaps").
pub fn default_required_checks(inventory: &AmontInventory) -> Vec<String> {
    inventory
        .checks
        .iter()
        .filter(|check| {
            check.status.as_ref().is_some_and(AmontStatus::in_force)
                && check.effective_severity.as_deref() == Some("block")
        })
        .map(|check| check.id.clone())
        .collect()
}

/// Why amont could not say whether a gate covers this candidate's tree.
/// Distinct from amont answering "no": every variant here means greenlift
/// could not reach a documented answer at all, and turns into a gap
/// naming the cause it actually observed, never a silent pass and never
/// a crash (SPEC §10, §18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttestError {
    /// `amont attest covered` could not be started, timed out, or was
    /// cancelled — including amont being absent from this machine.
    NotRun { detail: String },
    /// It ran and did not exit 0: a usage error, such as an amont too
    /// old to have this subcommand. The documented interface's own
    /// "not covered" answer is `Ok(false)`, not this — this is greenlift
    /// failing to ask, not amont answering.
    Refused { ended: String },
}

impl std::fmt::Display for AttestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRun { detail } => write!(f, "`amont attest covered` did not run: {detail}"),
            Self::Refused { ended } => write!(f, "`amont attest covered` {ended}"),
        }
    }
}

impl std::error::Error for AttestError {}

/// Whether a valid signed attestation covers one gate on one tree, as a
/// port greenlift owns. The runner asks a `HookAttest`; only `AmontCli`
/// knows the binary's name. The gate and its attestation stay amont's to
/// own (SPEC §10, §18): this asks amont's own documented interface and
/// nothing here reads `refs/notes/greensummit`, parses an attestation
/// format, or verifies a signature.
pub trait HookAttest {
    /// Whether `gate` is covered by a valid signed attestation on the
    /// tree at `dir`, or why greenlift could not ask. amont's own interface
    /// is fail-open — it prints nothing and exits 0 on any failure, so
    /// `Ok(false)` cannot tell an absent attestation from one whose
    /// signature failed to verify; only `Err` means greenlift itself could
    /// not reach an answer.
    fn covered(&self, dir: &Path, gate: &str) -> Result<bool, AttestError>;
}

impl HookAttest for AmontCli {
    fn covered(&self, dir: &Path, gate: &str) -> Result<bool, AttestError> {
        amont_attest_covered(dir, gate, self.cancel.as_deref())
    }
}

/// A fixed set of answers, for tests. A gate this map does not mention
/// answers [`AttestError::NotRun`] — a fixture that means to grant
/// coverage says so by name, rather than a missing entry reading as
/// silently granted.
#[derive(Debug, Default)]
pub struct FixedAttest(pub BTreeMap<String, Result<bool, AttestError>>);

impl HookAttest for FixedAttest {
    fn covered(&self, _dir: &Path, gate: &str) -> Result<bool, AttestError> {
        self.0
            .get(gate)
            .cloned()
            .unwrap_or(Err(AttestError::NotRun {
                detail: format!("no fixed answer for gate `{gate}`"),
            }))
    }
}

/// How long `amont attest covered` may take. Bounded and cancellable
/// like every other probe (audit V6).
pub const ATTEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Run `amont attest covered <gate>` against the tree at `dir` — the
/// candidate's own tree, never the user's checkout, so a signed
/// attestation is asked about the exact commit being verified. This is
/// the only place greenlift spawns `amont attest`: the gate and its
/// attestation are amont's to own, so greenlift asks through this one
/// documented interface and reads nothing else — no git notes, no
/// signature verifier (SPEC §10, §18).
pub fn amont_attest_covered(
    dir: &Path,
    gate: &str,
    cancel: Option<&AtomicBool>,
) -> Result<bool, AttestError> {
    // No gate argument: `amont attest covered` PRINTS the gate names a
    // valid attestation covers and ignores anything else on its command
    // line — passing the gate and reading "did it print something" says
    // only that SOME gate is covered, so a criterion naming an uncovered
    // gate would read as covered whenever any other one was. Measured:
    // `amont attest covered zzz-not-a-gate` prints the full list and
    // exits 0. The name is matched against the list below instead.
    let mut command = repo_command("amont");
    command.arg("attest").arg("covered").current_dir(dir);
    let end = greenlift_core::procs::run_with_timeout(command, ATTEST_TIMEOUT, None, cancel)
        .map_err(|e| AttestError::NotRun {
            detail: e.to_string(),
        })?;
    if end.ended != Ended::Exited(0) {
        return Err(AttestError::Refused {
            ended: end.ended.describe(),
        });
    }
    Ok(covers_gate(&end.stdout, gate))
}

/// Whether `amont attest covered`'s output names this gate.
///
/// Pure, and tested, because it is the whole of what greenlift concludes
/// from amont: the command prints the covered gate names separated by
/// whitespace, and everything else about the attestation — that it
/// exists, that it verifies, that it is for this tree — amont already
/// decided before printing.
///
/// Matching the WHOLE name matters. `amont attest covered <gate>`
/// ignores its extra argument and prints the full list either way
/// (measured: `amont attest covered zzz-not-a-gate` prints all five
/// gates and exits 0), so asking "did it print anything" would report a
/// criterion's gate as covered whenever some OTHER gate was. A prefix
/// match would do the same for `pre-push-audit` against
/// `pre-push-audit-rust`.
///
/// Empty output means covered by nothing: amont prints nothing and exits
/// 0 on any failure, so an absent name is uncovered whatever the reason,
/// which is the safe direction for a gap.
fn covers_gate(stdout: &str, gate: &str) -> bool {
    stdout.split_whitespace().any(|covered| covered == gate)
}

/// The distinct amont gates any declared acceptance criterion names as
/// its evidence — mandatory or not, so every declared criterion can be
/// settled, not only the ones that can block acceptance.
pub fn amont_gate_names(entries: &[AcceptanceEntry]) -> Vec<String> {
    let mut gates: Vec<String> = entries
        .iter()
        .filter_map(|entry| {
            entry.evidence().and_then(|evidence| match evidence {
                Evidence::AmontGate { gate } => Some(gate.clone()),
                Evidence::Check { .. }
                | Evidence::Test { .. }
                | Evidence::LlmReview
                | Evidence::Holdout { .. }
                | Evidence::HumanSignOff => None,
            })
        })
        .collect();
    gates.sort();
    gates.dedup();
    gates
}

/// Ask amont, once per distinct gate, whether a valid signed attestation
/// covers it on the tree at `dir`.
pub fn amont_gate_coverage(
    gates: &[String],
    hooks: &dyn HookAttest,
    dir: &Path,
) -> BTreeMap<String, Result<bool, AttestError>> {
    gates
        .iter()
        .map(|gate| (gate.clone(), hooks.covered(dir, gate)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greengate_names_the_same_list_envelope() {
        let renamed = AMONT_SAMPLE.replace("amont-list-v1", "greengate-list-v1");
        assert_eq!(
            parse_amont_list(&renamed).expect("greengate-list-v1 parses"),
            parse_amont_list(AMONT_SAMPLE).expect("amont-list-v1 parses"),
        );
    }

    const AMONT_SAMPLE: &str = r#"{
        "format": "amont-list-v1",
        "stage_filter": null,
        "pushed": false,
        "checks": [
            {"id": "pre-commit-lint-shell", "stage": "pre-commit", "source": "builtin", "effective_severity": "block", "status": "runs", "reason": null, "scope_files": [], "command": "sh"},
            {"id": "declared-rubocop", "stage": "pre-commit", "source": "declared", "effective_severity": "block", "status": "inert", "reason": "untrusted declaration", "command": "rubocop"}
        ],
        "bypasses": [],
        "downgrades": [{"id": "pre-push-cargo-test", "severity": "warn"}]
    }"#;

    #[test]
    fn amont_inventory_parses_and_flags_inert_checks_as_gaps() {
        let inventory = parse_amont_list(AMONT_SAMPLE).expect("envelope parses");
        assert_eq!(inventory.checks.len(), 2);
        assert_eq!(inventory.downgrades.len(), 1);
        let gaps = amont_gaps(
            Ok(&inventory),
            &[
                "pre-commit-lint-shell".to_string(),
                "declared-rubocop".to_string(),
                "missing-check".to_string(),
            ],
        );
        assert_eq!(
            gaps.len(),
            2,
            "active check passes; inert and missing are gaps"
        );
        assert!(gaps[0].contains("inert"), "{gaps:?}");
        assert!(gaps[1].contains("not in effective inventory"), "{gaps:?}");
    }

    #[test]
    fn bypasses_and_downgrades_are_gaps_unless_the_profile_waives_them() {
        let inventory = parse_amont_list(AMONT_SAMPLE).expect("envelope parses");
        let gaps = amont_waiver_gaps(Ok(&inventory), &[]);
        assert_eq!(gaps.len(), 1, "one downgrade, no bypasses: {gaps:?}");
        assert!(
            gaps[0].starts_with("pre-push-cargo-test: downgraded"),
            "{gaps:?}"
        );
        assert!(
            amont_waiver_gaps(Ok(&inventory), &["pre-push-cargo-test".to_string()]).is_empty(),
            "an explicit policy waiver is the one thing that clears it"
        );
        // A bypass is a bare string in the envelope; its id is the
        // string, not the quoted JSON.
        let bypassed = parse_amont_list(
            r#"{"format":"amont-list-v1","checks":[],"bypasses":["pre-commit-fmt"],"downgrades":[]}"#,
        )
        .expect("parses");
        let gaps = amont_waiver_gaps(Ok(&bypassed), &[]);
        assert!(gaps[0].starts_with("pre-commit-fmt: bypassed"), "{gaps:?}");
        assert!(amont_waiver_gaps(Ok(&bypassed), &["pre-commit-fmt".to_string()]).is_empty());
        assert!(
            amont_waiver_gaps(Err(&InventoryError::NotAsked), &[]).is_empty(),
            "no inventory is the missing-inventory gap's business, not this one"
        );
    }

    #[test]
    fn a_profile_naming_no_checks_requires_the_in_force_blocking_ones() {
        let inventory = parse_amont_list(AMONT_SAMPLE).expect("envelope parses");
        assert_eq!(
            default_required_checks(&inventory),
            vec!["pre-commit-lint-shell".to_string()],
            "the inert `block` check is not required into existence; it is simply not in force"
        );
        // …and requiring it is what turns an inert check into a gap.
        assert!(
            !amont_gaps(Ok(&inventory), &default_required_checks(&inventory))
                .iter()
                .any(|gap| gap.contains("pre-commit-lint-shell"))
        );
    }

    #[test]
    fn wrong_amont_envelope_is_rejected_not_guessed() {
        assert!(parse_amont_list(r#"{"format": "something-else-v9"}"#).is_err());
        assert!(parse_amont_list("not json").is_err());
    }

    #[test]
    fn missing_inventory_means_every_required_check_is_a_gap() {
        let gaps = amont_gaps(
            Err(&InventoryError::NotRun {
                detail: "no such file or directory".to_string(),
            }),
            &["pre-push-cargo-test".to_string()],
        );
        assert_eq!(
            gaps,
            vec![
                "pre-push-cargo-test: inventory unavailable (`amont list --json` did not run: no \
                 such file or directory)"
            ],
            "and it names WHY there is no inventory, not just that there is none"
        );
    }

    /// A mandatory criterion can name an amont gate as its evidence, and
    /// The failure this test exists for: the first candidate passed the
    /// gate to `amont attest covered` and read "did it print anything"
    /// as the answer. That command ignores the argument and prints every
    /// covered gate, so a criterion naming an UNCOVERED gate read as
    /// covered whenever any other gate was — a silent pass, through the
    /// one evidence kind greenlift cannot observe for itself. Every test
    /// passed anyway, because they all stand in for amont at the
    /// `HookAttest` port and never reach the parsing.
    #[test]
    fn a_gate_is_covered_only_when_the_list_names_that_gate() {
        let printed = "pre-push-branch-protect pre-push-secrets pre-push-audit-rust\n";
        assert!(covers_gate(printed, "pre-push-secrets"));
        assert!(covers_gate(printed, "pre-push-audit-rust"));
        assert!(
            !covers_gate(printed, "pre-push-cargo-test"),
            "a gate the list does not name is not covered by the ones it does"
        );
        assert!(
            !covers_gate(printed, "pre-push-audit"),
            "a prefix of a covered gate is not that gate"
        );
        assert!(
            !covers_gate(printed, "audit-rust"),
            "a suffix of a covered gate is not that gate either"
        );
        // Nothing printed is amont's fail-open answer: covered by nothing.
        assert!(!covers_gate("", "pre-push-secrets"));
        assert!(!covers_gate("   \n  ", "pre-push-secrets"));
    }
}
