//! `greenlift migrate`: move one machine from relais's names to greenlift's
//! (the rename window's step 2, relais-modularise t34). Under a lock, it
//! moves the config and state directories (a symlink left at each old
//! path), removes a stale socket, renames every checkout's `refs/relais/*`
//! to `refs/greenlift/*` and sets relais's launchd job aside. It refuses,
//! moving nothing, while relais may still be at work, naming each fix. Each
//! step is journalled before and after it acts, so a stopped run is
//! finished by the next one, and `--revert [<step>…]` undoes steps by name.

mod journal;
mod steps;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use journal::{EntryState, Journal};
pub(crate) use steps::Step;

/// Where the migration reads and writes, all under one home directory.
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
}

impl Layout {
    /// The layout under `home`, with this machine's `launchctl`
    /// (`GREENLIFT_LAUNCHCTL` replaces it, as for `install`).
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
        }
    }
}

/// What the person asked for.
#[derive(Debug, Clone, Default)]
pub struct Request {
    pub dry_run: bool,
    /// `None`: migrate. `Some([])`: revert every recorded step.
    /// `Some(names)`: revert those.
    pub revert: Option<Vec<String>>,
    pub repos: Vec<PathBuf>,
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
pub struct Refusal {
    pub cause: String,
    pub fix: String,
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
    match &request.revert {
        Some(names) => revert(layout, journal, names, request.dry_run, sink),
        None => migrate(layout, journal, &request.repos, request.dry_run, sink),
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
/// then each `--repo`, one per git common directory. A ledger path that no
/// longer exists is skipped with a line; a `--repo` that does not is a
/// refusal.
fn checkouts(
    ledger: Option<&Path>,
    repos: &[PathBuf],
    sink: &mut dyn Sink,
    refusals: &mut Vec<Refusal>,
) -> Vec<PathBuf> {
    let mut named: Vec<(PathBuf, bool)> = Vec::new();
    if let Some(ledger) = ledger.filter(|path| path.is_file()) {
        match ledger_repos(ledger) {
            Ok(paths) => named.extend(paths.into_iter().map(|path| (path, false))),
            Err(error) => refusals.push(refusal(
                format!("the ledger {} cannot be read ({error})", ledger.display()),
                "repair or restore it, then run greenlift migrate again",
            )),
        }
    }
    named.extend(repos.iter().map(|path| (path.clone(), true)));
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (path, explicit) in named {
        if !path.exists() {
            if explicit {
                refusals.push(refusal(
                    format!("--repo {} does not exist", path.display()),
                    "name an existing checkout",
                ));
            } else {
                sink.err(&format!(
                    "greenlift migrate: skipped {}: the ledger names it, and it no longer exists",
                    path.display()
                ));
            }
            continue;
        }
        match steps::common_dir(&path) {
            Ok(common) => {
                if seen.insert(common) {
                    out.push(path);
                }
            }
            Err(error) => refusals.push(refusal(
                format!("{} cannot be read as a checkout ({error})", path.display()),
                "fix the checkout, or remove it",
            )),
        }
    }
    out
}

/// The distinct repositories the ledger's runs name, read only.
fn ledger_repos(ledger: &Path) -> rusqlite::Result<Vec<PathBuf>> {
    let conn = rusqlite::Connection::open_with_flags(
        ledger,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut statement = conn.prepare("SELECT DISTINCT repo_path FROM runs ORDER BY repo_path")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    rows.map(|row| row.map(PathBuf::from)).collect()
}

/// What may still be at work in a state directory: its orchestrator not
/// stopped, a run that is not over, a live claim, a socket that answers.
/// `tool` names the binary whose commands fix it.
fn at_work(state: &Path, socket: &str, tool: &str) -> Vec<Refusal> {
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
                    format!("let each end, or settle it with `{tool} resume <run>`"),
                ));
            }
            Ok(_) => {}
            Err(error) => refusals.push(refusal(
                format!("the ledger {} cannot be read ({error})", ledger.display()),
                "repair or restore it, then run greenlift migrate again",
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
            "let those sessions end (their claims lapse), then run greenlift migrate again",
        )),
        Ok(_) => {}
        Err(error) => refusals.push(refusal(
            format!(
                "the claims under {} cannot be read ({error})",
                state.display()
            ),
            "repair them, then run greenlift migrate again",
        )),
    }
    let socket = state.join(socket);
    if steps::socket_answers(&socket) {
        refusals.push(refusal(
            format!("a process answers on {}", socket.display()),
            format!("stop it (`{tool} coordinator` holds it), then run greenlift migrate again"),
        ));
    }
    refusals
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

/// Every step a migrate would take now, in order, with the refusals that
/// stop it.
fn plan(
    layout: &Layout,
    journal: &Journal,
    repos: &[PathBuf],
    sink: &mut dyn Sink,
) -> (Vec<(Step, Vec<String>)>, Vec<Refusal>) {
    let mut refusals = at_work(&layout.old_state, steps::OLD_SOCKET, "relais");
    let mut planned = Vec::new();
    for (step, old, new) in [
        (Step::ConfigDir, &layout.old_config, &layout.new_config),
        (Step::StateDir, &layout.old_state, &layout.new_state),
    ] {
        let entry = journal.entry(&step.name());
        if entry.is_some_and(|entry| entry.state == EntryState::Done) {
            continue;
        }
        let pending = steps::is_real_dir(old) || (entry.is_some() && steps::is_real_dir(new));
        if !pending {
            continue;
        }
        if entry.is_none() && (new.exists() || steps::is_symlink(new)) {
            refusals.push(refusal(
                format!("{} already exists beside {}", new.display(), old.display()),
                format!(
                    "greenlift ran before the migration and made {}: move it aside, or remove it if it holds nothing you need",
                    new.display()
                ),
            ));
        }
        planned.push((step, Vec::new()));
    }
    let socket_done = journal
        .entry(&Step::Socket.name())
        .is_some_and(|entry| entry.state == EntryState::Done);
    if !socket_done && steps::stale_socket(layout).is_some() {
        planned.push((Step::Socket, Vec::new()));
    }
    let ledger_dir = if steps::is_real_dir(&layout.old_state) {
        &layout.old_state
    } else {
        &layout.new_state
    };
    let ledger = ledger_dir.join(greenlift_core::paths::LEDGER_FILE);
    for repo in checkouts(Some(&ledger), repos, sink, &mut refusals) {
        let step = Step::Refs(repo.clone());
        let entry = journal.entry(&step.name());
        if entry.is_some_and(|entry| entry.state == EntryState::Done) {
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
        if !old.is_empty() || entry.is_some() {
            planned.push((
                step,
                entry.map(|entry| entry.refs.clone()).unwrap_or_default(),
            ));
        }
    }
    let launchd_done = journal
        .entry(&Step::Launchd.name())
        .is_some_and(|entry| entry.state == EntryState::Done);
    if !launchd_done && (steps::old_plist(layout).is_some() || journal.entry("launchd").is_some()) {
        planned.push((Step::Launchd, Vec::new()));
    }
    (planned, refusals)
}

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
        Step::Socket => "remove the stale relais.sock (one-way: it held nothing)".into(),
        Step::Refs(repo) => format!(
            "{}* -> {}* in {}",
            steps::OLD_REFS,
            steps::NEW_REFS,
            repo.display()
        ),
        Step::Launchd => format!(
            "boot out {} and set {} aside",
            steps::OLD_LABEL,
            layout.plist.display()
        ),
    }
}

const AFTER: &str = "not done by migrate: `greenlift install` (rewrites the `relais hook` entries and replaces the relais plugin), `chezmoi apply`, restarting every Claude Code session, `greenlift orchestrator start`";

fn migrate(
    layout: &Layout,
    mut journal: Journal,
    repos: &[PathBuf],
    dry_run: bool,
    sink: &mut dyn Sink,
) -> Ended {
    let (planned, refusals) = plan(layout, &journal, repos, sink);
    if !refusals.is_empty() {
        for (step, _) in &planned {
            sink.out(&format!(
                "would move {}: {}",
                step.name(),
                describe(layout, step)
            ));
        }
        return refuse(&refusals, sink);
    }
    if planned.is_empty() {
        sink.out("nothing to move");
        return Ended::Done;
    }
    if dry_run {
        for (step, _) in &planned {
            sink.out(&format!(
                "would move {}: {}",
                step.name(),
                describe(layout, step)
            ));
        }
        return Ended::Done;
    }
    let mut done = Vec::new();
    for (step, recorded) in planned {
        let name = step.name();
        journal.set(&name, EntryState::Intended, None);
        let result = journal
            .save(&layout.journal)
            .and_then(|()| apply(layout, &step, &recorded))
            .and_then(|refs| {
                journal.set(&name, EntryState::Done, refs);
                journal.save(&layout.journal)
            });
        match result {
            Ok(()) => {
                sink.out(&format!("moved {name}: {}", describe(layout, &step)));
                done.push(name);
            }
            Err(error) => {
                sink.err(&format!("greenlift migrate: {name} failed: {error}"));
                sink.err(&format!(
                    "greenlift migrate: done before it: {}",
                    if done.is_empty() {
                        "none".to_string()
                    } else {
                        done.join(", ")
                    }
                ));
                sink.err(
                    "greenlift migrate: resume with `greenlift migrate`, or undo with `greenlift migrate --revert`",
                );
                return Ended::StepFailed;
            }
        }
    }
    sink.out(AFTER);
    Ended::Done
}

fn apply(
    layout: &Layout,
    step: &Step,
    recorded: &[String],
) -> std::io::Result<Option<Vec<String>>> {
    match step {
        Step::ConfigDir => steps::move_dir(&layout.old_config, &layout.new_config).map(|()| None),
        Step::StateDir => steps::move_dir(&layout.old_state, &layout.new_state).map(|()| None),
        Step::Socket => match steps::stale_socket(layout) {
            Some(path) => std::fs::remove_file(path).map(|()| None),
            None => Ok(None),
        },
        Step::Refs(repo) => steps::migrate_refs(repo, recorded).map(Some),
        Step::Launchd => steps::remove_launchd(layout).map(|()| None),
    }
}

fn unapply(layout: &Layout, step: &Step, refs: &[String]) -> std::io::Result<()> {
    match step {
        Step::ConfigDir => steps::unmove_dir(&layout.old_config, &layout.new_config),
        Step::StateDir => steps::unmove_dir(&layout.old_state, &layout.new_state),
        Step::Socket => Ok(()),
        Step::Refs(repo) => steps::revert_refs(repo, refs).map(|_| ()),
        Step::Launchd => steps::restore_launchd(layout),
    }
}

fn revert(
    layout: &Layout,
    mut journal: Journal,
    names: &[String],
    dry_run: bool,
    sink: &mut dyn Sink,
) -> Ended {
    let recorded: Vec<String> = journal
        .entries
        .iter()
        .map(|entry| entry.step.clone())
        .collect();
    let unknown: Vec<&String> = names
        .iter()
        .filter(|name| Step::parse(name).is_none() || !recorded.contains(name))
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
    let chosen: Vec<String> = recorded
        .iter()
        .rev()
        .filter(|name| names.is_empty() || names.contains(name))
        .cloned()
        .collect();
    if chosen.is_empty() {
        sink.out("nothing to revert");
        return Ended::Done;
    }
    let refusals = at_work(&layout.new_state, "greenlift.sock", "greenlift");
    if !refusals.is_empty() {
        return refuse(&refusals, sink);
    }
    for name in &chosen {
        let step = Step::parse(name).expect("recorded names parse");
        if dry_run {
            sink.out(&format!("would revert {name}: {}", describe(layout, &step)));
            continue;
        }
        let refs = journal
            .entry(name)
            .map(|entry| entry.refs.clone())
            .unwrap_or_default();
        journal.set(name, EntryState::RevertIntended, None);
        let result = journal
            .save(&layout.journal)
            .and_then(|()| unapply(layout, &step, &refs))
            .and_then(|()| {
                journal.remove(name);
                journal.save(&layout.journal)
            });
        match result {
            Ok(()) if step == Step::Socket => {
                sink.out("reverted socket: nothing to put back (a stale socket holds nothing)")
            }
            Ok(()) => sink.out(&format!("reverted {name}")),
            Err(error) => {
                sink.err(&format!(
                    "greenlift migrate: --revert {name} failed: {error}"
                ));
                sink.err("greenlift migrate: run `greenlift migrate --revert` again to finish it");
                return Ended::StepFailed;
            }
        }
    }
    if journal.entries.is_empty() {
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

/// What the migration still owes this machine, when it owes something: the
/// relais directories are not migrated, or a migration stopped part-way.
/// `doctor` reports it. Nothing refuses on it: a check that reads the
/// person's real home would refuse this repository's own tests on the one
/// machine that still holds relais's state, and a greenlift directory made
/// before the migration is already a refusal of `migrate`, naming its fix.
pub fn not_ready(layout: &Layout) -> Option<String> {
    if let Some(entry) = Journal::load(&layout.journal)
        .ok()
        .as_ref()
        .and_then(Journal::unfinished)
    {
        return Some(format!(
            "migration unfinished at {}: run `greenlift migrate` to finish it, or `greenlift migrate --revert` to undo it",
            entry.step
        ));
    }
    let pending: Vec<String> = [
        (&layout.old_config, &layout.new_config),
        (&layout.old_state, &layout.new_state),
    ]
    .into_iter()
    .filter(|(old, new)| steps::is_real_dir(old) && !new.exists())
    .map(|(old, _)| old.display().to_string())
    .collect();
    (!pending.is_empty()).then(|| {
        format!(
            "relais state not migrated ({}): run `greenlift migrate --dry-run`, then `greenlift migrate`",
            pending.join(", ")
        )
    })
}

#[cfg(test)]
mod tests;
