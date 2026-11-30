//! Holdout evidence (ADR-0045, SPEC §4, §10).
//!
//! A holdout is an acceptance test kept outside the candidate's repository.
//! At preflight this module checks that a holdout criterion can be settled
//! later: the declaration exists in machine.toml, names a JUnit report and a
//! clean overlay path, the overlay is free at the base revision, and the
//! store resolves to one commit. At verification it fetches the store at
//! that commit, outside every worktree. Nothing it learns is shown to a
//! worker.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::workspace::Git;
use greenlift_core::acceptance::{AcceptanceEntry, Evidence};
use greenlift_core::ids::sha256_hex;
use greenlift_policy::policy::{BlockCode, DeclSource, HoldoutDecl, HoldoutSettings};

mod confirmation;
mod discovery;
mod fingerprint;
pub use confirmation::{
    accept, attach_text, is_confirmed, listing, review, state_of, AcceptRefusal, ConfirmationState,
    FileDiff, HoldoutConfirmation, HoldoutReview, ListedHoldout, ReviewFailed, Snapshot,
    SnapshotFile,
};
pub use discovery::{discover, DeclarationInvalid, StoreView};
pub use fingerprint::{
    fingerprint, supplied_contents, SuppliedFile, SuppliedRefusal, FINGERPRINT_VERSION,
};

/// A holdout whose store resolved: everything verification needs to fetch and run it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedHoldout {
    pub name: String,
    pub repo: String,
    pub store: String,
    pub git_ref: String,
    pub sha: String,
    pub decl: HoldoutDecl,
    pub digest: String,
    /// The formula `digest` was computed with ([`DIGEST_VERSION`]). A
    /// definition frozen before versions existed reads back as
    /// [`LEGACY_DIGEST_VERSION`] and is compared with that formula.
    #[serde(default)]
    pub digest_version: u32,
    /// The [`fingerprint`] of a store-declared holdout's declaration and
    /// supplied contents, frozen at preflight; verification refuses to run
    /// contents that no longer match it. `None` for a machine.toml
    /// declaration and for a definition frozen before fingerprints existed.
    #[serde(default)]
    pub fingerprint: Option<String>,
}

/// The outcome a ledger row records for an attached holdout that was skipped
/// because its store could not be fetched; it is never a catch.
pub const SKIPPED_OUTCOME: &str = "skipped";

/// The outcome a ledger row records for an attached store holdout that was
/// not run because the person has not confirmed it (SPEC §4); counted apart
/// from other skips, and never a catch.
pub const UNCONFIRMED_OUTCOME: &str = "unconfirmed";

/// Where a run's holdout came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldoutSource {
    /// A contract criterion names it.
    Named,
    /// The machine declaration's `attach` put it on the run.
    Attached,
}

impl HoldoutSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Named => "named",
            Self::Attached => "attached",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "named" => Some(Self::Named),
            "attached" => Some(Self::Attached),
            _ => None,
        }
    }
}

/// The id of the criterion relais adds for an attached holdout.
pub fn attached_criterion_id(name: &str) -> String {
    format!("attached:{name}")
}

/// The mandatory criterion an attached holdout adds to the run.
pub fn attached_criterion(name: &str) -> AcceptanceEntry {
    AcceptanceEntry::Declared(greenlift_core::acceptance::DeclaredCriterion {
        statement: format!("holdout {name} passes (attached by the machine declaration)"),
        id: Some(attached_criterion_id(name)),
        mandatory: true,
        evidence: Evidence::Holdout {
            name: name.to_string(),
        },
    })
}

/// A holdout the machine declaration attaches to a run, with the rule
/// that matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub rule: String,
    /// The routing type and declared path that matched; none for a holdout
    /// carried over from a predecessor, which is not matched again.
    pub matched: Option<AttachMatch>,
}

/// What an `attach` declaration matched on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachMatch {
    pub task_type: String,
    pub path: String,
}

/// Whether `decl` attaches to a run of this routing type and contract: the
/// type is listed (none never matches) and the write scope could touch one
/// of the declared paths. The matching rule, as a sentence, when it does.
pub fn attach_rule(
    decl: &HoldoutDecl,
    task_type: Option<greenlift_core::contract::TaskType>,
    contract: &greenlift_core::contract::TaskContract,
) -> Option<(String, AttachMatch)> {
    let attach = decl.attach.as_ref()?;
    let task_type =
        task_type.filter(|kind| *kind != greenlift_core::contract::TaskType::Unclassified)?;
    if !attach.task_types.contains(&task_type) {
        return None;
    }
    let path = attach
        .paths
        .iter()
        .find(|path| greenlift_core::contract::scope::write_scope_could_touch(contract, path))?;
    Some((
        format!(
            "task type {} listed, write scope could touch {path}",
            task_type.as_str()
        ),
        AttachMatch {
            task_type: task_type.as_str().to_string(),
            path: path.to_string(),
        },
    ))
}

/// The holdouts declared for `repo` that attach to this run, in name order:
/// those whose `attach` matches and that no mandatory criterion of the
/// contract names (an optional one does not suppress attachment).
pub fn attachments(
    settings: &HoldoutSettings,
    repo: &str,
    contract: &greenlift_core::contract::TaskContract,
    task_type: Option<greenlift_core::contract::TaskType>,
) -> Vec<Attachment> {
    let named_mandatory: Vec<&str> = contract
        .acceptance
        .iter()
        .filter(|entry| entry.mandatory())
        .filter_map(|entry| match entry.evidence() {
            Some(Evidence::Holdout { name }) => Some(name.as_str()),
            Some(
                Evidence::Check { .. }
                | Evidence::Test { .. }
                | Evidence::LlmReview
                | Evidence::HumanSignOff
                | Evidence::AmontGate { .. },
            )
            | None => None,
        })
        .collect();
    settings
        .declared_names(repo)
        .into_iter()
        .filter(|name| !named_mandatory.contains(&name.as_str()))
        .filter_map(|name| {
            let decl = settings.declaration(repo, &name)?;
            let (rule, matched) = attach_rule(decl, task_type, contract)?;
            Some(Attachment {
                name,
                rule,
                matched: Some(matched),
            })
        })
        .collect()
}

/// The refusal for a contract criterion whose id is one relais would give
/// an attached holdout's criterion.
pub fn attachment_collision(
    contract: &greenlift_core::contract::TaskContract,
    attached: &[Attachment],
) -> Option<HoldoutBlock> {
    attached.iter().find_map(|attachment| {
        let id = attached_criterion_id(&attachment.name);
        let existing = contract.acceptance.iter().find(|entry| entry.id() == id)?;
        Some(HoldoutBlock {
            code: BlockCode::HoldoutCriterionCollision,
            detail: format!(
                "the contract's criterion `{id}` (\"{}\") has the id of the criterion relais \
                 would attach for holdout `{}` (\"{}\"); rename the contract's criterion",
                existing.statement(),
                attachment.name,
                attached_criterion(&attachment.name).statement()
            ),
        })
    })
}

/// What the context manifest keeps of a resolved holdout: no store URL,
/// path or overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldoutRecord {
    pub name: String,
    pub sha: String,
    pub digest: String,
}

impl ResolvedHoldout {
    pub fn record(&self) -> HoldoutRecord {
        HoldoutRecord {
            name: self.name.clone(),
            sha: self.sha.clone(),
            digest: self.digest.clone(),
        }
    }
}

/// Why a holdout criterion is refused at preflight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldoutRefusal {
    Unknown {
        declared: Vec<String>,
    },
    NoJunit,
    BadOverlayPath(String),
    OverlayExists {
        overlay: String,
        base_sha: String,
    },
    BaseUnreadable {
        base_sha: String,
        cause: String,
    },
    Unreadable {
        store: String,
        git_ref: String,
        stderr_last_line: String,
    },
}

impl HoldoutRefusal {
    pub fn code(&self) -> BlockCode {
        match self {
            Self::Unknown { .. } => BlockCode::HoldoutUnknown,
            Self::NoJunit => BlockCode::HoldoutNoJunit,
            Self::BadOverlayPath(_) => BlockCode::HoldoutBadOverlay,
            Self::OverlayExists { .. } => BlockCode::HoldoutOverlayExists,
            Self::BaseUnreadable { .. } => BlockCode::BaseUnresolvable,
            Self::Unreadable { .. } => BlockCode::HoldoutUnreadable,
        }
    }

    fn describe(&self, name: &str, machine_toml: &str) -> String {
        match self {
            Self::Unknown { declared } => format!(
                "holdout `{name}` is not declared in {machine_toml} [holdouts] for this \
                 repository (declared: {})",
                if declared.is_empty() {
                    "none".to_string()
                } else {
                    declared.join(", ")
                }
            ),
            Self::NoJunit => format!(
                "holdout `{name}` declares no `command.junit`: a holdout settles only through a \
                 parsed JUnit report"
            ),
            Self::BadOverlayPath(path) => format!(
                "holdout `{name}` overlay `{path}` is not a clean repo-relative path (no leading \
                 `/`, no `.` or `..` segment)"
            ),
            Self::OverlayExists { overlay, base_sha } => format!(
                "holdout `{name}` overlay `{overlay}` already exists at base {base_sha}: a \
                 holdout never replaces a file the repository has"
            ),
            Self::BaseUnreadable { base_sha, cause } => format!(
                "holdout `{name}`: base {base_sha} could not be searched for the overlay: {cause}"
            ),
            Self::Unreadable {
                store,
                git_ref,
                stderr_last_line,
            } => format!(
                "holdout `{name}` store `{store}` does not resolve `{git_ref}`: \
                 {stderr_last_line}; retry with `GIT_TERMINAL_PROMPT=0 git ls-remote {store} \
                 {git_ref}`"
            ),
        }
    }
}

/// A refusal of one holdout criterion, with the sentence that names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldoutBlock {
    pub code: BlockCode,
    pub detail: String,
}

/// The distinct holdout names the criteria declare.
pub fn holdout_names(entries: &[AcceptanceEntry]) -> Vec<String> {
    let mut names: Vec<String> = entries
        .iter()
        .filter_map(|entry| match entry.evidence() {
            Some(Evidence::Holdout { name }) => Some(name.clone()),
            Some(
                Evidence::Check { .. }
                | Evidence::Test { .. }
                | Evidence::LlmReview
                | Evidence::HumanSignOff
                | Evidence::AmontGate { .. },
            )
            | None => None,
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The holdout whose overlay a candidate wrote, with the overlay path: a
/// changed path equal to a resolved holdout's overlay, or under it when the
/// overlay is a directory. The overlay is the holdout's, never a worker's.
pub fn overlay_collision<'h>(
    resolved: &'h [ResolvedHoldout],
    changed: &[String],
) -> Option<(&'h ResolvedHoldout, &'h str)> {
    resolved.iter().find_map(|holdout| {
        let overlay = holdout.decl.overlay.trim_end_matches('/');
        changed
            .iter()
            .any(|path| {
                path == overlay
                    || path
                        .strip_prefix(overlay)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .then_some((holdout, overlay))
    })
}

/// The declared `inputs` globs of every resolved holdout.
pub fn protected_inputs(resolved: &[ResolvedHoldout]) -> Vec<String> {
    resolved
        .iter()
        .flat_map(|holdout| holdout.decl.inputs.iter().cloned())
        .collect()
}

/// Where a holdout's declaration and store are looked up.
#[derive(Clone, Copy)]
pub struct Lookup<'a> {
    pub settings: &'a HoldoutSettings,
    pub repo: &'a str,
    pub git: &'a dyn Git,
    pub repo_dir: &'a Path,
    pub base_sha: &'a str,
    pub machine_toml: &'a str,
    /// What the preflight's one `ls_remote` answered, when it made one: every
    /// holdout of the run is frozen at that commit. `None` asks the store
    /// again for each holdout.
    pub store_head: Option<&'a Result<String, String>>,
}

/// A holdout whose current declaration resolves to another digest than the
/// definition a predecessor froze.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionChange {
    pub name: String,
    pub frozen_digest: String,
    /// `None` when machine.toml no longer declares the frozen name.
    pub current_digest: Option<String>,
}

/// The holdouts a run is judged by, and which frozen definitions today's
/// machine.toml and store would no longer give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    pub holdouts: Vec<ResolvedHoldout>,
    pub changes: Vec<DefinitionChange>,
}

/// Resolve every holdout criterion, stopping at the first refusal.
pub fn resolve_all(
    entries: &[AcceptanceEntry],
    settings: &HoldoutSettings,
    repo: &str,
    git: &dyn Git,
    repo_dir: &Path,
    base_sha: &str,
    machine_toml: &str,
) -> Result<Vec<ResolvedHoldout>, HoldoutBlock> {
    let lookup = Lookup {
        settings,
        repo,
        git,
        repo_dir,
        base_sha,
        machine_toml,
        store_head: None,
    };
    resolve_inheriting(entries, &lookup, &[]).map(|resolution| resolution.holdouts)
}

/// Resolve every holdout criterion for a successor: a name the
/// predecessor froze keeps that definition as is, and the store is not
/// contacted for it. The current machine.toml declaration and store URL are
/// read only to report a change: their digest, computed with the frozen
/// commit, differs from the frozen digest, or the name is no longer declared.
/// A moved ref alone is not a change, and the declaration never judges. Any
/// other name resolves as [`resolve_all`] does, stopping at the first
/// refusal.
pub fn resolve_inheriting(
    entries: &[AcceptanceEntry],
    lookup: &Lookup<'_>,
    frozen: &[ResolvedHoldout],
) -> Result<Resolution, HoldoutBlock> {
    let Lookup {
        settings,
        repo,
        git,
        repo_dir,
        base_sha,
        machine_toml,
        store_head,
    } = *lookup;
    let names = holdout_names(entries);
    let fresh: Vec<&String> = names
        .iter()
        .filter(|name| !frozen.iter().any(|held| &held.name == *name))
        .collect();
    if repo.is_empty() && !fresh.is_empty() {
        return Err(HoldoutBlock {
            code: BlockCode::HoldoutUnknown,
            detail: format!(
                "the repository name could not be determined, so the holdout{} {} cannot be \
                 looked up in {machine_toml} [holdouts]",
                if fresh.len() == 1 { "" } else { "s" },
                fresh
                    .iter()
                    .map(|name| format!("`{name}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
    }
    let mut holdouts = Vec::with_capacity(names.len());
    let mut changes = Vec::new();
    for name in &names {
        match frozen.iter().find(|held| &held.name == name) {
            Some(held) => {
                let current_digest = settings.declaration(repo, name).map(|decl| {
                    let store = settings.store.clone().unwrap_or_default();
                    digest_with(
                        held.digest_version,
                        repo,
                        name,
                        &store,
                        &held.sha,
                        decl,
                        settings.source_of(repo, name),
                    )
                });
                if current_digest.as_deref() != Some(held.digest.as_str()) {
                    changes.push(DefinitionChange {
                        name: name.clone(),
                        frozen_digest: held.digest.clone(),
                        current_digest,
                    });
                }
                holdouts.push(held.clone());
            }
            None => holdouts.push(
                resolve_at(settings, repo, name, git, repo_dir, base_sha, store_head).map_err(
                    |refusal| HoldoutBlock {
                        code: refusal.code(),
                        detail: refusal.describe(name, machine_toml),
                    },
                )?,
            ),
        }
    }
    Ok(Resolution { holdouts, changes })
}

/// An attached holdout whose store was unreachable when the run resolved it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedAttachment {
    pub name: String,
    pub detail: String,
}

/// The holdouts a run is judged by, with the attached ones whose store was
/// unreachable set apart: they are skipped, never refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedResolution {
    pub resolution: Resolution,
    pub skipped: Vec<SkippedAttachment>,
}

/// Resolve the contract's named holdouts as [`resolve_inheriting`] does, then
/// each attached name on its own: an attached holdout whose store is
/// unreachable ([`BlockCode::HoldoutUnreadable`]) is skipped, any other
/// refusal of it, and every refusal of a named one, stops the run.
pub fn resolve_with_attachments(
    entries: &[AcceptanceEntry],
    attached_names: &[String],
    lookup: &Lookup<'_>,
    frozen: &[ResolvedHoldout],
) -> Result<AttachedResolution, HoldoutBlock> {
    let mut resolution = resolve_inheriting(entries, lookup, frozen)?;
    let mut skipped = Vec::new();
    for name in attached_names {
        let single = [attached_criterion(name)];
        match resolve_inheriting(&single, lookup, frozen) {
            Ok(one) => {
                resolution
                    .holdouts
                    .retain(|named| !one.holdouts.iter().any(|held| held.name == named.name));
                resolution.holdouts.extend(one.holdouts);
                resolution
                    .changes
                    .retain(|named| !one.changes.iter().any(|moved| moved.name == named.name));
                resolution.changes.extend(one.changes);
            }
            Err(block) if block.code == BlockCode::HoldoutUnreadable => {
                skipped.push(SkippedAttachment {
                    name: name.clone(),
                    detail: block.detail,
                });
            }
            Err(block) => return Err(block),
        }
    }
    Ok(AttachedResolution {
        resolution,
        skipped,
    })
}

/// Resolve one holdout. The order of the checks is the order of the
/// refusals in SPEC §4.
pub fn resolve(
    settings: &HoldoutSettings,
    repo: &str,
    name: &str,
    git: &dyn Git,
    repo_dir: &Path,
    base_sha: &str,
) -> Result<ResolvedHoldout, HoldoutRefusal> {
    resolve_at(settings, repo, name, git, repo_dir, base_sha, None)
}

/// [`resolve`] with the store's commit already asked for: `store_head` is
/// the answer of the preflight's one `ls_remote`, or `None` to ask here.
pub fn resolve_at(
    settings: &HoldoutSettings,
    repo: &str,
    name: &str,
    git: &dyn Git,
    repo_dir: &Path,
    base_sha: &str,
    store_head: Option<&Result<String, String>>,
) -> Result<ResolvedHoldout, HoldoutRefusal> {
    let Some(decl) = settings.declaration(repo, name) else {
        // A store that could not be read declares nothing here, which is not
        // the same as declaring no such holdout.
        if let (Some(Err(cause)), Some(store)) = (store_head, settings.store.as_deref()) {
            if !store.is_empty() {
                return Err(HoldoutRefusal::Unreadable {
                    store: store.to_string(),
                    git_ref: settings.git_ref.clone(),
                    stderr_last_line: cause.clone(),
                });
            }
        }
        return Err(HoldoutRefusal::Unknown {
            declared: settings.declared_names(repo),
        });
    };
    if decl.command.junit.is_none() {
        return Err(HoldoutRefusal::NoJunit);
    }
    if !clean_relative(&decl.overlay) {
        return Err(HoldoutRefusal::BadOverlayPath(decl.overlay.clone()));
    }
    match git.run(
        repo_dir,
        &["ls-tree", "--name-only", base_sha, "--", &decl.overlay],
    ) {
        Ok(listing) if !listing.trim().is_empty() => {
            return Err(HoldoutRefusal::OverlayExists {
                overlay: decl.overlay.clone(),
                base_sha: base_sha.to_string(),
            })
        }
        Ok(_) => {}
        Err(cause) => {
            return Err(HoldoutRefusal::BaseUnreadable {
                base_sha: base_sha.to_string(),
                cause: cause.to_string(),
            })
        }
    }
    let store = settings.store.clone().unwrap_or_default();
    let unreadable = |stderr_last_line: String| HoldoutRefusal::Unreadable {
        store: store.clone(),
        git_ref: settings.git_ref.clone(),
        stderr_last_line,
    };
    if store.is_empty() {
        return Err(unreadable("no `store` is set in [holdouts]".to_string()));
    }
    let sha = match store_head {
        Some(answer) => answer.clone(),
        None => ls_remote(&store, &settings.git_ref, settings.discovery_bound),
    }
    .map_err(unreadable)?;
    let digest = digest_of(
        repo,
        name,
        &store,
        &sha,
        decl,
        settings.source_of(repo, name),
    );
    Ok(ResolvedHoldout {
        name: name.to_string(),
        repo: repo.to_string(),
        store,
        git_ref: settings.git_ref.clone(),
        sha,
        decl: decl.clone(),
        digest,
        digest_version: DIGEST_VERSION,
        fingerprint: None,
    })
}

/// Refuse a fetched tree whose supplied contents are not the ones frozen at
/// preflight, before any command starts. A holdout frozen without a
/// fingerprint is not checked.
pub fn verify_supplied(resolved: &ResolvedHoldout, source: &Path) -> Result<(), Unfetchable> {
    let Some(frozen) = &resolved.fingerprint else {
        return Ok(());
    };
    let refuse = |detail: String| Unfetchable {
        store: resolved.store.clone(),
        sha: resolved.sha.clone(),
        detail,
    };
    match fingerprint(&resolved.decl, source) {
        Ok(now) if now == *frozen => Ok(()),
        Ok(_) => Err(refuse(
            "its supplied contents differ from those frozen at preflight".to_string(),
        )),
        Err(refused) => Err(refuse(format!(
            "its supplied contents were refused: {refused}"
        ))),
    }
}

/// A path as the holdout command receives it. On Unix the string is kept
/// as is (a backslash is an ordinary filename character). On Windows a
/// verbatim `\\?\` prefix is stripped (`\\?\UNC\` becomes `\\`) and
/// separators become `/`, which both Git-for-Windows `sh` and Win32 open.
fn render_config_path(path: &str, style: PathStyle) -> String {
    match style {
        PathStyle::Unix => path.to_string(),
        PathStyle::Windows => {
            let stripped = match path.strip_prefix(r"\\?\UNC\") {
                Some(rest) => format!(r"\\{rest}"),
                None => path.strip_prefix(r"\\?\").unwrap_or(path).to_string(),
            };
            stripped.replace('\\', "/")
        }
    }
}

/// The path conventions a config path is rendered for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathStyle {
    Unix,
    Windows,
}

impl PathStyle {
    const NATIVE: PathStyle = if cfg!(windows) {
        PathStyle::Windows
    } else {
        PathStyle::Unix
    };
}

/// The holdout command's argv with `{config}` replaced by the absolute
/// path of the store's config file. `None` when the argv names `{config}`
/// and the declaration has no usable config, or the config is not a clean
/// store-relative path.
pub fn substitute_config(
    argv: &[String],
    config: Option<&str>,
    source: &Path,
) -> Option<Vec<String>> {
    const PLACEHOLDER: &str = "{config}";
    match config {
        None if argv.iter().any(|arg| arg.contains(PLACEHOLDER)) => None,
        None => Some(argv.to_vec()),
        Some(relative) if !clean_relative(relative) => None,
        Some(relative) => {
            let joined = source.join(relative);
            let absolute = render_config_path(&joined.to_string_lossy(), PathStyle::NATIVE);
            Some(
                argv.iter()
                    .map(|arg| arg.replace(PLACEHOLDER, &absolute))
                    .collect(),
            )
        }
    }
}

/// Copy a holdout (a file or a directory of the fetched store) to `dest`,
/// creating parent directories. A store's `.git` is never copied.
pub fn copy_into(source: &Path, dest: &Path) -> std::io::Result<()> {
    if source.is_dir() {
        std::fs::create_dir_all(dest)?;
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            if entry.file_name() == ".git" {
                continue;
            }
            copy_into(&entry.path(), &dest.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(source, dest).map(|_| ())
    }
}

/// Whether `path` is a clean relative path: no leading `/`, no empty, `.`
/// or `..` segment.
pub fn clean_relative(path: &str) -> bool {
    !path.trim().is_empty()
        && !path.starts_with('/')
        && !Path::new(path).is_absolute()
        && !path
            .split(['/', '\\'])
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
}

/// The digest formula of definitions frozen before versions existed: the
/// declaration's script, overlay, argv, junit and config, and nothing else.
pub const LEGACY_DIGEST_VERSION: u32 = 0;

/// The current digest formula: the legacy fields plus the declaration's
/// source, its effective `timeout_seconds`, `inputs` and `attach`.
pub const DIGEST_VERSION: u32 = 1;

/// The digest of a declaration under the current formula.
pub(crate) fn digest_of(
    repo: &str,
    name: &str,
    store: &str,
    sha: &str,
    decl: &HoldoutDecl,
    source: DeclSource,
) -> String {
    digest_with(DIGEST_VERSION, repo, name, store, sha, decl, source)
}

/// The digest under the formula `version` names. A version this relais does
/// not know is computed as the current one.
pub(crate) fn digest_with(
    version: u32,
    repo: &str,
    name: &str,
    store: &str,
    sha: &str,
    decl: &HoldoutDecl,
    source: DeclSource,
) -> String {
    let mut canonical = serde_json::json!({
        "repo": repo,
        "name": name,
        "store": store,
        "sha": sha,
        "path": decl.path,
        "overlay": decl.overlay,
        "argv": decl.command.argv,
        "junit": decl.command.junit,
        "config": decl.config,
    });
    if version != LEGACY_DIGEST_VERSION {
        if let Some(fields) = canonical.as_object_mut() {
            fields.insert("digest_version".into(), version.into());
            fields.insert("source".into(), source.as_str().into());
            fields.insert(
                "timeout_seconds".into(),
                decl.command.timeout_seconds.into(),
            );
            fields.insert("inputs".into(), serde_json::json!(decl.inputs));
            fields.insert("attach".into(), serde_json::json!(decl.attach));
        }
    }
    sha256_hex(canonical.to_string().as_bytes())
}

/// `git ls-remote <store> <ref>` that cannot prompt and cannot hang: no
/// terminal prompt, ssh in batch mode, stdin from /dev/null, bounded by
/// [`LS_REMOTE_TIMEOUT`]. The one sha the ref names, or the reason it
/// could not be had.
fn ls_remote(store: &str, git_ref: &str, bound: Duration) -> Result<String, String> {
    #[cfg(test)]
    tests::fetch_count::record_ask(store);
    let mut command = unattended_git(Path::new("."));
    command.args(["ls-remote", store, git_ref]);
    let output = greenlift_core::procs::run_with_timeout(command, bound, None, None)
        .map_err(|e| format!("git ls-remote could not be run: {e}"))?;
    match output.ended {
        greenlift_core::procs::Ended::Exited(0) => {}
        greenlift_core::procs::Ended::Exited(_) | greenlift_core::procs::Ended::Signalled => {
            return Err(last_line(&output.stderr, "git ls-remote failed"))
        }
        greenlift_core::procs::Ended::TimedOut | greenlift_core::procs::Ended::Cancelled => {
            return Err(format!(
                "git ls-remote did not answer within {} s",
                bound.as_secs()
            ))
        }
    }
    let stdout = output.stdout;
    let mut shas: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.ends_with("^{}"))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    shas.sort_unstable();
    shas.dedup();
    match shas.as_slice() {
        [only] => Ok((*only).to_string()),
        [] => Err(format!("`{git_ref}` names no ref in the store")),
        many => Err(format!(
            "`{git_ref}` names {} different commits",
            many.len()
        )),
    }
}

/// A `git` command that cannot prompt: no terminal prompt, ssh in batch
/// mode. [`greenlift_core::procs::run_with_timeout`] gives it stdin from /dev/null.
fn unattended_git(dir: &Path) -> Command {
    let mut command = greenlift_core::git::git_command(dir);
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    command
}

/// A store that could not be fetched at the recorded commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unfetchable {
    pub store: String,
    pub sha: String,
    pub detail: String,
}

impl std::fmt::Display for Unfetchable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "holdout store `{}` could not be fetched at {}: {}",
            self.store, self.sha, self.detail
        )
    }
}

/// How long each git call of a fetch may take, before the run's budgets
/// narrow it.
const FETCH_STEP_TIMEOUT: Duration = Duration::from_secs(60);

/// The bound of one fetch step: its own 60 s, or what is left of the run's
/// work and total budgets, whichever is smaller.
pub fn fetch_step_bound(budget_left: Duration) -> Duration {
    FETCH_STEP_TIMEOUT.min(budget_left)
}

/// Fetch the store at the recorded commit into `<dest_root>/src/<sha>/`,
/// outside every worktree, and return that directory. An existing
/// directory is reused. The tree is built beside its final name and
/// renamed into place once complete, so a half-fetched tree is never
/// taken for a whole one. Any failure, or a commit that is not the
/// recorded one, is [`Unfetchable`]. `budget_left` is asked before each git
/// call, which is bounded by [`fetch_step_bound`] of the answer.
pub fn fetch(
    resolved: &ResolvedHoldout,
    dest_root: &Path,
    budget_left: &dyn Fn() -> Duration,
) -> Result<PathBuf, Unfetchable> {
    let unfetchable = |detail: String| Unfetchable {
        store: resolved.store.clone(),
        sha: resolved.sha.clone(),
        detail,
    };
    let src = dest_root.join("src");
    fetch_tree(
        &resolved.store,
        &resolved.git_ref,
        &resolved.sha,
        &src.join(&resolved.sha),
        &src.join(format!("{}.partial", resolved.sha)),
        budget_left,
    )
    .map_err(unfetchable)
}

/// The shallow fetch of `store` at `sha` into `target`, built in `partial`
/// and renamed into place once complete. An existing `target` is reused, and
/// so is one that appears while this fetch runs (another process won the
/// rename): `partial` is then removed and `target` is the answer.
fn fetch_tree(
    store: &str,
    git_ref: &str,
    sha: &str,
    target: &Path,
    partial: &Path,
    budget_left: &dyn Fn() -> Duration,
) -> Result<PathBuf, String> {
    if target.is_dir() {
        return Ok(target.to_path_buf());
    }
    match std::fs::remove_dir_all(partial) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    if let Some(parent) = partial.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(partial).map_err(|e| e.to_string())?;
    #[cfg(test)]
    tests::fetch_count::record(target);
    let built = build_tree(store, git_ref, sha, partial, budget_left);
    if let Err(detail) = built {
        let _ = std::fs::remove_dir_all(partial); // the failure reported is the fetch's, not the cleanup's
        return Err(detail);
    }
    match std::fs::rename(partial, target) {
        Ok(()) => Ok(target.to_path_buf()),
        Err(_) if target.is_dir() => {
            // Another process renamed first: a cache hit, and this copy is spare.
            let _ = std::fs::remove_dir_all(partial); // the spare copy is only disk, the hit stands
            Ok(target.to_path_buf())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// `git init`, a depth-1 fetch of `sha` and a checkout of it, inside `partial`.
fn build_tree(
    store: &str,
    git_ref: &str,
    sha: &str,
    partial: &Path,
    budget_left: &dyn Fn() -> Duration,
) -> Result<(), String> {
    let git = |args: &[&str]| -> Result<String, String> {
        let bound = fetch_step_bound(budget_left());
        if bound.is_zero() {
            return Err("the run's time budget is spent".to_string());
        }
        let mut command = unattended_git(partial);
        command.args(args);
        let output = greenlift_core::procs::run_with_timeout(command, bound, None, None)
            .map_err(|e| format!("git could not be run: {e}"))?;
        match output.ended {
            greenlift_core::procs::Ended::Exited(0) => Ok(output.stdout),
            greenlift_core::procs::Ended::Exited(_) | greenlift_core::procs::Ended::Signalled => {
                Err(last_line(&output.stderr, "git failed"))
            }
            greenlift_core::procs::Ended::TimedOut | greenlift_core::procs::Ended::Cancelled => {
                Err(format!("git did not answer within {} s", bound.as_secs()))
            }
        }
    };
    git(&["init", "-q"])?;
    // A server may refuse to serve an unadvertised commit: fall back to
    // the ref and require that it still names the recorded commit.
    if git(&["fetch", "-q", "--depth", "1", store, sha]).is_err() {
        git(&["fetch", "-q", "--depth", "1", store, git_ref])?;
        let fetched = git(&["rev-parse", "FETCH_HEAD"])?;
        if fetched.trim() != sha {
            return Err(format!(
                "`{git_ref}` now names {}, not the recorded commit",
                fetched.trim()
            ));
        }
    }
    git(&["checkout", "-q", "--detach", sha])?;
    Ok(())
}

/// Remove `<root>/<run>/` for every run `has_ended` says is over, so a run
/// that died before its own cleanup leaves nothing behind. A directory of a
/// run still alive, or not on record, is kept by an answer of `Ok(false)`.
/// Only a missing root is silent: every other read, entry or ledger error is
/// printed on stderr and the directory is kept.
pub fn sweep_ended(root: &Path, has_ended: &dyn Fn(&str) -> Result<bool, String>) {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            eprintln!(
                "relais: the holdout directory {} could not be read: {e}",
                root.display()
            );
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                eprintln!(
                    "relais: an entry of the holdout directory {} could not be read: {e}",
                    root.display()
                );
                continue;
            }
        };
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        match has_ended(&name) {
            Ok(false) => {}
            Ok(true) => {
                if let Err(e) = std::fs::remove_dir_all(entry.path()) {
                    eprintln!(
                        "relais: the holdout directory {} could not be removed: {e}",
                        entry.path().display()
                    );
                }
            }
            Err(e) => eprintln!(
                "relais: the run {name} could not be looked up, its holdout directory is kept: {e}"
            ),
        }
    }
}

fn last_line(text: &str, fallback: &str) -> String {
    text.lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(fallback)
        .trim()
        .to_string()
}

/// The machine.toml a person edits to declare a holdout, for a refusal's detail.
pub fn machine_toml_label() -> String {
    greenlift_core::paths::machine_settings_path()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "machine.toml".to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// How many times a tree was really fetched, per target, and how many times
    /// a store was asked for its commit, so a test can tell a cache hit from a
    /// fetch and count the questions a preflight puts to the store.
    pub(crate) mod fetch_count {
        use std::collections::HashMap;
        use std::path::{Path, PathBuf};
        use std::sync::{Mutex, OnceLock};

        fn counts() -> &'static Mutex<HashMap<PathBuf, usize>> {
            static COUNTS: OnceLock<Mutex<HashMap<PathBuf, usize>>> = OnceLock::new();
            COUNTS.get_or_init(Mutex::default)
        }

        fn asked() -> &'static Mutex<HashMap<String, usize>> {
            static ASKED: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
            ASKED.get_or_init(Mutex::default)
        }

        pub(crate) fn record_ask(store: &str) {
            *asked()
                .lock()
                .expect("ls-remote counts")
                .entry(store.to_string())
                .or_default() += 1;
        }

        /// `ls-remote` calls made against `store` so far.
        pub(crate) fn asks_of(store: &str) -> usize {
            asked()
                .lock()
                .expect("ls-remote counts")
                .get(store)
                .copied()
                .unwrap_or(0)
        }

        pub(crate) fn record(target: &Path) {
            *counts()
                .lock()
                .expect("fetch counts")
                .entry(target.to_path_buf())
                .or_default() += 1;
        }

        /// Fetches made into `target` so far.
        pub(crate) fn of(target: &Path) -> usize {
            counts()
                .lock()
                .expect("fetch counts")
                .get(target)
                .copied()
                .unwrap_or(0)
        }
    }
    use greenlift_policy::policy::CommandSpec;

    #[test]
    fn a_fetch_step_is_bounded_by_the_smaller_of_sixty_seconds_and_the_budget_left() {
        let seconds = Duration::from_secs;
        for (left, bound) in [(0, 0), (5, 5), (60, 60), (61, 60), (3600, 60)] {
            assert_eq!(fetch_step_bound(seconds(left)), seconds(bound), "{left}");
        }
    }

    #[test]
    fn a_missing_repository_name_is_refused_by_its_own_detail() {
        let entries = [AcceptanceEntry::Declared(
            greenlift_core::acceptance::DeclaredCriterion {
                statement: "s".into(),
                id: None,
                mandatory: true,
                evidence: Evidence::Holdout { name: "x".into() },
            },
        )];
        let git = crate::workspace::SystemGit;
        let block = resolve_all(
            &entries,
            &HoldoutSettings::default(),
            "",
            &git,
            Path::new("."),
            "base",
            "machine.toml",
        )
        .expect_err("refused");
        assert_eq!(block.code, BlockCode::HoldoutUnknown);
        assert!(
            block
                .detail
                .contains("repository name could not be determined"),
            "{}",
            block.detail
        );
        assert!(!block.detail.contains("declared: none"));
    }

    #[test]
    fn an_overlay_collides_with_its_path_and_with_a_path_under_it() {
        let resolved = ResolvedHoldout {
            name: "h".into(),
            repo: "r".into(),
            store: "s".into(),
            git_ref: "main".into(),
            sha: "abc".into(),
            decl: decl(Some("j.xml"), "tests/holdout"),
            digest: "d".into(),
            digest_version: DIGEST_VERSION,
            fingerprint: None,
        };
        let hit = |path: &str| overlay_collision(std::slice::from_ref(&resolved), &[path.into()]);
        assert!(hit("tests/holdout").is_some());
        assert!(hit("tests/holdout/a.rs").is_some());
        assert!(hit("tests/holdout_other.rs").is_none());
        assert!(hit("src/lib.rs").is_none());
    }

    fn decl(junit: Option<&str>, overlay: &str) -> HoldoutDecl {
        HoldoutDecl {
            path: "p.rs".into(),
            overlay: overlay.into(),
            command: serde_json::from_value::<CommandSpec>(
                serde_json::json!({ "argv": ["true"], "junit": junit }),
            )
            .expect("a command spec"),
            config: None,
            inputs: Vec::new(),
            attach: None,
        }
    }

    #[test]
    fn the_digest_changes_with_the_source_the_timeout_the_inputs_and_the_attach() {
        let plain = decl(Some("j.xml"), "o");
        let base = digest_of("r", "n", "s", "sha", &plain, DeclSource::Machine);
        assert_ne!(
            base,
            digest_of("r", "n", "s", "sha", &plain, DeclSource::Store)
        );
        let mut slower = plain.clone();
        slower.command.timeout_seconds += 1;
        assert_ne!(
            base,
            digest_of("r", "n", "s", "sha", &slower, DeclSource::Machine)
        );
        let mut with_inputs = plain.clone();
        with_inputs.inputs = vec!["Cargo.toml".into()];
        assert_ne!(
            base,
            digest_of("r", "n", "s", "sha", &with_inputs, DeclSource::Machine)
        );
        let mut attached = plain.clone();
        attached.attach = Some(greenlift_policy::policy::HoldoutAttach {
            task_types: vec![greenlift_core::contract::TaskType::Feature],
            paths: vec!["src/**".into()],
        });
        assert_ne!(
            base,
            digest_of("r", "n", "s", "sha", &attached, DeclSource::Machine)
        );
    }

    #[test]
    fn the_legacy_formula_ignores_source_timeout_inputs_and_attach() {
        let plain = decl(Some("j.xml"), "o");
        let mut changed = plain.clone();
        changed.command.timeout_seconds += 1;
        changed.inputs = vec!["Cargo.toml".into()];
        changed.attach = Some(greenlift_policy::policy::HoldoutAttach {
            task_types: vec![greenlift_core::contract::TaskType::Feature],
            paths: vec!["src/**".into()],
        });
        assert_eq!(
            digest_with(
                LEGACY_DIGEST_VERSION,
                "r",
                "n",
                "s",
                "sha",
                &plain,
                DeclSource::Machine
            ),
            digest_with(
                LEGACY_DIGEST_VERSION,
                "r",
                "n",
                "s",
                "sha",
                &changed,
                DeclSource::Store
            )
        );
    }

    #[test]
    fn a_definition_frozen_without_a_digest_version_compares_under_the_old_formula() {
        let declared = decl(Some("j.xml"), "o");
        let frozen = serde_json::json!({
            "name": "x", "repo": "r", "store": "s", "git_ref": "main", "sha": "abc",
            "decl": declared,
            "digest": digest_with(
                LEGACY_DIGEST_VERSION, "r", "x", "s", "abc", &declared, DeclSource::Machine
            ),
        });
        let frozen: ResolvedHoldout = serde_json::from_value(frozen).expect("an old row");
        assert_eq!(frozen.digest_version, LEGACY_DIGEST_VERSION);
        let mut settings = HoldoutSettings {
            store: Some("s".into()),
            ..HoldoutSettings::default()
        };
        settings
            .repos
            .entry("r".into())
            .or_default()
            .insert("x".into(), declared);
        let entries = [greenlift_core::acceptance::AcceptanceEntry::Declared(
            greenlift_core::acceptance::DeclaredCriterion {
                statement: "x holds".into(),
                id: None,
                mandatory: true,
                evidence: greenlift_core::acceptance::Evidence::Holdout { name: "x".into() },
            },
        )];
        let git = never_exists();
        let lookup = Lookup {
            settings: &settings,
            repo: "r",
            git: &git,
            repo_dir: Path::new("."),
            base_sha: "abc",
            machine_toml: "machine.toml",
            store_head: None,
        };
        let resolution = resolve_inheriting(&entries, &lookup, &[frozen]).expect("resolved");
        assert!(resolution.changes.is_empty(), "{:?}", resolution.changes);
    }

    fn attach_decl(types: &[greenlift_core::contract::TaskType], paths: &[&str]) -> HoldoutDecl {
        let mut declared = decl(Some("j.xml"), "o");
        declared.attach = Some(greenlift_policy::policy::HoldoutAttach {
            task_types: types.to_vec(),
            paths: paths.iter().map(|path| (*path).to_string()).collect(),
        });
        declared
    }

    fn contract_of(
        kind: &str,
        scope: &[&str],
        acceptance: serde_json::Value,
    ) -> greenlift_core::contract::TaskContract {
        let mut contract_json = serde_json::json!({
            "schema_version": 1,
            "kind": kind,
            "objective": "o",
            "base_ref": "HEAD",
            "acceptance": acceptance,
            "verification_profile": "profile",
        });
        if kind == "change" {
            contract_json["write_scope"] = serde_json::json!(scope);
        }
        greenlift_core::contract::TaskContract::from_json_str(&contract_json.to_string())
            .expect("a contract")
    }

    fn attached_names(
        declared: HoldoutDecl,
        task_type: Option<greenlift_core::contract::TaskType>,
        contract: &greenlift_core::contract::TaskContract,
    ) -> Vec<String> {
        let mut settings = HoldoutSettings::default();
        settings
            .repos
            .entry("r".into())
            .or_default()
            .insert("x".into(), declared);
        attachments(&settings, "r", contract, task_type)
            .into_iter()
            .map(|attachment| attachment.name)
            .collect()
    }

    #[test]
    fn an_attachment_carries_the_type_and_path_that_matched() {
        let src = contract_of("change", &["src/**"], serde_json::json!(["bare"]));
        let mut settings = HoldoutSettings::default();
        settings.repos.entry("r".into()).or_default().insert(
            "x".into(),
            attach_decl(&[greenlift_core::contract::TaskType::Feature], &["src/**"]),
        );
        let found = attachments(
            &settings,
            "r",
            &src,
            Some(greenlift_core::contract::TaskType::Feature),
        );
        assert_eq!(
            found[0].matched,
            Some(AttachMatch {
                task_type: "feature".into(),
                path: "src/**".into()
            })
        );
    }

    #[test]
    fn a_holdout_attaches_by_type_scope_and_mandatory_naming() {
        use greenlift_core::contract::TaskType::{Feature, Infra, Unclassified};
        let src = contract_of("change", &["src/**"], serde_json::json!(["bare"]));
        let docs = contract_of("change", &["docs/**"], serde_json::json!(["bare"]));
        let inspect = contract_of("inspect", &[], serde_json::json!(["bare"]));
        let named = |mandatory: bool| {
            contract_of(
                "change",
                &["src/**"],
                serde_json::json!([{
                    "statement": "s",
                    "mandatory": mandatory,
                    "evidence": { "kind": "holdout", "name": "x" },
                }]),
            )
        };
        let listed = || attach_decl(&[Feature], &["src/**"]);
        let attaches = |declared, task_type, contract: &greenlift_core::contract::TaskContract| {
            !attached_names(declared, task_type, contract).is_empty()
        };
        assert!(
            attaches(listed(), Some(Feature), &src),
            "listed and touched"
        );
        assert!(!attaches(listed(), Some(Infra), &src), "type not listed");
        assert!(!attaches(listed(), None, &src), "no type");
        assert!(
            !attaches(
                attach_decl(&[Unclassified], &["src/**"]),
                Some(Unclassified),
                &src
            ),
            "unclassified never attaches"
        );
        assert!(
            !attaches(listed(), Some(Feature), &docs),
            "scope cannot touch"
        );
        assert!(
            !attaches(listed(), Some(Feature), &inspect),
            "inspect writes nothing"
        );
        assert!(
            !attaches(listed(), Some(Feature), &named(true)),
            "a mandatory criterion names it"
        );
        assert!(
            attaches(listed(), Some(Feature), &named(false)),
            "an optional criterion does not suppress it"
        );
        assert!(
            !attaches(decl(Some("j.xml"), "o"), Some(Feature), &src),
            "no attach"
        );
    }

    #[test]
    fn an_attached_criterion_id_collides_with_a_contract_criterion_of_that_id() {
        let contract = contract_of(
            "change",
            &["src/**"],
            serde_json::json!([{
                "statement": "mine",
                "id": "attached:x",
                "evidence": { "kind": "llm_review" },
            }]),
        );
        let attached = [Attachment {
            name: "x".into(),
            rule: "r".into(),
            matched: None,
        }];
        let block = attachment_collision(&contract, &attached).expect("a collision");
        assert_eq!(block.code, BlockCode::HoldoutCriterionCollision);
        assert!(block.detail.contains("mine"), "{}", block.detail);
        assert!(block.detail.contains("attached by the machine declaration"));
        assert!(attachment_collision(&contract, &[]).is_none());
    }

    #[test]
    fn a_name_both_optional_in_the_contract_and_attached_resolves_once() {
        let entries = [greenlift_core::acceptance::AcceptanceEntry::Declared(
            greenlift_core::acceptance::DeclaredCriterion {
                statement: "x holds".into(),
                id: None,
                mandatory: false,
                evidence: greenlift_core::acceptance::Evidence::Holdout { name: "x".into() },
            },
        )];
        let declared = decl(Some("j.xml"), "o");
        let frozen = [ResolvedHoldout {
            name: "x".into(),
            repo: "r".into(),
            store: "s".into(),
            git_ref: "main".into(),
            sha: "abc".into(),
            digest: digest_of("r", "x", "s", "abc", &declared, DeclSource::Machine),
            digest_version: DIGEST_VERSION,
            fingerprint: None,
            decl: declared,
        }];
        let held = HoldoutSettings::default();
        let git = never_exists();
        let lookup = Lookup {
            settings: &held,
            repo: "r",
            git: &git,
            repo_dir: Path::new("."),
            base_sha: "abc",
            machine_toml: "machine.toml",
            store_head: None,
        };
        let resolved = resolve_with_attachments(&entries, &["x".to_string()], &lookup, &frozen)
            .expect("resolves");
        let names: Vec<&str> = resolved
            .resolution
            .holdouts
            .iter()
            .map(|held| held.name.as_str())
            .collect();
        assert_eq!(names, vec!["x"]);
        let changed: Vec<&str> = resolved
            .resolution
            .changes
            .iter()
            .map(|change| change.name.as_str())
            .collect();
        assert_eq!(changed, vec!["x"], "the undeclared name is reported once");
    }

    fn settings(store: &str, decl: HoldoutDecl) -> HoldoutSettings {
        let mut settings = HoldoutSettings {
            store: Some(store.into()),
            ..HoldoutSettings::default()
        };
        settings
            .repos
            .entry("r".into())
            .or_default()
            .insert("x".into(), decl);
        settings
    }

    fn never_exists() -> crate::workspace::FakeGit {
        crate::workspace::FakeGit::new(|_, _| Ok(String::new()))
    }

    fn refused(settings: &HoldoutSettings, git: &dyn Git) -> BlockCode {
        resolve(settings, "r", "x", git, Path::new("."), "abc")
            .expect_err("refused")
            .code()
    }

    #[test]
    fn each_refusal_has_its_own_code() {
        let git = never_exists();
        assert_eq!(
            refused(&HoldoutSettings::default(), &git),
            BlockCode::HoldoutUnknown
        );
        assert_eq!(
            refused(&settings("s", decl(None, "t/x.rs")), &git),
            BlockCode::HoldoutNoJunit
        );
        for bad in ["/abs.rs", "a/../b.rs", "./a.rs", ""] {
            assert_eq!(
                refused(&settings("s", decl(Some("j.xml"), bad)), &git),
                BlockCode::HoldoutBadOverlay,
                "{bad}"
            );
        }
        let present = crate::workspace::FakeGit::new(|_, _| Ok("t/x.rs\n".into()));
        assert_eq!(
            refused(&settings("s", decl(Some("j.xml"), "t/x.rs")), &present),
            BlockCode::HoldoutOverlayExists
        );
        assert_eq!(
            refused(
                &settings(
                    "file:///nonexistent/holdout-store",
                    decl(Some("j.xml"), "t/x.rs")
                ),
                &git
            ),
            BlockCode::HoldoutUnreadable
        );
    }

    #[test]
    fn the_config_placeholder_becomes_the_stores_absolute_config_path() {
        let source = Path::new("state").join("holdouts").join("run").join("abc");
        let source = source.as_path();
        let argv = vec!["runner".to_string(), "--config={config}".to_string()];
        let substituted = substitute_config(&argv, Some("cfg/runner.toml"), source)
            .expect("a clean relative config substitutes");
        assert_eq!(
            substituted,
            vec![
                "runner".to_string(),
                "--config=state/holdouts/run/abc/cfg/runner.toml".to_string()
            ]
        );
        assert!(!substituted[1].contains('\\'));
        assert_eq!(substitute_config(&argv, None, source), None);
        assert_eq!(substitute_config(&argv, Some("../out.toml"), source), None);
        let plain = vec!["runner".to_string()];
        assert_eq!(substitute_config(&plain, None, source), Some(plain.clone()));
    }

    #[test]
    fn the_config_path_is_rendered_per_platform() {
        let table = [
            (PathStyle::Unix, r"a/b\c.toml", r"a/b\c.toml"),
            (
                PathStyle::Windows,
                r"\\?\C:\x\cfg\r.toml",
                "C:/x/cfg/r.toml",
            ),
            (PathStyle::Windows, r"C:\x\r.toml", "C:/x/r.toml"),
            (
                PathStyle::Windows,
                r"\\?\UNC\srv\share\r.toml",
                "//srv/share/r.toml",
            ),
        ];
        for (style, input, expected) in table {
            assert_eq!(render_config_path(input, style), expected, "{input}");
        }
    }

    #[test]
    fn a_git_failure_is_not_an_absent_overlay() {
        let broken = crate::workspace::FakeGit::new(|_, _| {
            Err(crate::workspace::WorkspaceError::Git("bad object".into()))
        });
        assert_eq!(
            refused(&settings("s", decl(Some("j.xml"), "t/x.rs")), &broken),
            BlockCode::BaseUnresolvable
        );
    }

    #[test]
    fn the_unknown_refusal_lists_the_declared_names() {
        let mut declared = settings("s", decl(Some("j.xml"), "t/x.rs"));
        declared
            .repos
            .get_mut("r")
            .expect("repo")
            .insert("y".into(), decl(Some("j.xml"), "t/y.rs"));
        let refusal = resolve(&declared, "r", "z", &never_exists(), Path::new("."), "abc")
            .expect_err("refused");
        assert_eq!(
            refusal,
            HoldoutRefusal::Unknown {
                declared: vec!["x".into(), "y".into()]
            }
        );
        let detail = refusal.describe("z", "/home/me/.config/relais/config.toml");
        assert!(detail.contains("x, y"), "{detail}");
        assert!(
            detail.contains("/home/me/.config/relais/config.toml"),
            "{detail}"
        );
    }
}
