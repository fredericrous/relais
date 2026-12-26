//! Map order and the eligible tickets of a pass.

use super::super::check::load_listed;
use super::super::{default_root, now_unix, programme_error, CliError};
use super::releases;
use super::CapacityAnswer;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::bumps::Bumps;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive;
use greenlift_programme::programme::load;
use greenlift_programme::programme::model::{MapStatus, Status, Ticket, Until};
use greenlift_programme::programme::pause;
use greenlift_programme::programme::waits::{self, ReleaseSource, Waits};
use std::io::Write;
use std::path::{Path, PathBuf};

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

/// Whether a map has an overdue ready ticket, and the arrival of its oldest
/// ready bumped one (f205). Standings that cannot be read order it last.
fn map_order(
    gate: &greenlift_programme::programme::gitgate::Gate,
    programme: &greenlift_programme::programme::load::Programme,
    (store, waits): (&claim::Store, &Waits),
    (repo_name, slug): (&str, &str),
    queue: &[greenlift_programme::programme::bumps::Entry],
    (now, today): (i64, chrono::NaiveDate),
) -> (bool, Option<u64>) {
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
            (overdue, bumped_at)
        }
        Err(error) => {
            // A signal stopped the read: the round is leaving, so say nothing.
            if !error.is_interrupted() {
                eprintln!("greenlift: {slug}: standings unread, ordered as not overdue: {error}");
            }
            (false, None)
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
/// by what is ready now.
pub(super) fn eligible(
    gate: &greenlift_programme::programme::gitgate::Gate,
    root: &Path,
    state_dir: &Path,
    releases: Option<&dyn ReleaseSource>,
) -> Result<Eligible, CliError> {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let mut skipped = Vec::new();
    for repo in load::repositories_with_programmes(root).map_err(programme_error)? {
        match load::programmes_of(gate, &repo) {
            Ok(listed) => {
                if !listed.unreadable.is_empty() {
                    problems.extend(
                        listed
                            .notes
                            .iter()
                            .map(|note| format!("{}: {note}", repo.display())),
                    );
                }
                // Skipped for lack of file descriptors: no note says so;
                // the caller prints one summary for them all.
                skipped.extend(listed.out_of_files);
                found.extend(listed.found);
            }
            // A signal stopped the listing: the round is leaving (t60).
            Err(error) if error.is_interrupted() => break,
            Err(error) => problems.push(format!("{}: {error}", repo.display())),
        }
    }
    let store = claim::Store::in_state_dir(state_dir);
    let mut waits = waits::load(&waits::cache_dir(state_dir));
    let now = now_unix();
    let today = chrono::Local::now().date_naive();
    // The bump queue is read once per tick; one that cannot be read orders nothing.
    let queue = Bumps::in_state_dir(state_dir)
        .list()
        .unwrap_or_else(|error| {
            eprintln!("greenlift: bump queue unread, no map ordered first: {error}");
            Vec::new()
        });
    let mut awaited = Vec::new();
    let mut rows: Vec<EligibleRow> = Vec::new();
    for one in found {
        let programme = match load_listed(gate, &one) {
            Ok(programme) => programme,
            Err(error) if error.is_interrupted() => break,
            Err(error) => {
                problems.push(format!("{}: {error}", one.dir().display()));
                continue;
            }
        };
        let Some(status) = programme.map.status() else {
            continue;
        };
        if !matches!(status, MapStatus::Approved | MapStatus::Standing) {
            continue;
        }
        awaited.extend(awaited_by(gate, root, &programme));
        if let (Some(source), true) = (releases, has_waits(&programme)) {
            for failure in releases::refresh_stale([&programme], state_dir, source, now) {
                eprintln!("{failure}");
            }
            waits = waits::load(&waits::cache_dir(state_dir));
        }
        let repo_name = one.repo.file_name().map_or_else(
            || one.repo.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let (overdue, bumped_at) = map_order(
            gate,
            &programme,
            (&store, &waits),
            (&repo_name, &one.slug),
            &queue,
            (now, today),
        );
        let log = drive::programme_dir(state_dir, &claim::repo_key(&one.repo), &one.slug)
            .join("pass.log");
        let idle = std::fs::metadata(log)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|since| i64::try_from(since.as_secs()).ok())
            .unwrap_or(0);
        rows.push((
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
    }
    order_rows(&mut rows);
    Ok(Eligible {
        targets: rows.into_iter().map(|row| row.4).collect(),
        problems,
        skipped,
        awaited,
        unlisted: Vec::new(),
        notes: Vec::new(),
    })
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
    pub(super) skipped: Vec<PathBuf>,
    /// Repositories whose ticket a pause of a driven map waits on.
    pub(super) awaited: Vec<String>,
    /// Repositories that could not be listed, asked or cloned back; said.
    pub(super) unlisted: Vec<String>,
    /// What a dry run would do before the passes.
    pub(super) notes: Vec<String>,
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
