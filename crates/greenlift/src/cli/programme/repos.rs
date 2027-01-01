//! `greenlift programme repos` (t71): the repositories greenlift keeps, removes to
//! make room and clones back; and the clones a drive or a launch makes
//! before it starts what needs them.

use crate::cli::ctx::say;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use greenlift_core::disk::DiskProbe;
use greenlift_core::procs::interrupt;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::par::par_map;
use greenlift_programme::programme::repos::clone;
use greenlift_programme::programme::repos::{
    clone_command, Absent, Entry, Held, Listing, Repos, Tried,
};
use greenlift_programme::programme::{load, orchestrator};
use serde_json::json;

use super::{default_root, now_unix, print_stdout, CliError, CliOutcome, Fetch, Format};

/// How often origin is asked whether a removed repository moved.
const ASK_EVERY_SECS: i64 = 5 * 60;

/// How long a person's start waits for repository locks, over all of them.
const REPOSITORY_WAIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

fn io_error(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> CliError {
    CliError::Operational {
        operation: "programme repos",
        cause: cause.into(),
    }
}

/// Why a repository is not there for what needs it.
pub(super) enum Unmet {
    /// Something else holds its lock.
    InUse(PathBuf),
    /// Its clone had no turn: another one is running, or greenlift stops.
    Later(PathBuf, String),
    /// Its last clone failed a short while ago.
    Waits(PathBuf, String),
    /// Whether it is there could not be told.
    Unread(PathBuf, String),
    Failed(PathBuf, String),
}

impl Unmet {
    /// Whether something was tried now and failed.
    pub(super) fn failed(&self) -> bool {
        match self {
            Self::Unread(..) | Self::Failed(..) => true,
            Self::InUse(_) | Self::Later(..) | Self::Waits(..) => false,
        }
    }

    /// Whether the same launch may pass when asked again in a moment.
    pub(super) fn may_free_soon(&self) -> bool {
        match self {
            Self::InUse(_) | Self::Later(..) => true,
            Self::Waits(..) | Self::Unread(..) | Self::Failed(..) => false,
        }
    }

    pub(super) fn line(&self) -> String {
        match self {
            Self::InUse(path) => format!(
                "{} is in use by a removal or another start; try again shortly",
                name_of(path)
            ),
            Self::Later(path, why) => {
                format!("clone of {} waits: {why}; try again shortly", name_of(path))
            }
            Self::Waits(path, why) => format!(
                "clone of {} waits: {why}; to clone it now: {}",
                name_of(path),
                clone_command(path)
            ),
            Self::Unread(path, why) => format!(
                "could not check {}: {why}; try again, or see: greenlift programme repos",
                name_of(path)
            ),
            Self::Failed(path, why) => format!(
                "clone of {} failed: {why}; retry: {}",
                name_of(path),
                clone_command(path)
            ),
        }
    }
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The repositories held for a start.
#[derive(Default)]
pub(super) struct Brought {
    pub(super) locks: Vec<Held>,
    /// Another one held a lock: what was read before may be out of date.
    pub(super) waited: bool,
}

/// How a wait for one repository ended.
struct Turn {
    /// `None` when another one still holds the lock.
    held: Option<Held>,
    /// What is left of the time to wait.
    left: Duration,
}

/// Locks the repository at `path`, polling for at most `left` while another
/// holds it. `waiting` is called once, with the time left, when there is a
/// wait. A pending `SIGINT` or `SIGTERM` ends it; the caller defers them.
fn hold_waiting(
    repos: &Repos,
    path: &Path,
    left: Duration,
    waiting: &mut dyn FnMut(Duration),
) -> std::io::Result<Turn> {
    let began = Instant::now();
    let mut said = false;
    let held = loop {
        if let Some(held) = repos.hold(path)? {
            break Some(held);
        }
        if interrupt::pending().is_some() || began.elapsed() >= left {
            break None;
        }
        if !said {
            said = true;
            waiting(left);
        }
        std::thread::sleep(POLL);
    };
    let spent = if said {
        began.elapsed()
    } else {
        Duration::ZERO
    };
    Ok(Turn {
        held,
        left: left.saturating_sub(spent),
    })
}

/// Who asks for a clone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Asker {
    /// The drive waits after a failure, and makes room first. It never
    /// waits for a lock.
    Drive,
    /// A person tries now, and makes room themselves. A start waits for a
    /// repository another one holds.
    Person,
}

/// The clones of one root.
pub(super) struct Cloner<'a> {
    pub(super) repos: Repos,
    state_dir: PathBuf,
    root: PathBuf,
    disk: (&'a dyn DiskProbe, u64),
    asker: Asker,
}

impl<'a> Cloner<'a> {
    pub(super) fn new(
        state_dir: &Path,
        root: &Path,
        disk: (&'a dyn DiskProbe, u64),
        asker: Asker,
    ) -> Self {
        Self {
            repos: Repos::in_state_dir(state_dir),
            state_dir: state_dir.to_path_buf(),
            // The list keys a checkout by its canonical path.
            root: std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            disk,
            asker,
        }
    }

    /// Locks each repository of `names` and clones back the removed ones.
    /// The locks keep a removal away until the caller drops them.
    pub(super) fn bring_back(&self, names: &[String]) -> Result<Vec<Held>, Unmet> {
        self.bring_back_waiting(names).map(|brought| brought.locks)
    }

    /// [`Cloner::bring_back`], saying whether a lock was waited for.
    pub(super) fn bring_back_waiting(&self, names: &[String]) -> Result<Brought, Unmet> {
        let wait = match self.asker {
            Asker::Drive => Duration::ZERO,
            Asker::Person => REPOSITORY_WAIT,
        };
        let mut names = names.to_vec();
        // One order for every caller, so two never wait on each other.
        names.sort();
        names.dedup();
        let mut locks = Vec::new();
        let mut left = wait;
        let mut waited = false;
        for name in names {
            let path = self.root.join(&name);
            let unread = |error: std::io::Error| Unmet::Unread(path.clone(), error.to_string());
            let turn = hold_waiting(&self.repos, &path, left, &mut |left| {
                waited = true;
                say(format_args!(
                    "greenlift: {name} is in use by a removal or another start; waiting up to {} s",
                    left.as_millis().div_ceil(1000)
                ));
            })
            .map_err(unread)?;
            left = turn.left;
            let held = turn.held.ok_or_else(|| Unmet::InUse(path.clone()))?;
            let absent = self
                .repos
                .absent(&self.root)
                .map_err(unread)?
                .into_iter()
                .find(|absent| absent.name == name);
            if let Some(absent) = absent {
                self.clone_one(&held, &absent)?;
            }
            locks.push(held);
        }
        Ok(Brought { locks, waited })
    }

    /// Clones `absent` back, saying so on stderr, and records a failure.
    fn clone_one(&self, held: &Held, absent: &Absent) -> Result<(), Unmet> {
        let now = now_unix();
        if self.asker == Asker::Drive {
            if let Some(failure) = absent.failure.as_ref().filter(|one| one.waits(now)) {
                let minutes = (failure.retry_at() - now).div_euclid(60) + 1;
                let why = format!("{} (next try in {minutes} min)", failure.why);
                return Err(Unmet::Waits(absent.path.clone(), why));
            }
            self.make_room(absent);
        }
        if interrupt::pending().is_some() {
            return Err(Unmet::Later(absent.path.clone(), "interrupted".into()));
        }
        say(format_args!("greenlift: cloning {}", absent.name));
        let started = std::time::Instant::now();
        match clone::clone_back(&self.repos, held, absent, self.disk) {
            Ok(()) => {
                say(format_args!(
                    "greenlift: cloned {} in {}s",
                    absent.name,
                    started.elapsed().as_secs()
                ));
                Ok(())
            }
            Err(error) => {
                let why = error.to_string();
                if !error.counts() {
                    return Err(Unmet::Later(absent.path.clone(), why));
                }
                self.record_failure(absent, (Tried::Clone, &why), now);
                Err(Unmet::Failed(absent.path.clone(), why))
            }
        }
    }

    /// Frees what the clone needs above the floor, when that is short.
    fn make_room(&self, absent: &Absent) {
        let (probe, floor) = self.disk;
        let needed = floor.saturating_add(clone::needed(&absent.removed));
        let short = greenlift_programme::programme::disk_floor::check(
            probe,
            std::slice::from_ref(&self.root),
            needed,
        );
        if short.is_some() {
            super::reclaim::reclaim_for(Some(&self.root), needed);
        }
    }

    /// Records a failure, and pages it once when it has lasted.
    fn record_failure(&self, absent: &Absent, failure: (Tried, &str), now: i64) {
        let recorded = self
            .repos
            .failed(&absent.path, failure, now)
            .and_then(|due| match due {
                None => Ok(()),
                Some(failure) => orchestrator::append_json(
                    &self.state_dir,
                    &json!({
                        "at": orchestrator::now_rfc3339(),
                        "kind": "repo_clone_failed",
                        "repo": absent.name,
                        "reason": failure.why,
                        "tried": failure.tried,
                        "command": clone_command(&absent.path),
                    }),
                )
                .and_then(|()| self.repos.paged(&absent.path)),
            });
        if let Err(error) = recorded {
            say(format_args!(
                "greenlift: could not record the failed clone of {}: {error}",
                absent.name
            ));
        }
    }

    /// The first steps of a drive over every map: repairs what a kill left,
    /// lists the checkouts, and clones back each removed one whose programmes
    /// may have work again. Answers what failed. The origins are read
    /// through `gate`, so the drive's listing shares the wall and the answers
    /// of the pass's own origin reads.
    pub(super) fn sync(&self, gate: &Gate, fetch: Fetch) -> Vec<String> {
        for line in clone::recover(&self.repos, &self.root) {
            say(format_args!("greenlift: {line}"));
        }
        // `None` when a signal left the list unwritten.
        let listed = load::repositories(&self.root)
            .map_err(|error| error.to_string())
            .and_then(|present| {
                // Origin reads only: a deferred signal ends the one under way.
                let listing = self
                    .repos
                    .refresh(
                        &|path| load::origin_url(gate, path),
                        &present,
                        gate.origin_limit(),
                    )
                    .map_err(|error| error.to_string())?;
                match listing {
                    Listing::Written => self
                        .repos
                        .absent(&self.root)
                        .map(Some)
                        .map_err(|error| error.to_string()),
                    Listing::Interrupted => Ok(None),
                }
            });
        let absent = match listed {
            Ok(Some(absent)) => absent,
            // A signal is no failure: nothing more starts, and nothing is said.
            Ok(None) => return Vec::new(),
            Err(why) => {
                say(format_args!("greenlift: repositories not listed: {why}"));
                return vec!["the list of repositories".to_string()];
            }
        };
        // A signal after the list was written still starts nothing.
        if interrupt::pending().is_some() {
            return Vec::new();
        }
        if orchestrator::stopped(&self.state_dir).is_some() {
            return Vec::new();
        }
        let watched: Vec<Absent> = absent
            .into_iter()
            .filter(|one| !one.removed.programmes.is_empty())
            .collect();
        let (news, mut failed) = self.with_news(&watched, fetch);
        for name in news {
            if interrupt::pending().is_some() {
                break;
            }
            failed.extend(self.bring_back_or_say(&name));
        }
        failed
    }

    /// The names of the removed repositories a day or a commit wakes, and
    /// the origins that did not answer.
    fn with_news(&self, watched: &[Absent], fetch: Fetch) -> (Vec<String>, Vec<String>) {
        let mut failed = Vec::new();
        let now = now_unix();
        let today = chrono::Local::now().date_naive();
        let (mut news, asleep): (Vec<&Absent>, Vec<&Absent>) =
            watched.iter().partition(|one| one.removed.wakes(today));
        let asked: Vec<&Absent> = asleep
            .into_iter()
            .filter(|one| {
                fetch == Fetch::Origin
                    && now.saturating_sub(one.removed.asked) >= ASK_EVERY_SECS
                    && !one
                        .failure
                        .as_ref()
                        .is_some_and(|failure| failure.waits(now))
            })
            .collect();
        if !asked.is_empty() {
            let heads = par_map(&asked, |one| clone::origin_head(&one.origin, &self.root));
            let marked = self.repos.update(|entries| {
                for (one, head) in asked.iter().zip(&heads) {
                    let Some(entry) = entries.get_mut(&one.path) else {
                        continue;
                    };
                    if let Some(removed) = entry.removed.as_mut() {
                        removed.asked = now;
                    }
                    // An answer ends a row of unanswered questions.
                    if head.is_ok() {
                        entry.failure.take_if(|row| row.tried == Tried::Question);
                    }
                }
            });
            if let Err(error) = marked {
                say(format_args!("greenlift: repositories not listed: {error}"));
            }
            for (one, head) in asked.into_iter().zip(heads) {
                match head {
                    Ok(head) if head == one.removed.head => {}
                    Ok(_) => news.push(one),
                    // Asked to stop: origin did not fail.
                    Err(_) if interrupt::pending().is_some() => {}
                    Err(why) => {
                        say(format_args!(
                            "greenlift: could not ask the origin of {}: {why}",
                            one.name
                        ));
                        self.record_failure(one, (Tried::Question, &why), now);
                        failed.push(format!("the origin of {}", one.name));
                    }
                }
            }
        }
        let news = news.iter().map(|one| one.name.clone()).collect();
        (news, failed)
    }

    /// Clones `name` back when it was removed; the failure of a clone that
    /// was tried, once said.
    pub(super) fn bring_back_or_say(&self, name: &str) -> Option<String> {
        let unmet = self.bring_back(&[name.to_string()]).err()?;
        say(format_args!("greenlift: {}", unmet.line()));
        match unmet {
            Unmet::InUse(_) | Unmet::Later(..) | Unmet::Waits(..) => None,
            Unmet::Unread(..) => Some(format!("the check of {name}")),
            Unmet::Failed(..) => Some(format!("the clone of {name}")),
        }
    }

    /// The removed repositories a day wakes: what a dry run can say without
    /// asking an origin.
    pub(super) fn due_today(&self) -> Vec<String> {
        let today = chrono::Local::now().date_naive();
        self.absent_or_say()
            .into_iter()
            .filter(|one| !one.removed.programmes.is_empty() && one.removed.wakes(today))
            .map(|one| one.name)
            .collect()
    }

    /// The removed repositories; none, once said, when the list is unread.
    fn absent_or_say(&self) -> Vec<Absent> {
        self.repos.absent(&self.root).unwrap_or_else(|error| {
            say(format_args!(
                "greenlift: removed repositories not listed: {error}"
            ));
            Vec::new()
        })
    }

    /// Which of `names` were removed.
    pub(super) fn removed_among(&self, names: &[String]) -> Vec<String> {
        self.absent_or_say()
            .into_iter()
            .map(|one| one.name)
            .filter(|name| names.contains(name))
            .collect()
    }
}

/// The removed repositories under `root` that hold programmes, each said on
/// stderr: a listing that lacks their maps says so.
pub(super) fn say_absent(root: &Path) {
    let Ok(state_dir) = greenlift_core::paths::state_dir() else {
        return; // no state directory: nothing was ever removed
    };
    match Repos::in_state_dir(&state_dir).absent(root) {
        Ok(absent) => {
            for one in absent
                .iter()
                .filter(|one| !one.removed.programmes.is_empty())
            {
                say(format_args!(
                    "greenlift: {} is not on disk (programmes: {}); bring it back: {}",
                    one.name,
                    one.removed.programmes.join(", "),
                    clone_command(&one.path)
                ));
            }
        }
        Err(error) => say(format_args!(
            "greenlift: removed repositories not listed: {error}"
        )),
    }
}

/// Whether a removed repository under `root` holds a driven programme.
pub(super) fn drives_absent(state_dir: &Path, root: &Path) -> std::io::Result<bool> {
    let absent = Repos::in_state_dir(state_dir).absent(root)?;
    Ok(absent.iter().any(|one| one.removed.driven))
}

/// Why `name` has no checkout under `root`, when greenlift removed it.
pub(super) fn removed_reason(root: &Path, name: &str) -> Option<String> {
    let state_dir = greenlift_core::paths::state_dir().ok()?;
    Repos::in_state_dir(&state_dir)
        .absent(root)
        .ok()? // the caller's own "no such repository" stands
        .iter()
        .find(|one| one.name == name)
        .map(|one| {
            format!(
                "`{name}` is not on disk; first: {}",
                clone_command(&one.path)
            )
        })
}

fn root_of(root: Option<&Path>) -> Result<PathBuf, CliError> {
    let configured = std::env::var_os("GREENLIFT_PROGRAMME_ROOT").filter(|root| !root.is_empty());
    let root = match (root, configured) {
        (Some(root), _) => root.to_path_buf(),
        (None, Some(root)) => PathBuf::from(root),
        (None, None) => {
            default_root(&greenlift_programme::programme::gitgate::Gate::for_open_files())?
        }
    };
    std::fs::canonicalize(&root).map_err(|error| io_error(format!("{}: {error}", root.display())))
}

/// The programmes of an entry: recorded for a removed one, on disk for one
/// that is there.
fn programmes_of(path: &Path, entry: &Entry) -> Vec<String> {
    if let Some(removed) = &entry.removed {
        return removed.programmes.clone();
    }
    let mut slugs: Vec<String> = std::fs::read_dir(path.join("docs/programmes"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|child| child.path().join("map.md").is_file())
        .map(|child| child.file_name().to_string_lossy().into_owned())
        .collect();
    slugs.sort();
    slugs
}

/// Where a listed repository is.
#[derive(Clone, Copy)]
enum Place {
    Present,
    /// Greenlift removed it.
    Removed,
    /// Gone without greenlift.
    Missing,
}

impl Place {
    fn of(path: &Path, entry: &Entry) -> Self {
        match (path.exists(), &entry.removed) {
            (true, _) => Self::Present,
            (false, Some(_)) => Self::Removed,
            (false, None) => Self::Missing,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Removed => "removed",
            Self::Missing => "missing",
        }
    }
}

/// An origin without the user and token an `http` address may carry.
fn shown_origin(origin: &str) -> String {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return origin.to_string();
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    match host.rsplit_once('@') {
        Some((_, host)) if scheme.starts_with("http") => format!("{scheme}://{host}/{path}"),
        Some(_) | None => origin.to_string(),
    }
}

/// `greenlift programme repos`.
pub(crate) fn repos_command(root: Option<&Path>, format: Format) -> Result<CliOutcome, CliError> {
    let root = root_of(root)?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let entries: Vec<(PathBuf, Entry)> = Repos::in_state_dir(&state_dir)
        .read()
        .map_err(io_error)?
        .into_iter()
        .filter(|(path, _)| path.parent() == Some(root.as_path()))
        .collect();
    let out = match format {
        Format::Json => {
            let rows: Vec<_> = entries
                .iter()
                .map(|(path, entry)| {
                    json!({
                        "name": name_of(path),
                        "path": path,
                        "state": Place::of(path, entry).word(),
                        "origin": shown_origin(&entry.origin),
                        "programmes": programmes_of(path, entry),
                        "removed_at": entry.removed.as_ref().map(|removed| removed.at),
                        "clone_failure": entry.failure.as_ref().map(|failure| json!({
                            "tried": failure.tried,
                            "why": failure.why,
                            "since": failure.since,
                            "count": failure.count,
                            "retry_at": failure.retry_at(),
                        })),
                    })
                })
                .collect();
            format!("{}\n", serde_json::Value::Array(rows))
        }
        Format::Text => entries
            .iter()
            .map(|(path, entry)| {
                let mut text = format!("{} {}\n", name_of(path), Place::of(path, entry).word());
                text.push_str(&format!("  origin: {}\n", shown_origin(&entry.origin)));
                let programmes = programmes_of(path, entry);
                if !programmes.is_empty() {
                    text.push_str(&format!("  programmes: {}\n", programmes.join(", ")));
                }
                if let Some(failure) = &entry.failure {
                    let what = match failure.tried {
                        Tried::Clone => "last clone failed",
                        Tried::Question => "origin did not answer",
                    };
                    text.push_str(&format!("  {what}: {}\n", failure.why));
                }
                if !path.exists() {
                    text.push_str(&format!("  bring it back: {}\n", clone_command(path)));
                }
                text
            })
            .collect(),
    };
    if entries.is_empty() {
        say(format_args!(
            "greenlift: no repository of {} is listed yet; the next tick lists them",
            root.display()
        ));
    }
    print_stdout(&out)?;
    Ok(CliOutcome::Accepted)
}

/// `greenlift programme repos clone <name>`: exit 0 when it is there after,
/// 1 when it could not be cloned, 2 for a name that is not on the list.
pub(crate) fn repos_clone_command(root: Option<&Path>, name: &str) -> Result<CliOutcome, CliError> {
    let root = root_of(root)?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let floor =
        greenlift_programme::programme::disk_floor::floor_bytes(&|name| std::env::var(name).ok())
            .map_err(|error| CliError::Usage {
            detail: error.to_string(),
        })?;
    let disk = (&greenlift_core::disk::StatvfsProbe as &dyn DiskProbe, floor);
    // A stop ends the git child and deletes the half-made clone first.
    interrupt::defer().map_err(io_error)?;
    let cloner = Cloner::new(&state_dir, &root, disk, Asker::Person);
    let path = root.join(name);
    let listed = || match cloner.repos.read().map_err(io_error)?.remove(&path) {
        Some(entry) => Ok(entry),
        None => Err(CliError::Usage {
            detail: format!(
                "no repository `{name}` is on the list of {}\nsee: greenlift programme repos",
                root.display()
            ),
        }),
    };
    listed()?;
    // A removal cut short may still hold the only copy of it.
    for line in clone::recover(&cloner.repos, &root) {
        say(format_args!("greenlift: {line}"));
    }
    if path.join(".git").exists() {
        print_stdout(&format!("{name} is already there\n"))?;
        return Ok(CliOutcome::Accepted);
    }
    let held = cloner
        .repos
        .hold(&path)
        .map_err(io_error)?
        .ok_or_else(|| io_error(format!("{name} is in use; try again shortly")))?;
    // Read under its lock: a removal may just have saved what to put back.
    let entry = listed()?;
    let absent = Absent {
        path: path.clone(),
        name: name.to_string(),
        origin: entry.origin,
        // On the list and gone without greenlift: someone deleted it by hand.
        removed: entry.removed.unwrap_or_default(),
        failure: None,
    };
    match cloner.clone_one(&held, &absent) {
        Ok(()) => {
            print_stdout(&format!("cloned {name} to {}\n", path.display()))?;
            Ok(CliOutcome::Accepted)
        }
        Err(unmet) => {
            if let Some(signal) = interrupt::pending() {
                say(format_args!(
                    "greenlift: interrupted; {name} was not cloned"
                ));
                return Ok(super::drive::signal_outcome(signal));
            }
            say(format_args!("greenlift: {}", unmet.line()));
            Ok(CliOutcome::OperationalFailure)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_repository_is_waited_for_within_the_time_left_and_said_once() {
        let scratch = greenlift_core::test_support::short_temp_dir("repo-wait");
        // Canonical, as a cloner keys its repositories.
        let root = std::fs::canonicalize(&*scratch).expect("canonical");
        let repos = Repos::in_state_dir(&root);
        let path = root.join("alpha");
        let _held = repos.hold(&path).expect("lock").expect("free");

        let mut said = Vec::new();
        let wait = Duration::from_millis(250);
        let turn =
            hold_waiting(&repos, &path, wait, &mut |left| said.push(left)).expect("the wait ends");
        assert!(turn.held.is_none());
        assert_eq!(said, [wait]);
        assert_eq!(turn.left, Duration::ZERO);

        let drive = Cloner::new(
            &root,
            &root,
            (&greenlift_core::disk::StatvfsProbe, 0),
            Asker::Drive,
        );
        let began = Instant::now();
        assert!(matches!(
            drive.bring_back(&["alpha".to_string()]),
            Err(Unmet::InUse(_))
        ));
        assert!(
            began.elapsed() < REPOSITORY_WAIT / 2,
            "the drive waited for the lock"
        );
    }

    #[test]
    fn a_token_in_an_origin_is_never_shown() {
        for (origin, shown) in [
            (
                "https://me:t0k@host.example/a/b.git",
                "https://host.example/a/b.git",
            ),
            (
                "https://t0k@host.example/a.git",
                "https://host.example/a.git",
            ),
            (
                "https://host.example/a@b.git",
                "https://host.example/a@b.git",
            ),
            (
                "ssh://git@host.example/a.git",
                "ssh://git@host.example/a.git",
            ),
            ("git@host.example:a/b.git", "git@host.example:a/b.git"),
            ("/srv/a.git", "/srv/a.git"),
        ] {
            assert_eq!(shown_origin(origin), shown);
        }
    }
}
