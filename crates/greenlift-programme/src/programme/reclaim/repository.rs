//! The two sources that free a checkout (t71): the build output of an idle
//! one, then the checkout itself once origin provably holds its work.
//!
//! Listing only names and orders the checkouts, least recently used first.
//! The gates of one run just before its step ([`Checkouts::gate`]), each
//! answering [`Stay::Kept`] when it holds or [`Stay::Unknown`] when a probe
//! cannot say; either keeps the checkout. [`Checkouts::remove`] renames the
//! checkout aside, asks again what can have changed, records it in
//! [`Repos`], and only then deletes.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Entry, Gated, Outcome, Plan, Refusal, Source, Step};
use crate::programme::gitgate;
use crate::programme::reap::{canonical, Runner};
use crate::programme::repos::{beside, clone, Held, Removed, Repos, REMOVING};
use crate::programme::{load, Effects};

mod gates;
mod git;
mod shared;

pub use shared::link_dirs;
use shared::Shared;

/// A checkout used within this long is kept.
pub const IDLE: Duration = Duration::from_secs(24 * 60 * 60);
const PROBE_WALL: Duration = Duration::from_secs(60);

/// Why a checkout stays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stay {
    /// A gate holds it.
    Kept(String),
    /// A probe could not answer.
    Unknown(String),
}

/// What a step frees of a checkout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutSource {
    /// Its build output.
    Output,
    /// All of it.
    Whole,
}

impl CheckoutSource {
    fn source(self) -> Source {
        match self {
            Self::Output => Source::RepoOutput,
            Self::Whole => Source::Repository,
        }
    }
}

/// Whether a pass may remove a whole checkout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removals {
    Allowed,
    /// Asked for by hand without `--yes`.
    NotConfirmed,
}

/// The checkouts under a root, and what their gates need from the machine.
pub struct Checkouts<'a> {
    pub runner: &'a dyn Runner,
    pub git_gate: &'a gitgate::Gate,
    pub root: PathBuf,
    pub state_dir: PathBuf,
    /// Claude Code's transcripts, one directory per project path.
    pub projects_dir: PathBuf,
    /// Directories whose symlinks put a checkout in use ([`link_dirs`]).
    pub link_dirs: Vec<PathBuf>,
    /// Unix seconds, read at each use: a claim stamped a minute after a time
    /// read at the start of the pass would count as a skewed clock's, not held.
    pub clock: &'a dyn Fn() -> i64,
    pub removals: Removals,
    /// Told once that the slow part starts.
    pub on_check: Option<&'a dyn Fn()>,
    /// Read once, before the first gate.
    shared: OnceCell<Shared>,
    /// What the gates of the step under way cleared.
    ready: RefCell<Option<Ready>>,
}

/// A checkout every gate cleared, with its lock.
struct Ready {
    held: Held,
    cleared: Cleared,
}

enum Cleared {
    Outputs(Vec<PathBuf>),
    Whole(Removal),
}

/// What a removal records, and what must not have moved since the gates.
struct Removal {
    origin: String,
    removed: Removed,
    /// Every ref, `HEAD` first, as the gates read them.
    refs: String,
}

impl<'a> Checkouts<'a> {
    pub fn new(
        runner: &'a dyn Runner,
        git_gate: &'a gitgate::Gate,
        root: &Path,
        state_dir: &Path,
        home: &Path,
    ) -> Self {
        Self {
            runner,
            git_gate,
            root: canonical(root),
            state_dir: state_dir.to_path_buf(),
            projects_dir: home.join(".claude/projects"),
            link_dirs: link_dirs(home, std::env::var_os("PATH").as_deref()),
            clock: &crate::programme::claim::now_unix,
            removals: Removals::Allowed,
            on_check: None,
            shared: OnceCell::new(),
            ready: RefCell::new(None),
        }
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn repos(&self) -> Repos {
        Repos::in_state_dir(&self.state_dir)
    }

    fn shared(&self) -> &Shared {
        self.shared.get_or_init(|| {
            if let Some(say) = self.on_check {
                say();
            }
            Shared::read(self)
        })
    }

    /// The main checkouts under the root, a symlink left out.
    fn paths(&self) -> Result<Vec<PathBuf>, String> {
        Ok(load::repositories(&self.root)
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|path| {
                std::fs::symlink_metadata(path).is_ok_and(|meta| !meta.file_type().is_symlink())
            })
            .collect())
    }

    /// The idle checkouts, least recently used first; those in use are named
    /// as kept once, by the last source.
    pub(super) fn plan(
        &self,
        which: CheckoutSource,
        stop: &dyn Fn() -> bool,
    ) -> Result<Plan, String> {
        let source = which.source();
        // A list that cannot be trusted removes nothing.
        self.repos().read().map_err(|error| error.to_string())?;
        let mut plan = Plan::default();
        let mut idle = Vec::new();
        for path in self.paths()? {
            if stop() {
                break;
            }
            match self.last_used(&path) {
                Ok(at) if self.now().saturating_sub(at) >= idle_secs() => idle.push((at, path)),
                Ok(at) => {
                    if which == CheckoutSource::Whole {
                        plan.kept.push(Entry {
                            source,
                            label: path.display().to_string(),
                            estimate: 0,
                            outcome: Outcome::Kept(format!(
                                "used {} h ago",
                                self.now().saturating_sub(at).max(0) / 3600
                            )),
                        });
                    }
                }
                Err(why) => plan.unknown(source, path.display().to_string(), why),
            }
        }
        idle.sort();
        plan.steps = idle
            .into_iter()
            .map(|(_, path)| Step {
                source,
                action: match which {
                    CheckoutSource::Output => super::Action::CleanCheckout(path),
                    CheckoutSource::Whole => super::Action::RemoveCheckout(path),
                },
                guard: None,
                estimate: 0,
            })
            .collect();
        Ok(plan)
    }

    /// When the checkout was last worked in: HEAD's last move, or a Claude
    /// session's last word there or below.
    fn last_used(&self, path: &Path) -> Result<i64, String> {
        let git_dir = path.join(".git");
        let moved = ["logs/HEAD", "HEAD"]
            .iter()
            .find_map(|name| modified(&git_dir.join(name)))
            .ok_or("its HEAD has no age")?;
        let exact = encoded(path);
        let below = format!("{exact}-");
        let mut newest = moved;
        for project in listing(&self.projects_dir)? {
            let name = project.file_name().unwrap_or_default().to_string_lossy();
            if name != exact.as_str() && !name.starts_with(&below) {
                continue;
            }
            for file in listing(&project)? {
                let at = modified(&file).ok_or_else(|| format!("{}: no age", file.display()))?;
                newest = newest.max(at);
            }
        }
        Ok(newest)
    }

    /// Runs the gates of one step. A checkout they clear stays locked until
    /// its step ran, or the next gate.
    pub(super) fn gate(&self, action: &super::Action, effects: Effects) -> Gated {
        self.ready.replace(None);
        let cleared = match action {
            super::Action::CleanCheckout(path) => self.clear_output(path),
            super::Action::RemoveCheckout(path) => {
                match (self.clear_checkout(path), effects, self.removals) {
                    (Ok(Some((_, bytes))), Effects::Write, Removals::NotConfirmed) => {
                        return Gated::Unconfirmed(bytes);
                    }
                    (cleared, Effects::DryRun, Removals::Allowed | Removals::NotConfirmed)
                    | (cleared, Effects::Write, Removals::Allowed)
                    | (cleared @ (Ok(None) | Err(_)), Effects::Write, Removals::NotConfirmed) => {
                        cleared
                    }
                }
            }
            super::Action::Remove(_) | super::Action::Command(_) => return Gated::Clear(None),
        };
        match cleared {
            Ok(Some((ready, estimate))) => {
                if effects == Effects::Write {
                    self.ready.replace(Some(ready));
                }
                Gated::Clear(Some(estimate))
            }
            Ok(None) => Gated::Nothing,
            Err(Stay::Kept(why)) => Gated::Kept(why),
            Err(Stay::Unknown(why)) => Gated::Unknown(why),
        }
    }

    fn lock(&self, path: &Path) -> Result<Held, Stay> {
        self.repos()
            .hold(path)
            .map_err(|error| Stay::Unknown(error.to_string()))?
            .ok_or_else(|| Stay::Kept("a launch or a clone is using it".into()))
    }

    fn clear_output(&self, path: &Path) -> Result<Option<(Ready, u64)>, Stay> {
        let held = self.lock(path)?;
        let outputs = self.outputs(path)?;
        if outputs.is_empty() {
            return Ok(None);
        }
        self.in_use(path)?;
        let estimate = self.size(&outputs).unwrap_or(0);
        let ready = Ready {
            held,
            cleared: Cleared::Outputs(outputs),
        };
        Ok(Some((ready, estimate)))
    }

    fn clear_checkout(&self, path: &Path) -> Result<Option<(Ready, u64)>, Stay> {
        let held = self.lock(path)?;
        let origin = self.origin(path)?;
        self.nothing_saved(path)?;
        self.in_use(path)?;
        self.not_watched(path)?;
        let config = self.holds_nothing_of_its_own(path)?;
        let proven = self.on_origin(path)?;
        let outputs = self.outputs(path)?;
        let whole = self.size(&[path.to_path_buf()]);
        let watched = self.shared().maps.programmes.get(path);
        let removal = Removal {
            origin,
            refs: proven.refs,
            removed: Removed {
                at: self.now(),
                head: proven.head,
                programmes: watched.map(|one| one.slugs.clone()).unwrap_or_default(),
                wake: watched.and_then(|one| one.wake),
                driven: watched.is_some_and(|one| one.driven),
                asked: self.now(),
                bytes: whole
                    .zip(self.size(&outputs))
                    .map(|(whole, outputs)| whole.saturating_sub(outputs)),
                config,
                bundle: None,
                tasks: None,
            },
        };
        let ready = Ready {
            held,
            cleared: Cleared::Whole(removal),
        };
        Ok(Some((ready, whole.unwrap_or(0))))
    }

    /// An earlier removal's copies were all put back: this one would lose
    /// their names.
    fn nothing_saved(&self, path: &Path) -> Result<(), Stay> {
        let entries = self
            .repos()
            .read()
            .map_err(|error| Stay::Unknown(error.to_string()))?;
        match entries
            .get(path)
            .is_some_and(|entry| entry.removed.is_some())
        {
            true => Err(Stay::Kept(
                "what was saved of it is not put back yet".into(),
            )),
            false => Ok(()),
        }
    }

    /// Nothing in the files or in `.git` that a clone would lack; answers the
    /// config to put back.
    fn holds_nothing_of_its_own(&self, path: &Path) -> Result<Vec<(String, String)>, Stay> {
        gates::no_marker(path)?;
        self.clean(path)?;
        self.only_rebuildable(path)?;
        gates::inbox_empty(path)?;
        gates::exclude_is_plain(path)?;
        let config = self.config(path)?;
        self.hooks(path)?;
        Ok(config)
    }

    /// `du`, in bytes; `None` when it cannot say.
    fn size(&self, paths: &[PathBuf]) -> Option<u64> {
        if paths.is_empty() {
            return Some(0);
        }
        let texts: Vec<_> = paths.iter().map(|path| path.to_string_lossy()).collect();
        let mut args = vec!["-skc"];
        args.extend(texts.iter().map(AsRef::as_ref));
        self.runner
            .run("du", &args, &self.root, super::DU_WALL)
            .ok()
            .and_then(|out| {
                let total = out.stdout.lines().next_back()?;
                total.split_whitespace().next()?.parse::<u64>().ok()
            })
            .map(|kib| kib.saturating_mul(1024))
    }

    /// Does what [`Checkouts::gate`] cleared.
    pub(super) fn execute(&self, path: &Path) -> Result<(), Refusal> {
        let ready = self
            .ready
            .take()
            .filter(|ready| ready.held.path() == path)
            .ok_or_else(|| Refusal::Failed("its gates did not run".into()))?;
        match ready.cleared {
            Cleared::Outputs(outputs) => {
                self.still_idle(path, &[path]).map_err(refusal)?;
                outputs
                    .iter()
                    .try_for_each(|output| remove_output(path, output))
                    .map_err(|error| Refusal::Failed(error.to_string()))
            }
            Cleared::Whole(removal) => self.remove(path, removal),
        }
    }

    fn remove(&self, path: &Path, removal: Removal) -> Result<(), Refusal> {
        let aside = beside(path, REMOVING);
        if std::fs::symlink_metadata(&aside).is_ok() {
            return Err(Refusal::Failed(format!("{} exists", aside.display())));
        }
        std::fs::rename(path, &aside).map_err(|error| format!("rename: {error}"))?;
        // From here nothing can enter it by its path.
        if let Err(stay) = self.record_removal(path, &aside, removal) {
            std::fs::rename(&aside, path).map_err(|error| {
                format!(
                    "{} could not go back to {}: {error}",
                    aside.display(),
                    path.display()
                )
            })?;
            return Err(refusal(stay));
        }
        // Recorded: a deletion cut short is finished by the next tick.
        clone::remove_tree(&aside).map_err(|error| Refusal::Failed(error.to_string()))
    }

    /// Asks the gates again on the checkout set aside, saves what a clone
    /// lacks, and records the removal. An error leaves no copy.
    fn record_removal(&self, path: &Path, aside: &Path, removal: Removal) -> Result<(), Stay> {
        let Removal {
            origin,
            mut removed,
            refs,
        } = removal;
        let repos = self.repos();
        let kept = self
            .keep_aside(&repos, path, aside)
            .map_err(Stay::Unknown)?;
        (removed.bundle, removed.tasks) = (kept.bundle.clone(), kept.tasks.clone());
        let recorded = self.still_clear(path, aside, &refs).and_then(|config| {
            removed.config = config;
            repos
                .update(|entries| {
                    let entry = entries.entry(path.to_path_buf()).or_default();
                    entry.origin = origin;
                    entry.removed = Some(removed);
                    entry.failure = None;
                })
                .map_err(|error| Stay::Unknown(error.to_string()))
        });
        if recorded.is_err() {
            kept.discard();
        }
        recorded
    }

    /// The gates whose answer can have changed, on the checkout set aside;
    /// answers the config to put back, as it is now.
    fn still_clear(
        &self,
        path: &Path,
        aside: &Path,
        refs: &str,
    ) -> Result<Vec<(String, String)>, Stay> {
        self.still_idle(path, &[path, aside])?;
        let config = self.holds_nothing_of_its_own(aside)?;
        if self.refs(aside)? != refs {
            return Err(Stay::Kept("a ref moved meanwhile".into()));
        }
        // Last: a claim taken during the checks above counts too.
        shared::no_live_work(self, path)?;
        Ok(config)
    }

    /// No process and no session took the checkout since the gates read
    /// the machine; `places` are where its files are or were.
    fn still_idle(&self, path: &Path, places: &[&Path]) -> Result<(), Stay> {
        let holders = shared::open_files(self.runner, &self.root).map_err(Stay::Unknown)?;
        for place in places {
            shared::not_open(&holders, place)?;
        }
        shared::no_live_work(self, path)
    }
}

/// Where an output waits for its deletion, inside `.git` so that no tool of
/// the repository sees it.
fn trash(checkout: &Path) -> PathBuf {
    checkout.join(".git/greenlift-trash")
}

/// Moves the output away before it is deleted: a deletion cut short never
/// leaves half a `node_modules` that looks installed.
fn remove_output(checkout: &Path, output: &Path) -> std::io::Result<()> {
    let trash = trash(checkout);
    clone::remove_tree(&trash)?;
    if output != trash {
        std::fs::rename(output, &trash)?;
    }
    clone::remove_tree(&trash)
}

fn refusal(stay: Stay) -> Refusal {
    match stay {
        Stay::Kept(why) => Refusal::Kept(why),
        Stay::Unknown(why) => Refusal::Failed(why),
    }
}

/// What a clone cannot bring back, saved beside the list.
struct KeptAside {
    bundle: Option<PathBuf>,
    tasks: Option<PathBuf>,
}

impl KeptAside {
    /// The checkout stays: its copies are not needed.
    fn discard(&self) {
        if let Some(bundle) = &self.bundle {
            drop(std::fs::remove_file(bundle)); // an orphan copy only takes room
        }
        if let Some(tasks) = &self.tasks {
            drop(std::fs::remove_dir_all(tasks)); // an orphan copy only takes room
        }
    }
}

const fn idle_secs() -> i64 {
    // 24 h fits.
    IDLE.as_secs() as i64
}

/// Claude Code's directory name for a project path.
fn encoded(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Unix seconds of the last write of `path`.
fn modified(path: &Path) -> Option<i64> {
    let at = std::fs::symlink_metadata(path).ok()?.modified().ok()?;
    let since = at.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_secs()).ok()
}

/// The children of `dir`; none when it does not exist.
fn listing(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let named = |error: std::io::Error| format!("{}: {error}", dir.display());
    match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .map(|entry| entry.map(|entry| entry.path()).map_err(named))
            .collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(named(error)),
    }
}

/// The names a checkout answers to: used as map keys and in messages.
type ByPath<T> = BTreeMap<PathBuf, T>;
type Names = BTreeSet<String>;

// Free space is read through statvfs: off unix nothing is ever removed.
#[cfg(all(test, unix))]
mod tests;
