//! Map order and the eligible tickets of a pass.

use super::super::{default_root, now_unix, programme_error, CliError};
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
use greenlift_programme::programme::pause;
use greenlift_programme::programme::waits::{self, ReleaseSource, Waits};
use std::io::Write;
use std::path::{Path, PathBuf};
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

/// Whether a map has an overdue ready ticket, the arrival of its oldest
/// ready bumped one (f205), and whether it has a ready ticket a pass may
/// start. Standings that cannot be read order it last and start nothing.
fn map_order(
    gate: &greenlift_programme::programme::gitgate::Gate,
    programme: &greenlift_programme::programme::load::Programme,
    (store, waits): (&claim::Store, &Waits),
    (repo_name, slug): (&str, &str),
    queue: &[greenlift_programme::programme::bumps::Entry],
    (now, today): (i64, chrono::NaiveDate),
) -> (bool, Option<u64>, bool) {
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
            let startable_any = programme.tickets.keys().any(|id| startable(id));
            (overdue, bumped_at, startable_any)
        }
        Err(error) => {
            // A signal stopped the read, or its budget did, which the caller
            // says: neither is the map's standings being unreadable.
            if !error.is_interrupted() && !gate.was_cut() {
                eprintln!("greenlift: {slug}: standings unread, ordered as not overdue: {error}");
            }
            (false, None, false)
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
/// by what is ready now. Each repository's git reads run on their own
/// budget, out of the round's `wall`: what a budget cut is said in `cut`.
pub(super) fn eligible(
    gate: &greenlift_programme::programme::gitgate::Gate,
    root: &Path,
    state_dir: &Path,
    releases: Option<&dyn ReleaseSource>,
    wall: OrderingWall<'_>,
) -> Result<Eligible, CliError> {
    let repos = load::repositories_with_programmes(root).map_err(programme_error)?;
    // The bump queue is read once per tick; one that cannot be read orders nothing.
    let queue = Bumps::in_state_dir(state_dir)
        .list()
        .unwrap_or_else(|error| {
            eprintln!("greenlift: bump queue unread, no map ordered first: {error}");
            Vec::new()
        });
    let mut ordering = RoundReads {
        root,
        state_dir,
        releases,
        store: claim::Store::in_state_dir(state_dir),
        waits: waits::load(&waits::cache_dir(state_dir)),
        queue,
        now: now_unix(),
        today: chrono::Local::now().date_naive(),
        refreshing: Duration::ZERO,
        found: Eligible::default(),
        rows: Vec::new(),
    };
    let started = Instant::now();
    // holds-until: fewer than three repositories overrun their share in one
    // round; past that, those after them in path order go unread every round,
    // and the round would need to rotate the one it starts with.
    for (index, repo) in repos.iter().enumerate() {
        let spent = started.elapsed().saturating_sub(ordering.refreshing);
        let Some(share) = wall.share(spent) else {
            ordering
                .found
                .cut
                .push(wall.never_read(repos.len() - index));
            break;
        };
        match ordering.read_repository(&gate.budgeted(share), repo) {
            RepoRead::Done => {}
            RepoRead::Cut { what } => {
                let rest = format!("the rest of {}", repository_name(repo));
                ordering.found.cut.push(wall.cut_read(what, &rest, share));
            }
            RepoRead::Interrupted => break,
        }
    }
    let RoundReads {
        mut found,
        mut rows,
        ..
    } = ordering;
    order_rows(&mut rows);
    found.targets = rows.into_iter().map(|row| row.4).collect();
    Ok(found)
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

/// What the ordering of one round reads each repository with, and what it
/// has found so far.
struct RoundReads<'a> {
    root: &'a Path,
    state_dir: &'a Path,
    releases: Option<&'a dyn ReleaseSource>,
    store: claim::Store,
    waits: Waits,
    queue: Vec<greenlift_programme::programme::bumps::Entry>,
    now: i64,
    today: chrono::NaiveDate,
    /// The time spent refreshing releases, which the round's wall leaves out.
    refreshing: Duration,
    found: Eligible,
    rows: Vec<EligibleRow>,
}

impl RoundReads<'_> {
    /// Lists `repo` and reads its maps through `gate`. A cut is judged after
    /// each step by [`Gate::was_cut`], since the reads swallow errors, and
    /// before what the step read is used or said.
    fn read_repository(&mut self, gate: &Gate, repo: &Path) -> RepoRead {
        let listed = load::programmes_of(gate, repo);
        if matches!(&listed, Err(error) if error.is_interrupted()) {
            return RepoRead::Interrupted;
        }
        if gate.was_cut() {
            return RepoRead::Cut {
                what: repository_name(repo),
            };
        }
        let listed = match listed {
            Ok(listed) => listed,
            Err(error) => {
                self.found
                    .problems
                    .push(format!("{}: {error}", repo.display()));
                return RepoRead::Done;
            }
        };
        if !listed.unreadable.is_empty() {
            self.found.problems.extend(
                listed
                    .notes
                    .iter()
                    .map(|note| format!("{}: {note}", repo.display())),
            );
        }
        // Skipped for lack of file descriptors: no note says so; the caller
        // prints one summary for them all.
        self.found.skipped.extend(listed.out_of_files);
        for one in listed.found {
            match self.read_map(gate, &one) {
                RepoRead::Done => {}
                ended @ (RepoRead::Cut { .. } | RepoRead::Interrupted) => return ended,
            }
        }
        RepoRead::Done
    }

    /// Reads one map and, when it is driven, gives it its row.
    fn read_map(&mut self, gate: &Gate, one: &load::Found) -> RepoRead {
        let repo_name = repository_name(&one.repo);
        let cut = || RepoRead::Cut {
            what: format!("{repo_name}/{}", one.slug),
        };
        let loaded = one.load_or_main(gate);
        if matches!(&loaded, Err(error) if error.is_interrupted()) {
            return RepoRead::Interrupted;
        }
        if gate.was_cut() {
            return cut();
        }
        let programme = match loaded {
            Ok((programme, notes)) => {
                for note in &notes {
                    eprintln!("greenlift: {note}");
                }
                programme
            }
            Err(error) => {
                self.found
                    .problems
                    .push(format!("{}: {error}", one.dir().display()));
                return RepoRead::Done;
            }
        };
        let Some(status) = programme.map.status() else {
            return RepoRead::Done;
        };
        if !matches!(status, MapStatus::Approved | MapStatus::Standing) {
            return RepoRead::Done;
        }
        let awaited = awaited_by(gate, self.root, &programme);
        if gate.was_cut() {
            return cut();
        }
        if let (Some(source), true) = (self.releases, has_waits(&programme)) {
            let asked = Instant::now();
            for failure in releases::refresh_stale([&programme], self.state_dir, source, self.now) {
                eprintln!("{failure}");
            }
            self.waits = waits::load(&waits::cache_dir(self.state_dir));
            self.refreshing += asked.elapsed();
        }
        let (overdue, bumped_at, startable) = map_order(
            gate,
            &programme,
            (&self.store, &self.waits),
            (&repo_name, &one.slug),
            &self.queue,
            (self.now, self.today),
        );
        if gate.was_cut() {
            return cut();
        }
        self.found.awaited.extend(awaited);
        if startable {
            self.found.ready_repos.push(one.repo.clone());
        }
        let log = drive::programme_dir(self.state_dir, &claim::repo_key(&one.repo), &one.slug)
            .join("pass.log");
        let idle = std::fs::metadata(log)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|since| i64::try_from(since.as_secs()).ok())
            .unwrap_or(0);
        self.rows.push((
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
        RepoRead::Done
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
