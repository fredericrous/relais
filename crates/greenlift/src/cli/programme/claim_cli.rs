//! The claim plumbing the claiming commands share: the writing session, the claim store, and the lines a refused claim prints.

use crate::cli::outcome::{CliError, CliOutcome};
use greenlift::shared_state::Selection;
use greenlift_programme::programme::analysis::{Holder, Standing};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive;
use greenlift_programme::programme::frontier::order_frontier;
use greenlift_programme::programme::load::{main_checkout, Found, ProgrammeError, Source};
use greenlift_programme::programme::model::{ClaimRefusal, MapDoc, MapMetadata, Ticket};
use greenlift_programme::programme::watch::resume;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::check::resolve_dir;
use super::{programme_error, Fetch};

/// The session id a claim command writes under: `--session`, else the
/// environment's. The parent-PID fallback names a terminal tab, not a
/// session, and a claim under it would never be released by its owner.
pub(super) fn writing_session(explicit: Option<&str>) -> Result<String, CliError> {
    use greenlift::coordinator::{resolve_session, SessionSource};
    if let Some(session) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(session.to_string());
    }
    let resolved = resolve_session();
    match resolved.source {
        SessionSource::ParentPidFallback => Err(CliError::Usage {
            detail: "no session id: pass --session <id>, or set GREENLIFT_SESSION_ID or CLAUDE_CODE_SESSION_ID"
                .to_string(),
        }),
        SessionSource::Override | SessionSource::ClaudeCode => Ok(resolved.id),
    }
}

pub(super) fn claim_store() -> Result<claim::Store, CliError> {
    let state = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    Ok(claim::Store::in_state_dir(&state))
}

pub(super) fn claim_io(error: claim::ClaimError) -> CliError {
    CliError::Operational {
        operation: "programme claims",
        cause: Box::new(error),
    }
}

/// The self-healing write of the merge driver's config, run before a claim
/// or a launch: silent when nothing changed, one stderr line when it wrote
/// or could not. It never changes the caller's exit code.
pub(super) fn heal_merge_driver(dir: &Path) {
    let greenlift = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => {
            eprintln!(
                "greenlift: warning: could not locate this binary to set the programme-map merge driver ({error}); run: {}",
                greenlift_programme::programme::merge_driver::FIX_COMMAND
            );
            return;
        }
    };
    let outcome = greenlift_programme::programme::merge_driver::heal(dir, &greenlift);
    if let Some(line) = greenlift_programme::programme::merge_driver::heal_line(&outcome) {
        eprintln!("{line}");
    }
}

/// A claim failure as the command's outcome: a lock that stayed held is
/// exit 1 with the retry command on stderr; anything else is an error.
pub(super) fn claim_outcome(error: claim::ClaimError, retry: &str) -> Result<CliOutcome, CliError> {
    match error {
        claim::ClaimError::LockTimeout { .. } => {
            eprintln!("greenlift: {error}");
            eprintln!("next: {retry}");
            Ok(CliOutcome::OperationalFailure)
        }
        claim::ClaimError::Io { .. } | claim::ClaimError::Encode { .. } => Err(claim_io(error)),
    }
}

/// Moves the session's other `work` claims to `now` after a claim command
/// has done its own work. Best effort: the programme locks are waited for
/// up to `ONCE_GRACE` in total, and a failure or a lock still busy is a warning on
/// stderr, never the command's exit status, because the claim the person
/// asked for is already written.
pub(super) fn refresh_session_best_effort(
    state: &std::sync::Arc<dyn greenlift::shared_state::SharedState>,
    store: &claim::Store,
    session: &str,
    now: i64,
) {
    let pass = greenlift::shared_state::node::refresh_session(state, store, session, now, None);
    if let Err(error) = pass.shared {
        eprintln!("greenlift: warning: shared claims: {error}");
    }
    match pass.local {
        Ok(pass) => {
            for line in pass.failure_lines() {
                eprintln!("greenlift: warning: {line}");
            }
            let busy = pass.skipped.saturating_sub(pass.failures.len());
            if busy > 0 {
                eprintln!(
                    "greenlift: warning: {busy} programme(s) were busy; your other claims there refresh at your next claim"
                );
            }
        }
        Err(error) => eprintln!("greenlift: warning: claims: {error}"),
    }
}

pub(super) fn dir_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// `text` as one shell word: unchanged when it holds only characters a
/// shell leaves alone, else single-quoted.
pub(super) fn shell_quote(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:=@%+,".contains(c));
    if plain {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// ` --dir <dir>` for a suggested command, or nothing without `--dir`.
pub(super) fn dir_argument(dir: Option<&Path>) -> String {
    dir.map_or_else(String::new, |dir| {
        format!(" --dir {}", shell_quote(&dir.to_string_lossy()))
    })
}

/// A programme read for selection and claiming, with the directory it was
/// read from.
pub(super) struct Loaded {
    pub(super) state: claim::ProgrammeState,
    pub(super) ticket_repos: TicketRepos,
    pub(super) dir: PathBuf,
    pub(super) map: MapDoc,
    pub(super) paused: Option<greenlift_programme::programme::pause::Held>,
    pub(super) source: Source,
}

/// Why a claim on a ticket of the map at `dir` is refused, as the line
/// `claim` prints: the reason and the next step, then where the
/// map was read from when that was a ref, which a fetch may have outdated.
pub(super) fn claim_refusal_line(
    slug: &str,
    refusal: ClaimRefusal,
    dir: &Path,
    source: &Source,
) -> String {
    let reason = match refusal {
        ClaimRefusal::Proposed => {
            format!("{slug} is proposed: approve it first (programme skill, Chart step 5)")
        }
        ClaimRefusal::Abandoned => {
            format!("{slug} is abandoned: file new work in the follow-ups map")
        }
        ClaimRefusal::InvalidStatus => invalid_map_line(slug, dir),
    };
    match source {
        Source::WorkingTree => reason,
        Source::Ref(rev) => {
            format!("{reason} (read from {rev}; git fetch origin if the approval just merged)")
        }
    }
}

/// Whether the tick drives the map: `approved` or `standing` (ADR-0097). A
/// legacy map has no tick, and a hand drive stays as it was.
pub(super) fn tick_driven(map: &MapDoc) -> bool {
    use greenlift_programme::programme::model::MapStatus;
    matches!(
        map.metadata,
        MapMetadata::Set {
            status: MapStatus::Approved | MapStatus::Standing,
            ..
        }
    )
}

/// The refusal of a hand `claim` or `launch` on a map the tick drives: the
/// tick is the one driver, nothing was claimed or started, and the way on:
/// a ticket a held or ended launch pins is released with `rearm --held`
/// (f280), else the map is paused to drive by hand. Where relais state was
/// not migrated, [`unmigrated_state_lines`] replace the pause advice.
pub(super) fn refuse_tick_driven(
    slug: &str,
    state: &claim::ProgrammeState,
    id: &str,
    dir: Option<&Path>,
) -> CliOutcome {
    let repo = &state.repo;
    eprintln!("greenlift: refused: {repo} {slug} {id}: {slug} is driven by the tick");
    eprintln!("nothing claimed, nothing started");
    let unmigrated = unmigrated_state_lines();
    for line in unmigrated.iter().flatten() {
        eprintln!("{line}");
    }
    if let Some((name, store)) = held_in_store(slug, state, id) {
        eprintln!("next: greenlift programme rearm {name} --held --ticket {id}");
        if store.held_event(id).is_ok() {
            eprintln!("or, to judge it again instead of starting it:");
            eprintln!(
                "next: greenlift programme rearm {slug} --rerun --ticket {id}{}",
                dir_argument(dir)
            );
        }
    }
    if unmigrated.is_none() {
        eprintln!("next: set `pause` in map.md to drive by hand");
    }
    CliOutcome::NeedsDecision
}

/// What follows a refusal when the claims were read from the default state
/// directory while a real relais one stands beside it: a claim made there is
/// not seen, so the refusal may come from state that was not migrated. None
/// under `GREENLIFT_STATE_DIR`, which `migrate` refuses.
pub(super) fn unmigrated_state_lines() -> Option<[String; 5]> {
    let greenlift::migrate::Unmigrated { state, old } = greenlift::migrate::unmigrated_state()?;
    Some([
        format!("claims are read from {}", state.display()),
        format!("relais state is also at {}", old.display()),
        "a claim made there is not seen here".to_string(),
        "once the relais state is migrated, retry this command".to_string(),
        "next: greenlift migrate --dry-run".to_string(),
    ])
}

/// The refusal of a whole `tick` or `drive` pass while relais state was not
/// migrated: the claims made there are not seen, so a pass could start
/// tickets already being worked. None when the pass may run.
pub(super) fn refuse_unmigrated(pass: &str) -> Option<CliOutcome> {
    let lines = unmigrated_state_lines()?;
    // The refused launchd job appends here every minute and `prune` is never
    // reached, so the cap is applied on this path too.
    if let Some(unmigrated) = greenlift::migrate::unmigrated_state() {
        resume::cap_launchd_log(&resume::watch_dir(&unmigrated.state));
    }
    eprintln!(
        "greenlift: refused: programme {pass}: relais state is not migrated; nothing started"
    );
    for line in &lines {
        eprintln!("{line}");
    }
    Some(CliOutcome::Blocked)
}

/// The drive store's full name (what `rearm` takes, unique where a slug is
/// not) and the store, when it holds a `Held` or `Ended` event for `id`. A
/// store that cannot be read holds nothing, and says why on stderr.
fn held_in_store(
    slug: &str,
    state: &claim::ProgrammeState,
    id: &str,
) -> Option<(String, drive::Store)> {
    let state_dir = greenlift_core::paths::state_dir().ok()?;
    let dir = drive::programme_dir(&state_dir, &state.key.repo_key, slug);
    let path = dir.join("events.json");
    let store = match drive::Store::read(&path) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("greenlift: could not read {}: {error}", path.display());
            return None;
        }
    };
    if !store.holds_ticket(id) {
        return None;
    }
    let name = dir.file_name()?.to_string_lossy().into_owned();
    Some((name, store))
}

/// Why a paused programme starts nothing: its reason and `until`.
pub(super) fn paused_line(
    slug: &str,
    held: &greenlift_programme::programme::pause::Held,
) -> String {
    format!("{slug} is paused: {}", held.line())
}

fn invalid_map_line(slug: &str, dir: &Path) -> String {
    format!(
        "{slug} has invalid map status: run greenlift programme check {}",
        shell_quote(&dir.to_string_lossy())
    )
}

/// What `next` skips a map that is not runnable with: the line it prints
/// and the outcome of asking for it by name.
pub(super) struct Skipped {
    pub(super) line: String,
    pub(super) outcome: CliOutcome,
    pub(super) kind: SkipKind,
}

/// Why a map is not runnable, as far as the parked path cares.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SkipKind {
    Invalid,
    Proposed,
    Finished,
    Paused,
}

pub(super) fn skipped(
    slug: &str,
    map: &MapDoc,
    paused: Option<&greenlift_programme::programme::pause::Held>,
    dir: &Path,
    source: &Source,
) -> Option<Skipped> {
    if map.runnable() {
        return paused.map(|held| Skipped {
            line: paused_line(slug, held),
            outcome: CliOutcome::Parked,
            kind: SkipKind::Paused,
        });
    }
    let parked = |line: String, kind: SkipKind| Skipped {
        line,
        outcome: CliOutcome::Parked,
        kind,
    };
    Some(match map.metadata {
        MapMetadata::Invalid => Skipped {
            line: invalid_map_line(slug, dir),
            outcome: CliOutcome::InvalidInput,
            kind: SkipKind::Invalid,
        },
        MapMetadata::Legacy | MapMetadata::Set { .. } => match map.claim_refusal() {
            Some(refusal) => parked(
                claim_refusal_line(slug, refusal, dir, source),
                if map.awaits_approval() {
                    SkipKind::Proposed
                } else {
                    SkipKind::Finished
                },
            ),
            None => parked(
                format!("{slug} is {}: nothing left to pick", map.status_label()),
                SkipKind::Finished,
            ),
        },
    })
}

/// The repositories the board is asked about for each open ticket of a
/// programme: the map's own and the ticket's `repos`, by ticket id.
type TicketRepos = BTreeMap<String, Vec<String>>;

pub(super) fn programme_state(
    gate: &greenlift_programme::programme::gitgate::Gate,
    found: &Found,
    store: &claim::Store,
    now: i64,
) -> Result<
    (
        claim::ProgrammeState,
        TicketRepos,
        MapDoc,
        Option<greenlift_programme::programme::pause::Held>,
    ),
    CliError,
> {
    use greenlift_programme::programme::model::Status;
    let programme = found.load(gate).map_err(programme_error)?;
    let paused = programme.paused(gate, chrono::Local::now().date_naive());
    let standings = programme
        .standings(gate, Some(store), &super::view_waits(), now)
        .map_err(programme_error)?;
    let key = programme.claim_key(gate).map_err(programme_error)?;
    // Only a shared primary asks for it: a local node makes no git call more.
    let shared_repo_key = match crate::cli::ctx::selected_state() {
        Selection::Local => None,
        Selection::External => programme.shared_repo_key(gate).map_err(programme_error)?,
    };
    let mut ready: Vec<&Ticket> =
        greenlift_programme::programme::frontier::ready_tickets(&programme, &standings).collect();
    order_frontier(&mut ready, |ticket| ticket.due);
    // A map that is not runnable, or is paused, offers nothing to `next`.
    let runnable = programme.map.runnable() && paused.is_none();
    let ticket_repos: TicketRepos = programme
        .tickets
        .values()
        .filter(|ticket| ticket.status == Status::Open)
        .map(|ticket| {
            let mut repos = programme.repos_of(gate, ticket)?;
            repos.push(programme.default_repo());
            repos.sort();
            repos.dedup();
            Ok((ticket.id.clone(), repos))
        })
        .collect::<Result<_, greenlift_programme::programme::load::ProgrammeError>>()
        .map_err(programme_error)?;
    let state = claim::ProgrammeState {
        repo: dir_name(&programme.repo_dir),
        repo_path: programme.repo_dir.display().to_string(),
        slug: programme.slug.clone(),
        key,
        shared_repo_key,
        ready: ready
            .into_iter()
            .filter(|_| runnable)
            .map(|ticket| claim::ReadyTicket {
                id: ticket.id.clone(),
                name: ticket.name.clone(),
                due: ticket.due,
                mode: ticket.mode,
            })
            .collect(),
        open: programme
            .tickets
            .values()
            .filter(|ticket| ticket.status == Status::Open)
            .map(|ticket| (ticket.id.clone(), ticket.name.clone()))
            .collect(),
        closed: programme
            .tickets
            .values()
            .filter(|ticket| ticket.status != Status::Open)
            .map(|ticket| ticket.id.clone())
            .collect(),
        branch_held: standings
            .iter()
            .filter(|(_, standing)| {
                matches!(
                    standing,
                    Standing::InFlight {
                        holder: Holder::Branch { .. }
                    }
                )
            })
            .map(|(id, _)| id.clone())
            .collect(),
    };
    Ok((state, ticket_repos, programme.map, paused))
}

/// The programme `slug` of the repository `dir` is inside (default: the
/// current directory), as the claim commands read it.
pub(super) fn claim_target(
    gate: &greenlift_programme::programme::gitgate::Gate,
    slug: &str,
    dir: Option<&Path>,
    store: &claim::Store,
    now: i64,
) -> Result<Loaded, CliError> {
    claim_target_read(gate, slug, dir, store, now, Fetch::LastFetch)
}

/// The checkout a `<checkout>/docs/programmes/<slug>` path names, which is on
/// disk even when only origin holds the programme; any other path is itself.
pub(super) fn checkout_of(base: &Path) -> Result<PathBuf, CliError> {
    // Absolute first: the checkout of a relative path would be empty.
    let base = std::path::absolute(base).map_err(|cause| {
        programme_error(ProgrammeError::Read {
            path: base.to_path_buf(),
            cause,
        })
    })?;
    let checkout = base
        .parent()
        .filter(|programmes| programmes.ends_with("docs/programmes"))
        .and_then(|programmes| programmes.ancestors().nth(2))
        .map(Path::to_path_buf);
    Ok(checkout.unwrap_or(base))
}

/// [`claim_target`], fetching origin first when `fetch` says so.
pub(super) fn claim_target_read(
    gate: &greenlift_programme::programme::gitgate::Gate,
    slug: &str,
    dir: Option<&Path>,
    store: &claim::Store,
    now: i64,
    fetch: Fetch,
) -> Result<Loaded, CliError> {
    let base = match dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(CliError::Cwd)?,
    };
    let relative = Path::new("docs").join("programmes").join(slug);
    let main = main_checkout(gate, &checkout_of(&base)?).map_err(programme_error)?;
    let candidates = [base.join(&relative), main.join(&relative)];
    let programme_dir = candidates
        .iter()
        .find(|candidate| candidate.is_dir())
        .unwrap_or(&candidates[1]);
    let found = resolve_dir(gate, programme_dir, fetch)?;
    let (state, ticket_repos, map, paused) = programme_state(gate, &found, store, now)?;
    Ok(Loaded {
        state,
        ticket_repos,
        dir: programme_dir.clone(),
        map,
        paused,
        source: found.source,
    })
}
