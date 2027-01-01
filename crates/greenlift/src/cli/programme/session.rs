//! `greenlift programme session` and `release`: the session's view of its claims.

use crate::cli::ctx::say;
use crate::cli::outcome::{CliError, CliOutcome};
use greenlift::shared_state::node::TASK_HOLDER_PREFIX;
use greenlift::shared_state::tick::RowChange;
use greenlift_programme::programme::analysis::{self, Counts, Standing};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::frontier::order_frontier;
use greenlift_programme::programme::load::{self, main_checkout, ProgrammeError};
use greenlift_programme::programme::model::Ticket;
use serde::Serialize;
use std::path::{Path, PathBuf};

use super::check::resolve_dir;
use super::claim_cli::{
    claim_io, claim_outcome, claim_store, claim_target, dir_argument, dir_name, shell_quote,
    writing_session, Loaded,
};
use super::hold::{release_core, release_state, ClaimSite, Sweep};
use super::waits::WaitRow;
use super::{now_unix, print_stdout, programme_error, Fetch, Format};

/// Why the null answer of `programme session` has no programme.
#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Absence {
    None,
    Expired,
}

/// The answer of `programme session` when the session holds no claim.
#[derive(Serialize)]
struct NoProgrammeView {
    programme: Option<()>,
    reason: Absence,
}

#[derive(Serialize)]
struct SessionAnswer<T: Serialize> {
    programme: T,
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum StatusView {
    Closed,
    Frontier,
    Blocked,
    Waiting,
    InFlight,
    Held,
    OutOfScope,
}

impl From<&Standing> for StatusView {
    fn from(standing: &Standing) -> Self {
        match standing {
            Standing::Frontier => Self::Frontier,
            Standing::Blocked(_) => Self::Blocked,
            Standing::Waiting(_) => Self::Waiting,
            Standing::InFlight { .. } => Self::InFlight,
            Standing::Held(_) | Standing::Review(_) => Self::Held,
            Standing::Closed => Self::Closed,
            Standing::OutOfScope => Self::OutOfScope,
        }
    }
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum KindView {
    Work,
}

impl From<claim::Kind> for KindView {
    fn from(kind: claim::Kind) -> Self {
        match kind {
            claim::Kind::Work => Self::Work,
        }
    }
}

impl KindView {
    fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
        }
    }
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum HolderView {
    #[serde(rename = "self")]
    Own,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

#[derive(Serialize)]
struct CountsView {
    open: usize,
    frontier: usize,
    blocked: usize,
    in_flight: usize,
    #[serde(skip_serializing_if = "is_zero")]
    held: usize,
    #[serde(skip_serializing_if = "is_zero")]
    waiting: usize,
    closed: usize,
    out_of_scope: usize,
}

impl From<Counts> for CountsView {
    fn from(counts: Counts) -> Self {
        Self {
            open: counts.open,
            frontier: counts.frontier,
            blocked: counts.blocked,
            in_flight: counts.in_flight,
            held: counts.held,
            waiting: counts.waiting,
            closed: counts.closed,
            out_of_scope: counts.out_of_scope,
        }
    }
}

#[derive(Serialize)]
struct TicketView {
    id: String,
    name: String,
    status: StatusView,
    blocked_by: Vec<String>,
    open_blockers: Vec<String>,
    dependents: Vec<String>,
    due: Option<String>,
    held: bool,
    /// The unmet `waits_on` conditions of a waiting ticket.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    waits_on: Vec<WaitRow>,
}

/// A held claim whose map was read.
#[derive(Serialize)]
struct MapView {
    repo: String,
    slug: String,
    ticket: String,
    kind: KindView,
    holder: HolderView,
    counts: CountsView,
    tickets: Vec<TicketView>,
    ready: Vec<String>,
}

/// A held claim whose map could not be read.
#[derive(Serialize)]
struct FailedView {
    repo: String,
    slug: String,
    ticket: String,
    kind: KindView,
    error: String,
}

/// Why the map of a claimed programme could not be read.
enum MapFailure {
    RepoGone,
    NotInMap { id: String },
    Programme(CliError),
}

impl std::fmt::Display for MapFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RepoGone => f.write_str("the repository is gone"),
            Self::NotInMap { id } => write!(f, "ticket {id} is not in the map"),
            Self::Programme(error) => write!(f, "{error}"),
        }
    }
}

impl From<CliError> for MapFailure {
    fn from(error: CliError) -> Self {
        Self::Programme(error)
    }
}

impl From<ProgrammeError> for MapFailure {
    fn from(error: ProgrammeError) -> Self {
        Self::Programme(programme_error(error))
    }
}

/// Where the map of a claimed programme is, in order: the programme under
/// `dir` (or its main checkout) when `dir` is in the claim's repository (by
/// repo key); else under the repository path the claim recorded, when it
/// holds the programme; else under that path's main checkout.
fn session_map_dir(
    gate: &greenlift_programme::programme::gitgate::Gate,
    held: &claim::SessionClaim,
    dir: Option<&Path>,
) -> Result<PathBuf, MapFailure> {
    let relative = Path::new("docs").join("programmes").join(&held.key.slug);
    if let Some(dir) = dir {
        let same_repo = load::git_common_dir(gate, dir)
            .is_ok_and(|common| claim::repo_key(&common) == held.key.repo_key);
        if same_repo {
            let here = dir.join(&relative);
            if here.is_dir() {
                return Ok(here);
            }
            if let Ok(main) = main_checkout(gate, dir) {
                let in_main = main.join(&relative);
                if in_main.is_dir() {
                    return Ok(in_main);
                }
            }
        }
    }
    let recorded = Path::new(&held.claim.repo);
    if held.claim.repo.is_empty() || !recorded.exists() {
        return Err(MapFailure::RepoGone);
    }
    let here = recorded.join(&relative);
    if here.is_dir() {
        return Ok(here);
    }
    Ok(main_checkout(gate, recorded)?.join(relative))
}

fn waiting_rows(standing: &Standing) -> Vec<WaitRow> {
    match standing {
        Standing::Waiting(conditions) => conditions.iter().map(WaitRow::from).collect(),
        Standing::Frontier
        | Standing::Blocked(_)
        | Standing::InFlight { .. }
        | Standing::Held(_)
        | Standing::Review(_)
        | Standing::Closed
        | Standing::OutOfScope => Vec::new(),
    }
}

fn session_map_view(
    gate: &greenlift_programme::programme::gitgate::Gate,
    held: &claim::SessionClaim,
    programme_dir: &Path,
    store: &claim::Store,
    fetch: Fetch,
    now: i64,
) -> Result<MapView, MapFailure> {
    let found = resolve_dir(gate, programme_dir, fetch)?;
    let programme = found.load(gate)?;
    let standings = programme.standings(gate, Some(store), &super::view_waits(), now)?;
    if !programme.tickets.contains_key(&held.id) {
        return Err(MapFailure::NotInMap {
            id: held.id.clone(),
        });
    }
    let mut ready: Vec<&Ticket> =
        greenlift_programme::programme::frontier::ready_tickets(&programme, &standings).collect();
    order_frontier(&mut ready, |ticket| ticket.due);
    let relations = analysis::relations(&programme.tickets, &standings);
    let tickets = programme
        .tickets
        .values()
        .map(|ticket| {
            let standing = &standings[&ticket.id];
            let related = relations.get(&ticket.id).cloned().unwrap_or_default();
            TicketView {
                id: ticket.id.clone(),
                name: ticket.name.clone(),
                status: StatusView::from(standing),
                blocked_by: ticket.blocked_by.clone(),
                open_blockers: related.open_blockers,
                dependents: related.dependents,
                due: ticket.due.map(|date| date.to_string()),
                held: matches!(standing, Standing::InFlight { .. }),
                waits_on: waiting_rows(standing),
            }
        })
        .collect();
    Ok(MapView {
        repo: dir_name(&programme.repo_dir),
        slug: held.key.slug.clone(),
        ticket: held.id.clone(),
        kind: held.claim.kind.into(),
        holder: HolderView::Own,
        counts: analysis::counts(&standings).into(),
        tickets,
        ready: ready.iter().map(|ticket| ticket.id.clone()).collect(),
    })
}

fn json_line<T: Serialize>(answer: &T) -> Result<String, CliError> {
    serde_json::to_string(answer)
        .map(|text| format!("{text}\n"))
        .map_err(|cause| CliError::Operational {
            operation: "programme session: encoding the answer",
            cause: Box::new(cause),
        })
}

// holds-until: 2027-03-01 — this function is split into its read and its report once the fleet-orchestrator tickets settle
/// `greenlift programme session`: which programme ticket `session` holds by
/// claim, with the programme's tickets, for the plugin's pane. Read-only:
/// no claim is swept, refreshed or written.
pub(crate) fn session_command(
    session: Option<&str>,
    dir: Option<&Path>,
    format: Format,
    fetch: Fetch,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let session = match writing_session(session) {
        Ok(session) => session,
        Err(CliError::Usage { .. }) => {
            say("greenlift: no session id");
            say("next: pass --session <id>");
            return Ok(CliOutcome::InvalidInput);
        }
        Err(other) => return Err(other),
    };
    let store = claim_store()?;
    let now = now_unix();
    let own = store.claims_of(&session, now).map_err(claim_io)?;
    let held = match claim::resolve_session(&own) {
        claim::Resolution::Claimed(claim) => claim,
        claim::Resolution::Nothing { expired } => {
            let reason = if expired {
                Absence::Expired
            } else {
                Absence::None
            };
            let out = match (format, reason) {
                (Format::Json, reason) => json_line(&NoProgrammeView {
                    programme: None,
                    reason,
                })?,
                (Format::Text, Absence::Expired) => "programme claim expired\n".to_string(),
                (Format::Text, Absence::None) => "no programme claim\n".to_string(),
            };
            print_stdout(&out)?;
            return Ok(CliOutcome::Accepted);
        }
    };
    let cwd = std::env::current_dir().ok(); // only locates the map: without it the claim's own path is tried
    let dir = dir.map(Path::to_path_buf).or(cwd);
    let map = session_map_dir(gate, &held, dir.as_deref()).and_then(|programme_dir| {
        session_map_view(gate, &held, &programme_dir, &store, fetch, now)
    });
    match map {
        Ok(view) => {
            let out = match format {
                Format::Json => json_line(&SessionAnswer { programme: &view })?,
                Format::Text => format!("{} {} ({})\n", view.slug, view.ticket, view.kind.as_str()),
            };
            print_stdout(&out)?;
            Ok(CliOutcome::Accepted)
        }
        Err(failure) => {
            let repo = dir_name(Path::new(&held.claim.repo));
            let (slug, ticket) = (&held.key.slug, &held.id);
            let kind = KindView::from(held.claim.kind);
            match format {
                Format::Json => {
                    let out = json_line(&SessionAnswer {
                        programme: FailedView {
                            repo,
                            slug: slug.clone(),
                            ticket: ticket.clone(),
                            kind,
                            error: failure.to_string(),
                        },
                    })?;
                    print_stdout(&out)?;
                    Ok(CliOutcome::Accepted)
                }
                Format::Text => {
                    print_stdout(&format!("{slug} {ticket} ({})\n", kind.as_str()))?;
                    say(format_args!("greenlift: {repo} {slug}: {failure}"));
                    // The session is named, so the hint releases this
                    // session's claim whatever the shell's environment holds.
                    let release = format!(
                        "greenlift programme release {} {} --session {}",
                        shell_quote(slug),
                        shell_quote(ticket),
                        shell_quote(&session)
                    );
                    let map_dir =
                        shell_quote(&format!("{}/docs/programmes/{slug}", held.claim.repo));
                    match &failure {
                        // `release` finds the map through `--dir` too, so both
                        // choices need a checkout of the repository.
                        MapFailure::RepoGone => say(format_args!(
                            "next: rerun with --dir <a checkout of {repo}>, or {release} --dir <a checkout of {repo}>"
                        )),
                        MapFailure::NotInMap { .. } => {
                            say(format_args!("next: fix the map at {map_dir}, or {release}"))
                        }
                        MapFailure::Programme(_) => {
                            say(format_args!("next: greenlift programme show {map_dir}"))
                        }
                    }
                    Ok(CliOutcome::OperationalFailure)
                }
            }
        }
    }
}

pub(crate) fn release_command(
    slug: &str,
    id: &str,
    dir: Option<&Path>,
    session: Option<&str>,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let session = writing_session(session)?;
    let store = claim_store()?;
    let now = now_unix();
    let Loaded { state, .. } = claim_target(gate, slug, dir, &store, now)?;
    let id = match super::resolve_in_state(&state, slug, id) {
        Ok(stem) => stem,
        Err(outcome) => return Ok(outcome),
    };
    let id = id.as_str();
    let repo = &state.repo;
    // The session named, so the retry releases that claim and no other.
    let retry = format!(
        "greenlift programme release {slug} {id}{} --session {}",
        dir_argument(dir),
        shell_quote(&session)
    );
    let (shared, node) = release_state(crate::cli::ctx::shared_state());
    let site = ClaimSite {
        shared: &shared,
        store: &store,
        state: &state,
        node: &node,
    };
    let released = release_core(
        &site,
        id,
        &session,
        RowChange::Keep,
        Sweep::ClosedTickets,
        now,
    );
    match released {
        Err(error) => claim_outcome(error, &retry),
        Ok(claim::Released::Released) => {
            // Under a task grant only the claim file went.
            let kept = shared.task_scope().map_or_else(String::new, |scope| {
                format!(
                    " (claim file only; the shared hold stays with {TASK_HOLDER_PREFIX}{scope} until the \
                     launcher or the TTL ends it)"
                )
            });
            say(format_args!("greenlift: released {repo} {slug} {id}{kept}"));
            Ok(CliOutcome::Accepted)
        }
        Ok(claim::Released::Absent) => Ok(CliOutcome::Accepted),
        Ok(claim::Released::NotHolder { holder }) => {
            say(format_args!(
                "greenlift: {repo} {slug} {id} is held by {}, not this session",
                holder.short()
            ));
            let ends = match &holder {
                claim::Holder::Session {
                    kind: claim::Kind::Work,
                    ..
                } => format!(
                    "at its holder's SessionEnd or after {} h",
                    claim::WORK_HOLD_SECS / 3600
                ),
                claim::Holder::Unreadable => format!(
                    "once its file is {} s old, when it stops counting",
                    claim::UNPARSEABLE_HOLD_SECS
                ),
            };
            say(format_args!("next: nothing to release; it ends {ends}"));
            Ok(CliOutcome::Blocked)
        }
    }
}
