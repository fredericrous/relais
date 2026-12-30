//! `greenlift migrate`: move one machine from relais's names to greenlift's
//! (the rename window's step 2, relais-modularise t34). Under a lock, it
//! moves the config and state directories (a symlink left at each old
//! path), removes a stale socket, renames every checkout's `refs/relais/*`
//! to `refs/greenlift/*`, sets relais's launchd job aside, moves
//! greenbelay's ticket-owner records and rewrites the `denyAgents` globs in
//! the global git config. It refuses,
//! moving nothing, while relais may still be at work, naming each fix. Each
//! step is journalled before and after it acts, so a stopped run is
//! finished by the next one, and `--revert [<step>…]` undoes steps by name.

mod globs;
mod journal;
mod leftovers;
mod plan;
mod revert;
mod steps;
mod stray;
mod unmigrated;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use journal::{Entry, EntryState, Journal};
pub use leftovers::not_ready;
use plan::plan;
use revert::revert;
pub(crate) use steps::Step;
pub use unmigrated::{unmigrated_state, Unmigrated};

/// Where the migration reads and writes.
#[derive(Debug, Clone)]
pub struct Layout {
    pub old_config: PathBuf,
    pub new_config: PathBuf,
    pub old_state: PathBuf,
    pub new_state: PathBuf,
    /// The lock and the journal sit beside both state directories, inside
    /// neither, so no step moves them.
    pub lock: PathBuf,
    pub journal: PathBuf,
    /// relais's launchd plist, and where the migration keeps its copy.
    pub plist: PathBuf,
    pub saved_plist: PathBuf,
    /// The `launchctl` to run and the domain its job lives in.
    pub launchctl: PathBuf,
    pub domain: String,
    /// What `~` means in a git config file's include paths.
    pub home: PathBuf,
    /// greenbelay's ticket-owner directory.
    pub owners: PathBuf,
    /// The global git config files, whose includes are walked too.
    pub git_configs: Vec<PathBuf>,
}

impl Layout {
    /// The layout under `home`, with this machine's `launchctl`
    /// (`GREENLIFT_LAUNCHCTL` replaces it, as for `install`). Every path it
    /// names stays inside `home`; [`Self::with_env`] follows the variables
    /// that move greenbelay's and git's files.
    pub fn under(home: &Path) -> Self {
        let state_root = home.join(".local").join("state");
        Self {
            old_config: home.join(".config").join("relais"),
            new_config: home.join(".config").join("greenlift"),
            old_state: state_root.join("relais"),
            new_state: state_root.join("greenlift"),
            lock: state_root.join("greenlift-migrate.lock"),
            journal: state_root.join("greenlift-migrate.json"),
            plist: home
                .join("Library")
                .join("LaunchAgents")
                .join(format!("{}.plist", steps::OLD_LABEL)),
            saved_plist: state_root.join(format!("greenlift-migrate.{}.plist", steps::OLD_LABEL)),
            launchctl: crate::install::watcher::launchctl(),
            domain: crate::install::watcher::domain(),
            home: home.to_path_buf(),
            owners: owners_in(&home.join(".claude")),
            git_configs: vec![
                home.join(".gitconfig"),
                home.join(".config").join("git").join("config"),
            ],
        }
    }

    /// The owner directory and git config files as greenbelay and git
    /// resolve them: `CLAUDE_CONFIG_DIR`, `GIT_CONFIG_GLOBAL` (which
    /// replaces both default files, and names none when empty) and
    /// `XDG_CONFIG_HOME`. Each is made absolute, so a journalled step names
    /// the same place from any directory.
    pub fn with_env(mut self, env: &dyn Fn(&str) -> Option<OsString>) -> Self {
        let absolute = |value: OsString| {
            let path = PathBuf::from(value);
            std::path::absolute(&path).unwrap_or(path)
        };
        let set = |name: &str| env(name).filter(|value| !value.is_empty()).map(absolute);
        if let Some(claude) = set("CLAUDE_CONFIG_DIR") {
            self.owners = owners_in(&claude);
        }
        if let Some(global) = env("GIT_CONFIG_GLOBAL") {
            self.git_configs = if global.is_empty() {
                Vec::new()
            } else {
                vec![absolute(global)]
            };
        } else if let Some(xdg) = set("XDG_CONFIG_HOME") {
            self.git_configs = vec![self.home.join(".gitconfig"), xdg.join("git").join("config")];
        }
        self
    }
}

fn owners_in(claude: &Path) -> PathBuf {
    claude.join("greenbelay").join("owners").join("ticket")
}

/// Whether the command acts or only says what it would do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Apply,
    DryRun,
}

/// What the person asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Migrate, renaming refs in these checkouts beside the ledger's.
    Migrate { repos: Vec<PathBuf> },
    /// Revert every recorded step (`steps` empty), or the named ones.
    Revert { steps: Vec<String> },
}

impl Default for Action {
    fn default() -> Self {
        Action::Migrate { repos: Vec::new() }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub mode: Mode,
    pub action: Action,
}

/// How the command ended, which the CLI maps to its exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// Done, or nothing to move (exit 0).
    Done,
    /// A step failed after earlier ones moved (exit 1).
    StepFailed,
    /// The request names no step (exit 2).
    Usage,
    /// Refused, or another migrate holds the lock; nothing moved (exit 3).
    Refused,
}

/// A line for stdout (what was or would be done) or stderr (why not).
pub trait Sink {
    fn out(&mut self, line: &str);
    fn err(&mut self, line: &str);
}

/// One reason the migration cannot start, and what fixes it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Refusal {
    cause: String,
    fix: String,
}

fn refusal(cause: impl Into<String>, fix: impl Into<String>) -> Refusal {
    Refusal {
        cause: cause.into(),
        fix: fix.into(),
    }
}

/// The variables that relocate either directory: migrate moves only the
/// default ones, so any of them set is a refusal.
const RELOCATING: [&str; 4] = [
    "RELAIS_CONFIG_DIR",
    "RELAIS_STATE_DIR",
    greenlift_core::paths::CONFIG_DIR_ENV,
    greenlift_core::paths::STATE_DIR_ENV,
];

/// Run the command: take the lock, read the journal, then migrate or revert.
pub fn run(
    layout: &Layout,
    request: &Request,
    env: &dyn Fn(&str) -> Option<OsString>,
    sink: &mut dyn Sink,
) -> Ended {
    if let Some(parent) = layout.lock.parent() {
        if let Err(error) = std::fs::create_dir_all(parent) {
            sink.err(&format!("greenlift migrate: {}: {error}", parent.display()));
            return Ended::StepFailed;
        }
    }
    let _lock = match greenlift_core::procs::LockFile::try_acquire(&layout.lock) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            sink.err(&format!(
                "greenlift migrate: refused: another greenlift migrate holds {} — wait for it to end",
                layout.lock.display()
            ));
            return Ended::Refused;
        }
        Err(error) => {
            sink.err(&format!(
                "greenlift migrate: {}: {error}",
                layout.lock.display()
            ));
            return Ended::StepFailed;
        }
    };
    let journal = match Journal::load(&layout.journal) {
        Ok(journal) => journal,
        Err(error) => {
            sink.err(&format!(
                "greenlift migrate: the journal cannot be read ({error}) — move {} aside only once you know which steps ran",
                layout.journal.display()
            ));
            return Ended::StepFailed;
        }
    };
    let relocated: Vec<Refusal> = RELOCATING
        .iter()
        .filter(|name| env(name).is_some_and(|value| !value.is_empty()))
        .map(|name| {
            refusal(
                format!("{name} is set"),
                format!("unset {name}: migrate moves only the default directories"),
            )
        })
        .collect();
    if !relocated.is_empty() {
        return refuse(&relocated, sink);
    }
    match &request.action {
        Action::Revert { steps } => revert(layout, journal, steps, request.mode, sink),
        Action::Migrate { repos } => match canonical(repos) {
            Ok(repos) => migrate(layout, journal, &repos, request.mode, sink),
            Err(refusals) => refuse(&refusals, sink),
        },
    }
}

/// Each `--repo` as an absolute path, so the journal names the same
/// checkout whatever directory a later revert runs from.
fn canonical(repos: &[PathBuf]) -> Result<Vec<PathBuf>, Vec<Refusal>> {
    let mut found = Vec::new();
    let mut refusals = Vec::new();
    for repo in repos {
        match repo.canonicalize() {
            Ok(path) => found.push(path),
            Err(error) => refusals.push(refusal(
                format!("--repo {} cannot be read ({error})", repo.display()),
                "name an existing checkout",
            )),
        }
    }
    if refusals.is_empty() {
        Ok(found)
    } else {
        Err(refusals)
    }
}

fn refuse(refusals: &[Refusal], sink: &mut dyn Sink) -> Ended {
    for Refusal { cause, fix } in refusals {
        sink.err(&format!("greenlift migrate: refused: {cause} — {fix}"));
    }
    sink.err("greenlift migrate: nothing was moved");
    Ended::Refused
}

/// `text` as one shell word: as it is when it needs no quoting, else in
/// single quotes, so a suggested command can be pasted as printed.
fn shell_word(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@+,".contains(c));
    if plain {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// What a step changes. Its name already says where, but for the two
/// directories and the plist.
fn describe(layout: &Layout, step: &Step) -> String {
    match step {
        Step::ConfigDir => format!(
            "{} -> {} (symlink left)",
            layout.old_config.display(),
            layout.new_config.display()
        ),
        Step::StateDir => format!(
            "{} -> {} (symlink left)",
            layout.old_state.display(),
            layout.new_state.display()
        ),
        Step::Socket => "the stale relais.sock, removed (one-way: it held nothing)".into(),
        Step::Refs(_) => format!("{}* -> {}*", steps::OLD_REFS, steps::NEW_REFS),
        Step::Launchd => format!(
            "{} booted out, {} set aside",
            steps::OLD_LABEL,
            layout.plist.display()
        ),
        Step::OwnerRecords(_) => "relais -> greenlift (symlink left)".into(),
        Step::DenyAgents(_) => "relais globs -> greenlift globs".into(),
    }
}

/// The verbs of a step's line, before and after it acts: a config file is
/// rewritten where it is.
fn verbs(step: &Step) -> (&'static str, &'static str) {
    match step {
        Step::DenyAgents(_) => ("rewrite", "rewrote"),
        Step::ConfigDir
        | Step::StateDir
        | Step::Socket
        | Step::Refs(_)
        | Step::Launchd
        | Step::OwnerRecords(_) => ("move", "moved"),
    }
}

/// What the migration leaves to the person, one command a line.
const AFTER: [&str; 5] = [
    "next, not done by migrate:",
    "  greenlift install    (updates the hook entries and the plugin)",
    "  chezmoi update",
    "  restart every Claude Code session",
    "  greenlift orchestrator start",
];

fn migrate(
    layout: &Layout,
    mut journal: Journal,
    repos: &[PathBuf],
    mode: Mode,
    sink: &mut dyn Sink,
) -> Ended {
    if mode == Mode::Apply {
        if let Err(error) = forget_vanished(layout, &mut journal, sink) {
            sink.err(&format!(
                "greenlift migrate: {}: {error}",
                layout.journal.display()
            ));
            return Ended::StepFailed;
        }
    }
    let retry = std::iter::once("greenlift migrate".to_string())
        .chain(
            repos
                .iter()
                .map(|repo| format!("--repo {}", shell_word(&repo.display().to_string()))),
        )
        .chain((mode == Mode::DryRun).then(|| "--dry-run".to_string()))
        .collect::<Vec<_>>()
        .join(" ");
    let (planned, refusals) = plan(layout, &journal, repos, &retry, sink);
    if mode == Mode::DryRun {
        preview(layout, &journal, &planned, sink);
    }
    if !refusals.is_empty() {
        return refuse(&refusals, sink);
    }
    if planned.is_empty() {
        sink.out("nothing to move");
        return Ended::Done;
    }
    if mode == Mode::DryRun {
        return Ended::Done;
    }
    let mut finished = Vec::new();
    for step in planned {
        let name = step.name();
        let step_outcome = set_aside(layout, &step, &retry, sink)
            .and_then(|()| intend(layout, &mut journal, &step))
            .and_then(|entry| {
                apply(layout, &step, &entry)?;
                journal.set(&name, EntryState::Done, None);
                journal.save(&layout.journal)?;
                Ok(entry.values)
            });
        match step_outcome {
            Ok(values) => {
                let (_, past) = verbs(&step);
                sink.out(&format!("{past} {name}: {}", describe(layout, &step)));
                for glob in &values {
                    sink.out(&globs::change_line(glob));
                }
                finished.push(name);
            }
            Err(error) => {
                sink.err(&format!("greenlift migrate: {name} failed: {error}"));
                sink.err(&format!(
                    "greenlift migrate: done before it: {}",
                    if finished.is_empty() {
                        "none".to_string()
                    } else {
                        finished.join(", ")
                    }
                ));
                sink.err("greenlift migrate: resume with `greenlift migrate`, or undo with `greenlift migrate --revert`");
                // A set-aside that failed left no journal entry to revert.
                if journal.entry(&name).is_some() {
                    sink.err(&format!(
                        "greenlift migrate: this step alone: `greenlift migrate --revert {}`",
                        shell_word(&name)
                    ));
                }
                return Ended::StepFailed;
            }
        }
    }
    for line in AFTER {
        sink.out(line);
    }
    Ended::Done
}

/// Before the state-dir step journals its intent: set aside a greenlift
/// state directory made before the migration, so a stop or a failure here
/// leaves no journal entry and a rerun starts from an ordinary machine. A
/// directory there that is no longer scratch (a run wrote to it since the
/// plan) fails the step before it is journalled.
fn set_aside(
    layout: &Layout,
    step: &Step,
    retry: &str,
    sink: &mut dyn Sink,
) -> std::io::Result<()> {
    let new = &layout.new_state;
    if *step != Step::StateDir
        || !steps::is_real_dir(&layout.old_state)
        || std::fs::symlink_metadata(new).is_err()
    {
        return Ok(());
    }
    match stray::judge(new) {
        stray::Found::Scratch => {}
        stray::Found::Held(lock) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                format!(
                    "a greenlift run still holds {}: let it end, then run `{retry}`",
                    lock.display()
                ),
            ))
        }
        stray::Found::Kept => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!(
                    "{} is no longer only what a greenlift run makes, or cannot be read: move it aside, then run `{retry}`",
                    new.display()
                ),
            ))
        }
    }
    let aside = stray::aside(new);
    std::fs::rename(new, &aside).map_err(|error| {
        std::io::Error::new(
            error.kind(),
            format!(
                "setting {} aside to {}: {error}",
                new.display(),
                aside.display()
            ),
        )
    })?;
    sink.out(&stray::line("set aside", new, &aside));
    Ok(())
}

/// The dry run's lines: what each planned step would do.
fn preview(layout: &Layout, journal: &Journal, planned: &[Step], sink: &mut dyn Sink) {
    for step in planned {
        // The set-aside comes first, as in the apply.
        if *step == Step::StateDir && stray::sets_aside(layout) {
            let new = &layout.new_state;
            sink.out(&stray::line("would set aside", new, &stray::aside(new)));
        }
        sink.out(&format!(
            "would {} {}: {}",
            verbs(step).0,
            step.name(),
            describe(layout, step)
        ));
        if let Step::DenyAgents(file) = step {
            // An unreadable file is among the refusals below.
            let current = globs::read(file, &layout.home).unwrap_or_default();
            let recorded = journal
                .entry(&step.name())
                .map(|entry| entry.values.as_slice())
                .unwrap_or_default();
            for glob in globs::records(recorded, &current) {
                sink.out(&globs::change_line(&glob));
            }
        }
    }
}

/// Whether a journalled checkout is known to be gone: `Ok(false)` from the
/// filesystem, never an error (a path that cannot be read, a volume not
/// mounted), which may come back with its refs.
fn known_gone(repo: &Path) -> std::io::Result<bool> {
    repo.try_exists().map(|exists| !exists)
}

/// Drop the journal's unfinished refs steps whose checkout is known to be
/// gone: nothing is left there to finish. A finished one is kept, with the
/// names a revert would need if the checkout comes back.
fn forget_vanished(
    layout: &Layout,
    journal: &mut Journal,
    sink: &mut dyn Sink,
) -> std::io::Result<()> {
    let mut gone = Vec::new();
    for entry in &journal.entries {
        if entry.state == EntryState::Done {
            continue;
        }
        if let Some(Step::Refs(repo)) = Step::parse(&entry.step) {
            let missing = known_gone(&repo).map_err(|error| {
                std::io::Error::new(error.kind(), format!("{}: {error}", repo.display()))
            })?;
            if missing {
                gone.push(entry.step.clone());
            }
        }
    }
    if gone.is_empty() {
        return Ok(());
    }
    for name in &gone {
        sink.err(&format!(
            "greenlift migrate: forgot {name}: the checkout was not found, and the step had not finished"
        ));
        journal.remove(name);
    }
    journal.save(&layout.journal)
}

/// Record a step's intent before it acts, and return the entry. For a refs
/// step the intent holds every name it may move (those recorded by an
/// interrupted run, and those under `refs/relais/` now), so a crash between
/// the transaction and the journal's next write still leaves a revert the
/// names to move back. A `deny-agents` step records its values the same way.
fn intend(layout: &Layout, journal: &mut Journal, step: &Step) -> std::io::Result<Entry> {
    let name = step.name();
    let recorded = journal.entry(&name).cloned();
    let refs = match step {
        Step::Refs(repo) => {
            let mut names = recorded
                .as_ref()
                .map(|e| e.refs.clone())
                .unwrap_or_default();
            for found in steps::old_ref_names(repo)? {
                if !names.contains(&found) {
                    names.push(found);
                }
            }
            names.sort();
            Some(names)
        }
        Step::ConfigDir
        | Step::StateDir
        | Step::Socket
        | Step::Launchd
        | Step::OwnerRecords(_)
        | Step::DenyAgents(_) => None,
    };
    let values = match step {
        Step::DenyAgents(file) => Some(globs::records(
            recorded
                .as_ref()
                .map(|e| e.values.as_slice())
                .unwrap_or_default(),
            &globs::read(file, &layout.home)?,
        )),
        Step::ConfigDir
        | Step::StateDir
        | Step::Socket
        | Step::Refs(_)
        | Step::Launchd
        | Step::OwnerRecords(_) => None,
    };
    journal.set(&name, EntryState::Intended, refs);
    if let Some(values) = values {
        journal.record(&name, values);
    }
    journal.save(&layout.journal)?;
    journal
        .entry(&name)
        .cloned()
        .ok_or_else(|| std::io::Error::other(format!("{name}: its intent was not recorded")))
}

fn apply(layout: &Layout, step: &Step, entry: &Entry) -> std::io::Result<()> {
    match step {
        Step::ConfigDir => steps::move_dir(&layout.old_config, &layout.new_config),
        Step::StateDir => steps::move_dir(&layout.old_state, &layout.new_state),
        Step::Socket => match steps::stale_socket(layout) {
            Some(path) => std::fs::remove_file(&path).map_err(|error| {
                std::io::Error::new(error.kind(), format!("{}: {error}", path.display()))
            }),
            None => Ok(()),
        },
        Step::Refs(repo) => steps::migrate_refs(repo, &entry.refs),
        Step::Launchd => steps::remove_launchd(layout),
        Step::OwnerRecords(dir) => steps::move_dir(&dir.join("relais"), &dir.join("greenlift")),
        Step::DenyAgents(file) => globs::apply(file, &layout.home, &entry.values),
    }
}

// The tests build symlinks and a shell-script `launchctl`, which Windows
// runners cannot: unix only, as the steps they drive are.
#[cfg(all(test, unix))]
mod tests;
