//! Map order and the eligible tickets of a pass.

use super::super::{default_root, now_unix, programme_error, CliError};
use super::pass;
use super::reads::{CutRead, OrderingWall};
use super::releases;
use super::CapacityAnswer;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::bumps::Bumps;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load;
use greenlift_programme::programme::model::{MapStatus, Status, Ticket, Until};
use greenlift_programme::programme::par::par_map;
use greenlift_programme::programme::pause;
use greenlift_programme::programme::waits::{self, ReleaseSource, Waits};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub(super) fn map_file(slug: &str) -> String {
    format!("docs/programmes/{slug}/map.md")
}

/// Each open ticket's budget overrides: its own keys, else its map's.
pub(super) fn ticket_overrides(
    slug: &str,
    loaded: &load::Programme,
    open: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeMap<String, budget::Resolved> {
    let map = map_file(slug);
    loaded
        .tickets
        .iter()
        .filter(|(id, _)| open.contains_key(*id))
        .map(|(id, ticket)| {
            let file = format!("docs/programmes/{slug}/{id}.md");
            let resolved = budget::Resolved::of(
                Some((&ticket.overrides, &file)),
                Some((&loaded.map.overrides, &map)),
            );
            (id.clone(), resolved)
        })
        .collect()
}

/// The open tickets' `due` dates, against the local day the pass began on.
#[cfg_attr(test, derive(Default))]
pub(super) struct Dues {
    today: chrono::NaiveDate,
    by_ticket: std::collections::BTreeMap<String, chrono::NaiveDate>,
}

impl Dues {
    pub(super) fn of(
        tickets: &std::collections::BTreeMap<String, Ticket>,
        today: chrono::NaiveDate,
    ) -> Self {
        let by_ticket = tickets
            .iter()
            .filter(|(_, ticket)| ticket.status == Status::Open)
            .filter_map(|(id, ticket)| Some((id.clone(), ticket.due?)))
            .collect();
        Self { today, by_ticket }
    }

    /// The ticket's due date when it is after today: the pass does not start
    /// it before.
    pub(super) fn later(&self, id: &str) -> Option<chrono::NaiveDate> {
        self.by_ticket
            .get(id)
            .copied()
            .filter(|due| self.is_later(*due))
    }

    pub(super) fn of_ticket(&self, id: &str) -> Option<chrono::NaiveDate> {
        self.by_ticket.get(id).copied()
    }

    /// Whether `due` is after the day the pass began on.
    pub(super) fn is_later(&self, due: chrono::NaiveDate) -> bool {
        due > self.today
    }
}

/// A frontier `due` date.
pub(super) fn parse_due(text: &str) -> Result<chrono::NaiveDate, &str> {
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").map_err(|_| text)
}

pub(super) fn model_error(error: drive::ModelError) -> CliError {
    CliError::Usage {
        detail: error.to_string(),
    }
}

pub(super) fn io_error(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> CliError {
    CliError::Operational {
        operation: "programme drive",
        cause: cause.into(),
    }
}

/// The cause of a read probe a signal ended ([`super::Greenlift::probe`]).
#[derive(Debug)]
pub(super) struct CutBySignal;

impl std::fmt::Display for CutBySignal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("interrupted by a signal")
    }
}

impl std::error::Error for CutBySignal {}

/// Whether `error` is a read probe or an in-process git read a signal
/// ended: no failure of its map.
pub(super) fn cut_by_signal(error: &CliError) -> bool {
    matches!(error, CliError::Operational { cause, .. }
        if cause.is::<CutBySignal>()
            || cause
                .downcast_ref::<greenlift_programme::programme::load::ProgrammeError>()
                .is_some_and(|error| error.is_interrupted()))
}

/// The `capacity` line of `pass.log`: what the pass was answered for its
/// ready tickets and how many it launched.
pub(super) fn capacity_line(
    ready: usize,
    answer: &CapacityAnswer,
    launched: usize,
    budget: Option<usize>,
) -> String {
    let mut line = format!(
        "capacity ready={ready} free={} demand={} cushion={} launched={launched}",
        answer.free, answer.demand, answer.cushion
    );
    if !answer.yielded_to.is_empty() {
        line.push_str(&format!(" yielded={}", answer.yielded_to.join(",")));
    }
    match budget {
        Some(allowed) => line.push_str(&format!(" budget={allowed}")),
        None => line.push_str(" budget=off"),
    }
    line
}

/// One timestamped line of a programme's `pass.log`.
pub(super) fn pass_log(own_dir: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(own_dir)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(own_dir.join("pass.log"))?;
    writeln!(
        file,
        "{} {text}",
        greenlift_programme::programme::orchestrator::now_rfc3339()
    )
}

/// One map a `drive` call runs.
pub(super) struct Target {
    /// `<repo>/<slug>`, which tells two repositories' slugs apart.
    pub(super) label: String,
    pub(super) slug: String,
    pub(super) dir: PathBuf,
}

/// What places a map in the round.
#[derive(Default)]
struct MapOrder {
    /// It has an overdue ready ticket.
    overdue: bool,
    /// The arrival of its oldest ready bumped ticket (f205).
    bumped_at: Option<u64>,
    /// It has a ready ticket a pass may start.
    startable: bool,
    /// The stderr lines of standings that could not be read.
    unread: Vec<String>,
}

/// The order of `programme`. Standings that cannot be read order it last and
/// start nothing.
fn map_order(
    gate: &greenlift_programme::programme::gitgate::Gate,
    programme: &greenlift_programme::programme::load::Programme,
    (store, waits): (&claim::Store, &Waits),
    (repo_name, slug): (&str, &str),
    queue: &[greenlift_programme::programme::bumps::Entry],
    (now, today): (i64, chrono::NaiveDate),
) -> MapOrder {
    match programme.standings(gate, Some(store), waits, now) {
        Ok(standings) => {
            let ready = |id: &str| {
                standings
                    .get(id)
                    .is_some_and(greenlift_programme::programme::frontier::is_ready)
            };
            // A bump never starts a ticket before its due date.
            let startable = |id: &str| {
                ready(id)
                    && programme
                        .tickets
                        .get(id)
                        .is_some_and(|ticket| ticket.due.is_none_or(|due| due <= today))
            };
            let overdue = programme
                .tickets
                .values()
                .any(|ticket| ready(&ticket.id) && ticket.due.is_some_and(|due| due <= today));
            let bumped_at = queue
                .iter()
                .filter(|entry| {
                    entry.key().is_some_and(|key| {
                        key.repo == repo_name && key.slug == slug && startable(&key.id)
                    })
                })
                .map(|entry| entry.at_ms)
                .min();
            MapOrder {
                overdue,
                bumped_at,
                startable: programme.tickets.keys().any(|id| startable(id)),
                unread: Vec::new(),
            }
        }
        Err(error) => {
            // A signal stopped the read, or its budget did, which the caller
            // says: neither is the map's standings being unreadable.
            let is_its_own = !error.is_interrupted() && !gate.was_cut();
            MapOrder {
                unread: if is_its_own {
                    let text = format!("standings unread, ordered as not overdue: {error}");
                    pass::map_lines(slug, &text)
                } else {
                    Vec::new()
                },
                ..MapOrder::default()
            }
        }
    }
}

/// The repositories whose clone a map's holds read: its pause's ticket, and
/// each open ticket's `held_on` tickets. A hold lifts when its ticket closes,
/// which only a clone reads; a name that resolves to nothing holds, and says
/// why.
fn awaited_by(
    gate: &greenlift_programme::programme::gitgate::Gate,
    root: &Path,
    programme: &greenlift_programme::programme::load::Programme,
) -> Vec<String> {
    let pause = match programme.map.pause.as_ref().map(|p| &p.until) {
        Some(Until::Ticket(ticket)) => Some(ticket),
        Some(Until::Date(_)) | None => None,
    };
    let held_on = programme
        .tickets
        .values()
        .filter(|ticket| ticket.status == greenlift_programme::programme::model::Status::Open)
        .flat_map(|ticket| &ticket.held_on);
    pause
        .into_iter()
        .chain(held_on)
        .filter_map(|ticket| pause::repository_named(gate, root, &ticket.repo).ok())
        .collect()
}

/// Whether an open ticket of `programme` waits on an outside release.
fn has_waits(programme: &load::Programme) -> bool {
    programme
        .tickets
        .values()
        .any(|ticket| ticket.status == Status::Open && !ticket.waits_on.is_empty())
}

/// The eligible maps under `root`, in t04's order after f205's: a map with a
/// ready bumped ticket first (the oldest bump first), then an overdue ready ticket
/// first, approved before standing, then the programme idle longest. A
/// repository or map that cannot be read is named in the returned
/// problems, never dropped without a word. With `releases`, the stale
/// answers of each map's `waits_on` are read first, so that it is ordered
/// by what is ready now. Repositories are read side by side, each on its own
/// budget out of the round's `wall`: what a budget cut is said in `cut`.
/// What is found and said is in path order.
pub(super) fn eligible(
    gate: &greenlift_programme::programme::gitgate::Gate,
    root: &Path,
    state_dir: &Path,
    releases: Option<&mut (dyn ReleaseSource + Send)>,
    wall: OrderingWall<'_>,
) -> Result<Eligible, CliError> {
    let repos = load::repositories_with_programmes(root).map_err(programme_error)?;
    // The bump queue is read once per tick; one that cannot be read orders nothing.
    let queue = Bumps::in_state_dir(state_dir)
        .list()
        .unwrap_or_else(|error| {
            pass::tell_drive(&format!("bump queue unread, no map ordered first: {error}"));
            Vec::new()
        });
    let cached = Arc::new(waits::load(&waits::cache_dir(state_dir)));
    let ordering = RoundReads {
        root,
        state_dir,
        releases: releases.map(|source| {
            Mutex::new(Releases {
                source,
                answers: Arc::clone(&cached),
            })
        }),
        cached,
        store: claim::Store::in_state_dir(state_dir),
        queue,
        now: now_unix(),
        today: chrono::Local::now().date_naive(),
    };
    let clock = RoundClock::new(&Instant::now);
    let signalled = || greenlift_core::procs::interrupt::pending().is_some();
    let mut read = side_by_side(&repos, wall, &clock, &signalled, |repo, share| {
        ordering.read_repository(&clock, &gate.budgeted(share), repo)
    });
    for line in &read.lines {
        crate::cli::ctx::say(line);
    }
    order_rows(&mut read.rows);
    read.found.targets = read.rows.into_iter().map(|row| row.4).collect();
    Ok(read.found)
}

/// What reading repositories found, and the stderr lines to say of it.
#[derive(Default)]
struct RepoFound {
    found: Eligible,
    rows: Vec<EligibleRow>,
    lines: Vec<String>,
}

impl RepoFound {
    fn append(&mut self, later: RepoFound) {
        self.found.problems.extend(later.found.problems);
        self.found.cut.extend(later.found.cut);
        self.found.skipped.extend(later.found.skipped);
        self.found.awaited.extend(later.found.awaited);
        self.found.ready_repos.extend(later.found.ready_repos);
        self.rows.extend(later.rows);
        self.lines.extend(later.lines);
    }
}

/// What became of one repository's turn.
enum Turn {
    Read(Box<RepoFound>),
    /// The round's wall was spent before it started.
    Unstarted,
    /// A signal came before it started.
    Signalled,
}

/// Runs `read` over `repos`, several at once, handed out in path order, each
/// with its share of `wall`; answers in path order.
fn side_by_side(
    repos: &[PathBuf],
    wall: OrderingWall<'_>,
    clock: &RoundClock<'_>,
    signalled: &(dyn Fn() -> bool + Sync),
    read: impl Fn(&Path, Duration) -> (RepoFound, RepoRead) + Sync,
) -> RepoFound {
    let stopped = AtomicBool::new(false);
    // holds-until: fewer than 24 repositories, three on each of the 8 threads,
    // overrun their share in one round; past that, those after them in path
    // order go unread every round, and the round would need to rotate the one
    // it starts with.
    let turns = par_map(repos, |repo| {
        if stopped.load(Ordering::SeqCst) || signalled() {
            return Turn::Signalled;
        }
        let Some(share) = wall.share(clock.spent()) else {
            return Turn::Unstarted;
        };
        let (mut one, ended) = read(repo, share);
        match ended {
            RepoRead::Done => {}
            RepoRead::Cut { what } => {
                let rest = format!("the rest of {}", repository_name(repo));
                one.found.cut.push(wall.cut_read(what, &rest, share));
            }
            RepoRead::Interrupted => stopped.store(true, Ordering::SeqCst),
        }
        Turn::Read(Box::new(one))
    });
    let mut all = RepoFound::default();
    let mut unstarted = 0;
    for turn in turns {
        match turn {
            Turn::Read(one) => all.append(*one),
            Turn::Unstarted => unstarted += 1,
            Turn::Signalled => {}
        }
    }
    if unstarted > 0 {
        all.found.cut.push(wall.never_read(unstarted));
    }
    all
}

/// The round's wall clock, which leaves out the time any refresh runs.
struct RoundClock<'a> {
    now: &'a (dyn Fn() -> Instant + Sync),
    started: Instant,
    refreshes: Mutex<Refreshes>,
}

#[derive(Default)]
struct Refreshes {
    done: Duration,
    /// When the one running now began.
    since: Option<Instant>,
}

impl<'a> RoundClock<'a> {
    fn new(now: &'a (dyn Fn() -> Instant + Sync)) -> Self {
        Self {
            now,
            started: now(),
            refreshes: Mutex::default(),
        }
    }

    fn spent(&self) -> Duration {
        let refreshes = locked(&self.refreshes);
        let now = (self.now)();
        let running = refreshes
            .since
            .map(|since| now.saturating_duration_since(since));
        now.saturating_duration_since(self.started)
            .saturating_sub(refreshes.done + running.unwrap_or_default())
    }

    /// Runs `refresh` off the wall. The caller holds the releases' lock, so
    /// one runs at a time.
    fn refreshing<T>(&self, refresh: impl FnOnce() -> T) -> T {
        locked(&self.refreshes).since = Some((self.now)());
        let answer = refresh();
        let mut refreshes = locked(&self.refreshes);
        if let Some(since) = refreshes.since.take() {
            refreshes.done += (self.now)().saturating_duration_since(since);
        }
        answer
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn repository_name(repo: &Path) -> String {
    repo.file_name().map_or_else(
        || repo.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// How the reads of one repository ended.
enum RepoRead {
    Done,
    /// Its budget cut a read of `what`: the rest of it is not read.
    Cut {
        what: String,
    },
    /// A signal stopped a read: the round is leaving (t60).
    Interrupted,
}

/// The release source and the answers it last left in the cache.
struct Releases<'a> {
    source: &'a mut (dyn ReleaseSource + Send),
    answers: Arc<Waits>,
}

/// What the ordering of one round reads each repository with.
struct RoundReads<'a> {
    root: &'a Path,
    state_dir: &'a Path,
    releases: Option<Mutex<Releases<'a>>>,
    /// The answers cached when the round began.
    cached: Arc<Waits>,
    store: claim::Store,
    queue: Vec<greenlift_programme::programme::bumps::Entry>,
    now: i64,
    today: chrono::NaiveDate,
}

impl RoundReads<'_> {
    /// Lists `repo` and reads its maps through `gate`. A cut is judged after
    /// each step by [`Gate::was_cut`], since the reads swallow errors, and
    /// before what the step read is used or said.
    fn read_repository(
        &self,
        clock: &RoundClock<'_>,
        gate: &Gate,
        repo: &Path,
    ) -> (RepoFound, RepoRead) {
        let mut into = RepoFound::default();
        let listed = load::programmes_of(gate, repo);
        if matches!(&listed, Err(error) if error.is_interrupted()) {
            return (into, RepoRead::Interrupted);
        }
        if gate.was_cut() {
            let what = repository_name(repo);
            return (into, RepoRead::Cut { what });
        }
        let listed = match listed {
            Ok(listed) => listed,
            Err(error) => {
                into.found
                    .problems
                    .push(format!("{}: {error}", repo.display()));
                return (into, RepoRead::Done);
            }
        };
        if !listed.unreadable.is_empty() {
            into.found.problems.extend(
                listed
                    .notes
                    .iter()
                    .map(|note| format!("{}: {note}", repo.display())),
            );
        }
        // Skipped for lack of file descriptors: no note says so; the caller
        // prints one summary for them all.
        into.found.skipped.extend(listed.out_of_files);
        for one in listed.found {
            let (map, ended) = self.read_map(clock, gate, &one);
            into.append(map);
            match ended {
                RepoRead::Done => {}
                RepoRead::Cut { .. } | RepoRead::Interrupted => return (into, ended),
            }
        }
        (into, RepoRead::Done)
    }

    /// The answers to order `programme` by, its stale ones read first, and the
    /// stderr lines that read has to say.
    fn answers(
        &self,
        clock: &RoundClock<'_>,
        programme: &load::Programme,
    ) -> (Arc<Waits>, Vec<String>) {
        let Some(releases) = self.releases.as_ref().filter(|_| has_waits(programme)) else {
            return (Arc::clone(&self.cached), Vec::new());
        };
        let mut releases = locked(releases);
        let lines = clock.refreshing(|| {
            let source: &dyn ReleaseSource = &*releases.source;
            let lines = releases::refresh_stale([programme], self.state_dir, source, self.now);
            releases.answers = Arc::new(waits::load(&waits::cache_dir(self.state_dir)));
            lines
        });
        (Arc::clone(&releases.answers), lines)
    }

    /// Reads one map and, when it is driven, gives it its row.
    fn read_map(
        &self,
        clock: &RoundClock<'_>,
        gate: &Gate,
        one: &load::Found,
    ) -> (RepoFound, RepoRead) {
        let mut into = RepoFound::default();
        let repo_name = repository_name(&one.repo);
        let cut = || RepoRead::Cut {
            what: format!("{repo_name}/{}", one.slug),
        };
        let loaded = one.load_or_main(gate);
        if matches!(&loaded, Err(error) if error.is_interrupted()) {
            return (into, RepoRead::Interrupted);
        }
        if gate.was_cut() {
            return (into, cut());
        }
        let programme = match loaded {
            Ok((programme, notes)) => {
                into.lines
                    .extend(notes.iter().flat_map(|note| pass::drive_lines(note)));
                programme
            }
            Err(error) => {
                into.found
                    .problems
                    .push(format!("{}: {error}", one.dir().display()));
                return (into, RepoRead::Done);
            }
        };
        let Some(status) = programme.map.status() else {
            return (into, RepoRead::Done);
        };
        if !matches!(status, MapStatus::Approved | MapStatus::Standing) {
            return (into, RepoRead::Done);
        }
        let awaited = awaited_by(gate, self.root, &programme);
        if gate.was_cut() {
            return (into, cut());
        }
        let (answers, said) = self.answers(clock, &programme);
        into.lines.extend(said);
        let MapOrder {
            overdue,
            bumped_at,
            startable,
            unread,
        } = map_order(
            gate,
            &programme,
            (&self.store, &answers),
            (&repo_name, &one.slug),
            &self.queue,
            (self.now, self.today),
        );
        into.lines.extend(unread);
        if gate.was_cut() {
            return (into, cut());
        }
        into.found.awaited.extend(awaited);
        if startable {
            into.found.ready_repos.push(one.repo.clone());
        }
        let log = drive::programme_dir(self.state_dir, &claim::repo_key(&one.repo), &one.slug)
            .join("pass.log");
        let idle = std::fs::metadata(log)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|since| i64::try_from(since.as_secs()).ok())
            .unwrap_or(0);
        into.rows.push((
            bumped_at.map_or((true, 0), |at| (false, at)),
            !overdue,
            !matches!(status, MapStatus::Approved),
            idle,
            Target {
                label: format!("{repo_name}/{}", one.slug),
                slug: one.slug.clone(),
                dir: one.main_dir(),
            },
        ));
        (into, RepoRead::Done)
    }
}

/// Orders the eligible maps: a ready bumped ticket first (the oldest bump
/// first), then an overdue ready ticket, approved before standing, then the
/// programme idle longest.
pub(super) fn order_rows(rows: &mut [EligibleRow]) {
    rows.sort_by(|left, right| {
        (left.0, left.1, left.2, left.3, &left.4.label).cmp(&(
            right.0,
            right.1,
            right.2,
            right.3,
            &right.4.label,
        ))
    });
}

/// One eligible map with its sort key: not bumped (and the arrival of its
/// oldest ready bumped ticket), not overdue, not approved, idle seconds.
pub(super) type EligibleRow = ((bool, u64), bool, bool, i64, Target);

/// The maps a `drive` call runs, the problems met finding them, and the
/// directories skipped for lack of file descriptors.
#[derive(Default)]
pub(super) struct Eligible {
    pub(super) targets: Vec<Target>,
    pub(super) problems: Vec<String>,
    /// What the wall on the ordering's git reads left unread.
    pub(super) cut: Vec<CutRead>,
    pub(super) skipped: Vec<PathBuf>,
    /// Repositories whose ticket a pause of a driven map waits on.
    pub(super) awaited: Vec<String>,
    /// Repositories that could not be listed, asked or cloned back; said.
    pub(super) unlisted: Vec<String>,
    /// What a dry run would do before the passes.
    pub(super) notes: Vec<String>,
    /// The repositories holding a driven map with a ticket a pass may start,
    /// one entry per such map.
    pub(super) ready_repos: Vec<PathBuf>,
}

/// The root `drive --all` reads: `GREENLIFT_PROGRAMME_ROOT`, else the default.
pub(in crate::cli::programme) fn programme_root(
    gate: &greenlift_programme::programme::gitgate::Gate,
) -> Result<PathBuf, CliError> {
    match std::env::var_os("GREENLIFT_PROGRAMME_ROOT").filter(|root| !root.is_empty()) {
        Some(root) => Ok(PathBuf::from(root)),
        None => default_root(gate),
    }
}

/// The suffix of a failed spawn's warning: a full disk is named, since the
/// attempt is kept (t43).
pub(super) fn spawn_failure_cause(error: &std::io::Error) -> &'static str {
    if drive::run_disk_full(Some(error.to_string().as_bytes()), None) {
        " (disk_low: the attempt is kept)"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests;
