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
mod steps;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use journal::{Entry, EntryState, Journal};
pub use leftovers::not_ready;
pub(crate) use steps::Step;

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

/// The checkouts whose refs move: every repository the ledger's runs name,
/// then each one given, one per git common directory, and the refusals
/// they raise. A path that no longer exists is skipped with a line.
fn checkouts(
    ledger: &Path,
    repos: &[PathBuf],
    sink: &mut dyn Sink,
) -> (Vec<PathBuf>, Vec<Refusal>) {
    let mut refusals = Vec::new();
    let mut named: Vec<PathBuf> = Vec::new();
    if ledger.is_file() {
        match greenlift_ledger::Ledger::open_read_only(ledger).and_then(|l| l.repo_paths()) {
            Ok(paths) => named.extend(paths),
            Err(error) => refusals.push(refusal(
                format!("the ledger {} cannot be read ({error})", ledger.display()),
                "repair or restore it, then run `greenlift migrate`",
            )),
        }
    }
    named.extend(repos.iter().cloned());
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for path in named {
        if !path.exists() {
            sink.err(&format!(
                "greenlift migrate: skipped {}: it no longer exists",
                path.display()
            ));
            continue;
        }
        match steps::common_dir(&path) {
            // The common directory holds the refs every worktree of the
            // checkout shares, and outlives a task worktree's removal.
            Ok(common) => {
                if seen.insert(common.clone()) {
                    out.push(common);
                }
            }
            Err(error) => refusals.push(refusal(
                format!("{} cannot be read as a checkout ({error})", path.display()),
                "fix the checkout, or remove it",
            )),
        }
    }
    (out, refusals)
}

/// Which tool a state directory belongs to.
struct Owner {
    tool: &'static str,
    socket: &'static str,
}

const RELAIS: Owner = Owner {
    tool: "relais",
    socket: steps::OLD_SOCKET,
};

const GREENLIFT: Owner = Owner {
    tool: "greenlift",
    socket: "greenlift.sock",
};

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

/// What may still be at work in a state directory: its orchestrator not
/// stopped, a run that is not over, a live claim, a socket that answers.
/// A launch holds its ticket's claim while it lives, and a host slot is
/// held only by a run that is not over, so both are covered. `retry` is
/// the command to run again once a refusal is fixed.
fn at_work(state: &Path, owner: &Owner, retry: &str) -> Vec<Refusal> {
    let Owner { tool, socket } = owner;
    let mut refusals = Vec::new();
    if !steps::is_real_dir(state) {
        return refusals;
    }
    if greenlift_programme::programme::orchestrator::stopped(state).is_none() {
        refusals.push(refusal(
            format!(
                "the {tool} orchestrator is not stopped ({})",
                state.display()
            ),
            format!("run `{tool} orchestrator stop`, and wait for its sessions to end"),
        ));
    }
    let ledger = state.join(greenlift_core::paths::LEDGER_FILE);
    if ledger.is_file() {
        match greenlift_ledger::Ledger::open_read_only(&ledger).and_then(|l| l.non_terminal_runs())
        {
            Ok(runs) if !runs.is_empty() => {
                let shown: Vec<String> = runs
                    .iter()
                    .take(5)
                    .map(|(id, state)| format!("{} ({state:?})", id.as_str()))
                    .collect();
                refusals.push(refusal(
                    format!(
                        "{} run(s) are not over: {}{}",
                        runs.len(),
                        shown.join(", "),
                        if runs.len() > 5 { ", …" } else { "" }
                    ),
                    format!(
                        "let each end, or settle it with `{tool} resume <run>`, then run `{retry}`"
                    ),
                ));
            }
            Ok(_) => {}
            Err(error) => refusals.push(refusal(
                format!("the ledger {} cannot be read ({error})", ledger.display()),
                format!("repair or restore it, then run `{retry}`"),
            )),
        }
    }
    let now = greenlift_programme::programme::claim::store::now_unix();
    match greenlift_programme::programme::claim::store::Store::in_state_dir(state)
        .live_work_sessions(now)
    {
        Ok(sessions) if !sessions.is_empty() => refusals.push(refusal(
            format!(
                "{} session(s) hold a ticket claim: {}",
                sessions.len(),
                sessions.into_iter().collect::<Vec<_>>().join(", ")
            ),
            format!("let those sessions end (their claims lapse), then run `{retry}`"),
        )),
        Ok(_) => {}
        Err(error) => refusals.push(refusal(
            format!(
                "the claims under {} cannot be read ({error})",
                state.display()
            ),
            format!("repair them, then run `{retry}`"),
        )),
    }
    let socket = state.join(socket);
    if steps::socket_answers(&socket) {
        refusals.push(refusal(
            format!("a process answers on {}", socket.display()),
            format!("stop it with `{tool} coordinator stop`, then run `{retry}`"),
        ));
    }
    refusals
}

/// The state directory relais's processes write to now: its own while it
/// is real, else the greenlift one an interrupted migrate moved it to
/// (relais still reaches it through the symlink).
fn relais_state(layout: &Layout) -> &Path {
    if steps::is_real_dir(&layout.old_state) {
        &layout.old_state
    } else {
        &layout.new_state
    }
}

/// A dead run's in-place marker under the checkout's git directories: the
/// run's lease would no longer be seen once the names change.
fn inplace_markers(common: &Path) -> Vec<PathBuf> {
    let git_dirs = std::iter::once(common.to_path_buf()).chain(
        greenlift_core::paths::list_dir(&common.join("worktrees"))
            .into_iter()
            .filter(|dir| dir.is_dir()),
    );
    git_dirs
        .flat_map(|dir| greenlift_core::paths::list_dir(&dir.join("relais-inplace")))
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect()
}

fn done(journal: &Journal, step: &Step) -> bool {
    journal
        .entry(&step.name())
        .is_some_and(|entry| entry.state == EntryState::Done)
}

/// Every step a migrate would take now, in order, with the refusals that
/// stop it. A step the journal holds unfinished is always planned, so a
/// rerun finishes it whatever the disk now shows.
fn plan(
    layout: &Layout,
    journal: &Journal,
    repos: &[PathBuf],
    retry: &str,
    sink: &mut dyn Sink,
) -> (Vec<Step>, Vec<Refusal>) {
    let mut refusals = Vec::new();
    let mut planned = Vec::new();
    for step in [Step::ConfigDir, Step::StateDir] {
        plan_dir(layout, journal, step, &mut planned, &mut refusals);
    }
    if !done(journal, &Step::Socket)
        && (steps::stale_socket(layout).is_some() || journal.entry(&Step::Socket.name()).is_some())
    {
        planned.push(Step::Socket);
    }
    let ledger = relais_state(layout).join(greenlift_core::paths::LEDGER_FILE);
    let journalled_repos = journal
        .entries
        .iter()
        .filter(|entry| entry.state != EntryState::Done)
        .filter_map(|entry| match Step::parse(&entry.step) {
            Some(Step::Refs(repo)) => Some(repo),
            _ => None,
        });
    let wanted: Vec<PathBuf> = repos.iter().cloned().chain(journalled_repos).collect();
    let (found, mut found_refusals) = checkouts(&ledger, &wanted, sink);
    refusals.append(&mut found_refusals);
    for repo in found {
        let step = Step::Refs(repo.clone());
        if done(journal, &step) {
            continue;
        }
        let Ok(common) = steps::common_dir(&repo) else {
            continue;
        };
        for marker in inplace_markers(&common) {
            refusals.push(refusal(
                format!("an in-place run's marker is left at {}", marker.display()),
                format!("settle that run with `relais resume` in {}", repo.display()),
            ));
        }
        let (old, new) = match (
            steps::refs_under(&repo, steps::OLD_REFS),
            steps::refs_under(&repo, steps::NEW_REFS),
        ) {
            (Ok(old), Ok(new)) => (old, new),
            (Err(error), _) | (_, Err(error)) => {
                refusals.push(refusal(
                    format!("the refs of {} cannot be read ({error})", repo.display()),
                    "fix the checkout, or remove it",
                ));
                continue;
            }
        };
        for (name, sha) in &old {
            if new.iter().any(|(other, at)| other == name && at != sha) {
                refusals.push(refusal(
                    format!(
                        "{}{name} and {}{name} differ in {}",
                        steps::OLD_REFS,
                        steps::NEW_REFS,
                        repo.display()
                    ),
                    format!(
                        "delete the one that is not wanted, with `git update-ref -d` in {}",
                        repo.display()
                    ),
                ));
            }
        }
        if !old.is_empty() || journal.entry(&step.name()).is_some() {
            planned.push(step);
        }
    }
    if !done(journal, &Step::Launchd)
        && (steps::old_plist(layout).is_some() || journal.entry(&Step::Launchd.name()).is_some())
    {
        planned.push(Step::Launchd);
    }
    for step in leftovers::owner_steps(layout, journal) {
        plan_dir(layout, journal, step, &mut planned, &mut refusals);
    }
    let (mut glob_steps, mut glob_refusals) = leftovers::plan_globs(layout, journal);
    planned.append(&mut glob_steps);
    refusals.append(&mut glob_refusals);
    // relais may be at work only where there is something left to move:
    // on a migrated machine, greenlift's own live state is not relais's.
    if !planned.is_empty() {
        // Once the state directory moved, what runs on it is greenlift.
        let owner = if done(journal, &Step::StateDir) {
            &GREENLIFT
        } else {
            &RELAIS
        };
        let mut live = at_work(relais_state(layout), owner, retry);
        live.append(&mut refusals);
        refusals = live;
    }
    (planned, refusals)
}

/// The old and new directory of a step that moves one.
fn dirs(layout: &Layout, step: &Step) -> Option<(PathBuf, PathBuf)> {
    match step {
        Step::ConfigDir => Some((layout.old_config.clone(), layout.new_config.clone())),
        Step::StateDir => Some((layout.old_state.clone(), layout.new_state.clone())),
        Step::OwnerRecords(dir) => Some((dir.join("relais"), dir.join("greenlift"))),
        Step::Socket | Step::Refs(_) | Step::Launchd | Step::DenyAgents(_) => None,
    }
}

/// Plan one directory's move, or refuse it.
fn plan_dir(
    layout: &Layout,
    journal: &Journal,
    step: Step,
    planned: &mut Vec<Step>,
    refusals: &mut Vec<Refusal>,
) {
    let Some((old, new)) = dirs(layout, &step) else {
        return;
    };
    let journalled = journal.entry(&step.name()).is_some();
    if journalled && steps::is_real_dir(&old) && steps::is_real_dir(&new) {
        refusals.push(leftovers::both_directories(&old, &new));
    }
    if done(journal, &step) || (!steps::is_real_dir(&old) && !journalled) {
        return;
    }
    if !journalled && (new.exists() || steps::is_symlink(&new)) {
        refusals.push(refusal(
            format!("{} already exists beside {}", new.display(), old.display()),
            format!(
                "greenlift ran before the migration and made {}: move it aside, or remove it if it holds nothing you need",
                new.display()
            ),
        ));
    }
    planned.push(step);
}

/// What a step moves.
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
        Step::Refs(repo) => format!(
            "{}* -> {}* in {}",
            steps::OLD_REFS,
            steps::NEW_REFS,
            repo.display()
        ),
        Step::Launchd => format!(
            "{} booted out, {} set aside",
            steps::OLD_LABEL,
            layout.plist.display()
        ),
        Step::OwnerRecords(dir) => format!(
            "{} -> {} (symlink left)",
            dir.join("relais").display(),
            dir.join("greenlift").display()
        ),
        Step::DenyAgents(file) => format!("relais globs -> greenlift globs in {}", file.display()),
    }
}

/// What undoing a step does.
fn describe_revert(layout: &Layout, step: &Step) -> String {
    match step {
        Step::ConfigDir => format!(
            "{} -> {} (symlink removed)",
            layout.new_config.display(),
            layout.old_config.display()
        ),
        Step::StateDir => format!(
            "{} -> {} (symlink removed)",
            layout.new_state.display(),
            layout.old_state.display()
        ),
        Step::Socket => "nothing to put back (a stale socket holds nothing)".into(),
        Step::Refs(repo) => format!(
            "the recorded {}* -> {}* in {}",
            steps::NEW_REFS,
            steps::OLD_REFS,
            repo.display()
        ),
        Step::Launchd => format!(
            "{} put back and {} bootstrapped",
            layout.plist.display(),
            steps::OLD_LABEL
        ),
        Step::OwnerRecords(dir) => format!(
            "{} -> {} (symlink removed)",
            dir.join("greenlift").display(),
            dir.join("relais").display()
        ),
        Step::DenyAgents(file) => {
            format!("the recorded globs put back in {}", file.display())
        }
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
        for step in &planned {
            sink.out(&format!(
                "would move {}: {}",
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
        let result = intend(layout, &mut journal, &step).and_then(|entry| {
            apply(layout, &step, &entry)?;
            journal.set(&name, EntryState::Done, None);
            journal.save(&layout.journal)?;
            Ok(entry.values)
        });
        match result {
            Ok(values) => {
                sink.out(&format!("moved {name}: {}", describe(layout, &step)));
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
                sink.err(&format!(
                    "greenlift migrate: this step alone: `greenlift migrate --revert {}`",
                    shell_word(&name)
                ));
                return Ended::StepFailed;
            }
        }
    }
    for line in AFTER {
        sink.out(line);
    }
    Ended::Done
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
        _ => None,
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

/// Undo a step, returning the lines that say what it did to each value.
fn unapply(layout: &Layout, step: &Step, entry: &Entry) -> std::io::Result<Vec<String>> {
    match step {
        Step::ConfigDir => steps::unmove_dir(&layout.old_config, &layout.new_config)?,
        Step::StateDir => steps::unmove_dir(&layout.old_state, &layout.new_state)?,
        Step::Socket => {}
        Step::Refs(repo) => steps::revert_refs(repo, &entry.refs)?,
        Step::Launchd => steps::restore_launchd(layout)?,
        Step::OwnerRecords(dir) => steps::unmove_dir(&dir.join("relais"), &dir.join("greenlift"))?,
        Step::DenyAgents(file) => {
            let done = globs::revert(file, &layout.home, &entry.values)?;
            return Ok(done.iter().map(globs::undo_line).collect());
        }
    }
    Ok(Vec::new())
}

const REVERT_WARNING: [&str; 2] = [
    "greenlift migrate: a revert is safe only before greenlift's first run on",
    "  the moved state: relais 0.125.0 may not read what greenlift wrote since",
];

fn revert(
    layout: &Layout,
    mut journal: Journal,
    names: &[String],
    mode: Mode,
    sink: &mut dyn Sink,
) -> Ended {
    let recorded: Vec<String> = journal
        .entries
        .iter()
        .map(|entry| entry.step.clone())
        .collect();
    let unknown: Vec<&String> = names
        .iter()
        .filter(|name| !recorded.contains(name))
        .collect();
    if !unknown.is_empty() {
        for name in unknown {
            sink.err(&format!(
                "greenlift migrate: --revert {name}: no such recorded step"
            ));
        }
        sink.err(&format!(
            "greenlift migrate: recorded steps: {}",
            if recorded.is_empty() {
                "none".to_string()
            } else {
                recorded.join(", ")
            }
        ));
        return Ended::Usage;
    }
    // Journal::load proved every recorded name parses.
    let chosen: Vec<Step> = recorded
        .iter()
        .rev()
        .filter(|name| names.is_empty() || names.contains(name))
        .filter_map(|name| Step::parse(name))
        .collect();
    if chosen.is_empty() {
        sink.out("nothing to revert");
        return Ended::Done;
    }
    let dry = (mode == Mode::DryRun).then(|| "--dry-run".to_string());
    let retry = std::iter::once("greenlift migrate --revert".to_string())
        .chain(names.iter().map(|name| shell_word(name)))
        .chain(dry)
        .collect::<Vec<_>>()
        .join(" ");
    let mut refusals = at_work(&layout.new_state, &GREENLIFT, &retry);
    refusals.extend(leftovers::revert_refusals(layout, &chosen));
    if !refusals.is_empty() {
        return refuse(&refusals, sink);
    }
    for line in REVERT_WARNING {
        sink.err(line);
    }
    for step in &chosen {
        let name = step.name();
        if let Step::Refs(repo) = step {
            match known_gone(repo) {
                Ok(false) => {}
                Ok(true) => {
                    sink.err(&format!(
                        "greenlift migrate: skipped {name}: the checkout was not found; the step stays in the journal for when it is back"
                    ));
                    continue;
                }
                Err(error) => {
                    sink.err(&format!(
                        "greenlift migrate: --revert {name}: {}: {error}",
                        repo.display()
                    ));
                    return Ended::StepFailed;
                }
            }
        }
        // Every chosen name is a journalled one.
        let Some(entry) = journal.entry(&name).cloned() else {
            continue;
        };
        if mode == Mode::DryRun {
            sink.out(&format!(
                "would revert {name}: {}",
                describe_revert(layout, step)
            ));
            if let Step::DenyAgents(file) = step {
                // An unreadable file was refused above.
                let current = globs::read(file, &layout.home).unwrap_or_default();
                for undo in globs::undos(&entry.values, &current) {
                    sink.out(&globs::undo_line(&undo));
                }
            }
            continue;
        }
        journal.set(&name, EntryState::RevertIntended, None);
        let result = journal
            .save(&layout.journal)
            .and_then(|()| unapply(layout, step, &entry))
            .and_then(|lines| {
                journal.remove(&name);
                journal.save(&layout.journal)?;
                Ok(lines)
            });
        match result {
            Ok(lines) => {
                sink.out(&format!(
                    "reverted {name}: {}",
                    describe_revert(layout, step)
                ));
                for line in lines {
                    sink.out(&line);
                }
            }
            Err(error) => {
                sink.err(&format!(
                    "greenlift migrate: --revert {name} failed: {error}"
                ));
                sink.err(&format!(
                    "greenlift migrate: run `greenlift migrate --revert {}` again to finish it",
                    shell_word(&name)
                ));
                return Ended::StepFailed;
            }
        }
    }
    if mode == Mode::Apply && journal.entries.is_empty() {
        if let Err(error) = std::fs::remove_file(&layout.journal) {
            if error.kind() != std::io::ErrorKind::NotFound {
                sink.err(&format!(
                    "greenlift migrate: {}: {error}",
                    layout.journal.display()
                ));
            }
        }
    }
    Ended::Done
}

// The tests build symlinks and a shell-script `launchctl`, which Windows
// runners cannot: unix only, as the steps they drive are.
#[cfg(all(test, unix))]
mod tests;
