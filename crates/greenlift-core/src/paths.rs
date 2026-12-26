//! Machine-local directory conventions.
//!
//! Settings live under `~/.config/greenlift/`, mutable state (ledger, registry,
//! run artifacts) under `~/.local/state/greenlift/`. Constructed from the home
//! directory rather than a platform abstraction, so the paths are the same
//! everywhere and predictable in reports. Constructors that consume these
//! take explicit paths instead, which is what keeps tests isolated.
//!
//! `GREENLIFT_CONFIG_DIR` and `GREENLIFT_STATE_DIR` relocate both, which moves
//! the machine authority (trust grants, spending ceilings, permissions)
//! and the ledger with them. That is deliberate — the release scenarios
//! drive a whole isolated machine through them, and the worker's
//! environment is stripped of both so a nested `greenlift` cannot inherit a
//! relocated authority — but it is also invisible, so `doctor` names the
//! directories in effect and flags the ones the environment supplied.

/// The one prefix every scratch directory a test can strand carries.
/// `test_support`'s helpers, the integration suites' own world types and
/// `doctor`'s stray scan all read this constant rather than each naming the
/// prefix itself: the drift between a helper's prefix and the suites'
/// hand-rolled ones is what let 1057 stray directories accumulate while the
/// scan, counting only one of them, reported none. Kept short: these
/// directories hold Unix sockets, and a socket path is capped near 104 bytes
/// on macOS.
pub const SCRATCH_PREFIX: &str = "rl-";

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The environment variables that relocate the two directories. Named
/// here so `doctor` and the paths themselves cannot disagree about the
/// spelling.
pub const CONFIG_DIR_ENV: &str = "GREENLIFT_CONFIG_DIR";
pub const STATE_DIR_ENV: &str = "GREENLIFT_STATE_DIR";

/// Neither `HOME` nor `USERPROFILE` is set, so there is no directory to
/// build the defaults from. An error, never a panic: the CLI prints it
/// and exits, and `doctor` reports it as a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeUnset;

impl std::fmt::Display for HomeUnset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "HOME is not set (nor USERPROFILE); greenlift keeps its settings under \
             $HOME/.config/greenlift and its state under $HOME/.local/state/greenlift. \
             Set HOME, or point GREENLIFT_CONFIG_DIR and GREENLIFT_STATE_DIR at explicit \
             directories",
        )
    }
}

impl std::error::Error for HomeUnset {}

/// Resolve the home directory from a variable lookup. Taking the lookup
/// as an argument keeps the unset case testable: `std::env::set_var` is
/// process-global and racy under a threaded test runner.
pub fn resolve_home(var: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf, HomeUnset> {
    var("HOME")
        .or_else(|| var("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or(HomeUnset)
}

/// The home directory, or the reason there is none. Fallible all the way
/// up: a library that exits the process leaves its caller no way to
/// report the cause, and `doctor` has to be able to print this as a
/// finding rather than die printing it (C10).
pub fn home_dir() -> Result<PathBuf, HomeUnset> {
    resolve_home(|name| std::env::var_os(name))
}

/// The directory an environment variable relocates, when it does. An
/// empty value is no value: it would otherwise resolve to the process's
/// working directory, which is a repository checkout, not machine state.
pub fn dir_override(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Where machine-owned settings live: the override when one is set, and
/// otherwise a directory under `$HOME`, which is why this is fallible.
pub fn config_dir() -> Result<PathBuf, HomeUnset> {
    match dir_override(CONFIG_DIR_ENV) {
        Some(dir) => Ok(dir),
        None => Ok(home_dir()?.join(".config").join("greenlift")),
    }
}

/// The machine authority: trust grants, spending ceilings, permissions.
pub fn machine_settings_path() -> Result<PathBuf, HomeUnset> {
    Ok(config_dir()?.join("machine.toml"))
}

/// Where mutable state lives: the ledger, the registry, run artifacts.
pub fn state_dir() -> Result<PathBuf, HomeUnset> {
    match dir_override(STATE_DIR_ENV) {
        Some(dir) => Ok(dir),
        None => default_state_dir(),
    }
}

/// The state directory when no override is set, whatever the environment
/// says now.
pub fn default_state_dir() -> Result<PathBuf, HomeUnset> {
    Ok(home_dir()?.join(".local").join("state").join("greenlift"))
}

/// The name relais, greenlift's earlier name, gave both directories. Read
/// only to tell an unmigrated machine apart and by `greenlift migrate`; the
/// rename window's census (acid-garden) removes it.
pub const LEGACY_DIR_NAME: &str = "relais";

/// The default config and state directories relais used, whatever the
/// environment says.
pub fn legacy_default_dirs() -> Result<(PathBuf, PathBuf), HomeUnset> {
    let home = home_dir()?;
    Ok((
        home.join(".config").join(LEGACY_DIR_NAME),
        home.join(".local").join("state").join(LEGACY_DIR_NAME),
    ))
}

/// Why this machine's relais directories still need `greenlift migrate`, or
/// `None`. A default directory counts when relais's one is a real directory
/// (not the symlink a migration leaves) and greenlift's is absent. A run
/// with either directory relocated is a scratch world (a test, a release
/// scenario) and is never refused, so it works beside an unmigrated machine.
pub fn unmigrated() -> Option<String> {
    if dir_override(CONFIG_DIR_ENV).is_some() || dir_override(STATE_DIR_ENV).is_some() {
        return None;
    }
    let (old_config, old_state) = legacy_default_dirs().ok()?;
    let pending = [
        (old_config, config_dir().ok()?),
        (old_state, state_dir().ok()?),
    ]
    .into_iter()
    .filter(|(old, new)| is_real_dir(old) && !new.exists())
    .map(|(old, _)| old.display().to_string())
    .collect::<Vec<_>>();
    (!pending.is_empty()).then(|| {
        format!(
            "relais state not migrated ({}): run `greenlift migrate --dry-run`, then `greenlift migrate`",
            pending.join(", ")
        )
    })
}

fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// A repository's committed policy file, and the name relais gave it, which
/// stays readable until the fleet sweep renames every copy (the one fallback
/// read for committed files, ADR-0073).
pub const POLICY_FILE: &str = "greenlift.toml";
pub const LEGACY_POLICY_FILE: &str = "relais.toml";

/// The policy file of the repository rooted at `root`: `greenlift.toml`
/// when it exists, else `relais.toml` when that exists, else the
/// `greenlift.toml` path (what a caller reports missing, or writes).
pub fn policy_file(root: &Path) -> PathBuf {
    let new = root.join(POLICY_FILE);
    let old = root.join(LEGACY_POLICY_FILE);
    if !new.is_file() && old.is_file() {
        old
    } else {
        new
    }
}

/// Whether `dir` holds a policy file under either name.
pub fn has_policy_file(dir: &Path) -> bool {
    dir.join(POLICY_FILE).is_file() || dir.join(LEGACY_POLICY_FILE).is_file()
}

/// The `relais.toml` that `greenlift.toml` shadows, when both exist: it is
/// never read, and `doctor` names it.
pub fn shadowed_policy_file(root: &Path) -> Option<PathBuf> {
    let old = root.join(LEGACY_POLICY_FILE);
    (root.join(POLICY_FILE).is_file() && old.is_file()).then_some(old)
}

/// The ledger's file name inside the state directory.
pub const LEDGER_FILE: &str = "ledger.sqlite";

/// The suffix of the write-ahead-log sidecar SQLite puts beside a database.
pub const WAL_SUFFIX: &str = "-wal";
/// The suffix of the shared-memory sidecar SQLite puts beside a database.
pub const SHM_SUFFIX: &str = "-shm";

/// The ledger file and the two sidecars SQLite may put beside it.
pub fn ledger_file_names() -> [String; 3] {
    [
        LEDGER_FILE.to_string(),
        format!("{LEDGER_FILE}{WAL_SUFFIX}"),
        format!("{LEDGER_FILE}{SHM_SUFFIX}"),
    ]
}

/// The SQLite ledger (SPEC §12).
pub fn ledger_path() -> Result<PathBuf, HomeUnset> {
    Ok(state_dir()?.join(LEDGER_FILE))
}

/// The directory marketplace `greenlift install --claude` writes the
/// Claude Code plugin into (`.claude-plugin/marketplace.json` and
/// `plugins/greenlift/`), and registers with `claude plugin marketplace add`.
pub fn claude_marketplace_dir() -> Result<PathBuf, HomeUnset> {
    Ok(state_dir()?.join("claude-marketplace"))
}

/// The learned-artifact registry (SPEC §17).
pub fn registry_dir() -> Result<PathBuf, HomeUnset> {
    Ok(state_dir()?.join("registry"))
}

/// The names the state directory's layout is spelled with, so the runner
/// that writes it and the sweep that reads it back (`resume --retire`,
/// `doctor`) cannot disagree.
///
/// `runs/<run>/` holds a run's artifacts; `worktrees/<run>/<name>/` its
/// git worktrees (`task`, `integration`), a SIBLING of the artifacts so
/// a worker cannot reach the run's record by a relative path. Releases
/// before that split kept the worktree at `runs/<run>/worktree/`, and a
/// state directory may still hold some.
pub const RUNS_DIR: &str = "runs";
pub const WORKTREES_DIR: &str = "worktrees";
pub const LEGACY_WORKTREE_DIR: &str = "worktree";
/// The baseline cache (SPEC §18), beside `runs/` in the state directory.
pub const BASELINE_CACHE_DIR: &str = "baseline-cache";

/// One directory per run: receipts, patches, evidence.
pub fn runs_dir() -> Result<PathBuf, HomeUnset> {
    Ok(state_dir()?.join(RUNS_DIR))
}

/// Where `greenlift hook` journals every firing it answers, one JSON line
/// per firing (SPEC §23). A payload carries a transcript path and a
/// working directory that name a person's machine, so this file is
/// created owner-only and never shared with the socket or settings
/// files above.
pub fn hook_journal_path() -> Result<PathBuf, HomeUnset> {
    Ok(state_dir()?.join("hook_journal.jsonl"))
}

/// Claude Code's own config directory relocator (SPEC §11): a session's
/// transcripts live under it, at `<dir>/projects/<slug>/<session>.jsonl`.
/// Named for Claude Code's own variable, not greenlift's — this is the
/// other CLI's directory, not this one's.
pub const CLAUDE_CONFIG_DIR_ENV: &str = "CLAUDE_CONFIG_DIR";

/// Where Claude Code writes session transcripts: `$CLAUDE_CONFIG_DIR` when
/// set, otherwise `$HOME/.claude`.
pub fn claude_projects_dir() -> Result<PathBuf, HomeUnset> {
    match dir_override(CLAUDE_CONFIG_DIR_ENV) {
        Some(dir) => Ok(dir.join("projects")),
        None => Ok(home_dir()?.join(".claude").join("projects")),
    }
}

/// A session's main transcript, `<projects_dir>/<slug>/<session_id>.jsonl`.
/// The session id, not its project slug, is what a run's `root_session`
/// records, so every slug is asked: one listing of `projects_dir`, then one
/// stat per slug, never a listing below it. A symlinked slug is followed.
/// `None` when no slug holds such a file, or `session_id` is not one plain
/// path component, which is a fact ("transcript missing"), not an error.
pub fn find_transcript(projects_dir: &Path, session_id: &str) -> Option<PathBuf> {
    find_transcript_listing(projects_dir, session_id, list_dir)
}

/// [`find_transcript`] through the given directory lister, so a test can
/// record what a lookup lists.
fn find_transcript_listing(
    projects_dir: &Path,
    session_id: &str,
    mut list: impl FnMut(&Path) -> Vec<PathBuf>,
) -> Option<PathBuf> {
    let file = format!("{session_id}.jsonl");
    if Path::new(&file).file_name() != Some(OsStr::new(&file)) {
        return None;
    }
    list(projects_dir)
        .into_iter()
        .map(|slug| slug.join(&file))
        .find(|path| path.is_file())
}

/// The paths of a directory's entries; none when it cannot be read.
pub fn list_dir(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

/// A session's subagent transcripts: sibling files of its main
/// transcript, at `<slug>/<session>/subagents/agent-*.jsonl`. A subagent
/// turn is never a sidechain line inside the main file — it lives only
/// here — so importing a session's usage means reading every file this
/// returns too. A missing `subagents` directory (a session that spawned
/// no subagents) is not an error: it reads back as no subagent files,
/// the same as an empty one.
pub fn subagent_transcripts(main_transcript: &Path) -> Vec<PathBuf> {
    let (Some(stem), Some(parent)) = (
        main_transcript.file_stem().and_then(|s| s.to_str()),
        main_transcript.parent(),
    ) else {
        return Vec::new();
    };
    let subagents_dir = parent.join(stem).join("subagents");
    let Ok(entries) = std::fs::read_dir(&subagents_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("agent-") && name.ends_with(".jsonl"))
        })
        .collect();
    files.sort();
    files
}

/// The agent id a subagent transcript belongs to: the `<id>` of
/// `agent-<id>.jsonl`. `None` for any other file name, a session's main
/// transcript included.
pub fn subagent_agent_id(transcript: &Path) -> Option<&str> {
    transcript
        .file_name()?
        .to_str()?
        .strip_prefix("agent-")?
        .strip_suffix(".jsonl")
        .filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(*value))
        }
    }

    #[test]
    fn home_comes_from_home_then_userprofile() {
        assert_eq!(
            resolve_home(lookup(&[("HOME", "/h"), ("USERPROFILE", "C:\\u")])),
            Ok(PathBuf::from("/h"))
        );
        // Windows spells it USERPROFILE; the crate builds there too.
        assert_eq!(
            resolve_home(lookup(&[("USERPROFILE", "C:\\u")])),
            Ok(PathBuf::from("C:\\u"))
        );
    }

    #[test]
    fn an_unset_home_is_an_error_not_a_panic() {
        let err = resolve_home(lookup(&[])).expect_err("no home");
        assert_eq!(err, HomeUnset);
        let rendered = err.to_string();
        assert!(rendered.contains("HOME is not set"), "{rendered}");
        // The message says what to do instead, because the two overrides
        // are the way out for a machine without a home directory.
        assert!(rendered.contains(CONFIG_DIR_ENV), "{rendered}");
        assert!(rendered.contains(STATE_DIR_ENV), "{rendered}");
    }

    #[test]
    fn an_empty_home_is_no_home() {
        assert_eq!(resolve_home(lookup(&[("HOME", "")])), Err(HomeUnset));
    }

    fn scratch(label: &str) -> crate::test_support::TempDir {
        crate::test_support::temp_dir(&format!("paths-{label}"))
    }

    #[test]
    fn find_transcript_searches_every_project_slug() {
        let dir = scratch("find-transcript");
        let slug_dir = dir.join("-some-project-slug");
        std::fs::create_dir_all(&slug_dir).expect("slug dir");
        let transcript = slug_dir.join("sess-1.jsonl");
        std::fs::write(&transcript, "{}\n").expect("transcript");
        assert_eq!(find_transcript(&dir, "sess-1"), Some(transcript));
        assert_eq!(find_transcript(&dir, "sess-missing"), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_transcript_finds_only_a_plain_id() {
        let dir = scratch("plain-id");
        let projects = dir.join("projects");
        let slug_dir = projects.join("-some-project-slug");
        std::fs::create_dir_all(slug_dir.join("sub")).expect("sub dir");
        std::fs::write(slug_dir.join("sub").join("x.jsonl"), "{}\n").expect("nested");
        let outside = dir.join("outside.jsonl");
        std::fs::write(&outside, "{}\n").expect("outside");
        let absolute = dir.join("outside");
        let absolute = absolute.to_str().expect("utf-8 path");
        assert_eq!(find_transcript(&projects, "sub/x"), None);
        assert_eq!(find_transcript(&projects, absolute), None);
    }

    #[test]
    fn a_lookup_lists_no_directory_below_the_projects_one() {
        let projects = scratch("lookup-listed");
        std::fs::create_dir_all(projects.join("-r").join("sess-1").join("subagents"))
            .expect("subagents dir");
        let mut listed = Vec::new();
        // An absent id, so the lookup cannot stop early.
        let found = find_transcript_listing(&projects, "sess-missing", |dir| {
            listed.push(dir.to_path_buf());
            list_dir(dir)
        });
        assert_eq!(found, None);
        assert_eq!(listed, [projects.to_path_buf()]);
    }

    #[test]
    fn subagent_transcripts_are_found_beside_the_main_file() {
        let dir = scratch("subagents");
        let slug_dir = dir.join("-some-project-slug");
        let subagents_dir = slug_dir.join("sess-1").join("subagents");
        std::fs::create_dir_all(&subagents_dir).expect("subagents dir");
        let main = slug_dir.join("sess-1.jsonl");
        std::fs::write(&main, "{}\n").expect("main transcript");
        let agent_one = subagents_dir.join("agent-1.jsonl");
        let agent_two = subagents_dir.join("agent-2.jsonl");
        std::fs::write(&agent_one, "{}\n").expect("agent 1");
        std::fs::write(&agent_two, "{}\n").expect("agent 2");
        // Not a subagent transcript: shares the directory but not the
        // naming convention import relies on.
        std::fs::write(subagents_dir.join("notes.txt"), "").expect("decoy");
        assert_eq!(subagent_transcripts(&main), vec![agent_one, agent_two]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_subagent_transcript_names_its_agent() {
        let agent = |path: &'static str| subagent_agent_id(Path::new(path));
        assert_eq!(
            agent("/p/-slug/s1/subagents/agent-a1b2.jsonl"),
            Some("a1b2")
        );
        assert_eq!(agent("/p/-slug/s1.jsonl"), None);
        assert_eq!(agent("/p/-slug/s1/subagents/agent-.jsonl"), None);
        assert_eq!(agent("/p/-slug/s1/subagents/notes.txt"), None);
    }

    #[test]
    fn a_missing_subagents_directory_is_not_an_error() {
        let dir = scratch("no-subagents");
        let slug_dir = dir.join("-some-project-slug");
        std::fs::create_dir_all(&slug_dir).expect("slug dir");
        let main = slug_dir.join("sess-1.jsonl");
        std::fs::write(&main, "{}\n").expect("main transcript");
        assert_eq!(subagent_transcripts(&main), Vec::<PathBuf>::new());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The one fallback read for committed files: `relais.toml` governs a
    /// repository that has no `greenlift.toml`, the new name wins when both
    /// exist (and the old one is reported shadowed), and a repository with
    /// neither is told the new name.
    #[test]
    fn the_policy_file_falls_back_to_relais_toml() {
        let dir = scratch("policy");
        let root: &Path = &dir;
        assert_eq!(policy_file(root), root.join(POLICY_FILE));
        assert!(!has_policy_file(root));

        std::fs::write(root.join(LEGACY_POLICY_FILE), "schema_version = 1\n").expect("old");
        assert_eq!(policy_file(root), root.join(LEGACY_POLICY_FILE));
        assert!(has_policy_file(root));
        assert_eq!(shadowed_policy_file(root), None);

        std::fs::write(root.join(POLICY_FILE), "schema_version = 1\n").expect("new");
        assert_eq!(policy_file(root), root.join(POLICY_FILE));
        assert_eq!(
            shadowed_policy_file(root),
            Some(root.join(LEGACY_POLICY_FILE))
        );
    }
}
