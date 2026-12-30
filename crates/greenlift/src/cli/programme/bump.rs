//! `greenlift programme bump|unbump|bumps` (f205): the local queue of tickets
//! named to start first at the next free slot. The queue lives in
//! [`greenlift_programme::programme::bumps`]; this file is the verbs, and
//! the drive pass reads and empties the queue (`drive.rs`): an entry leaves
//! once a launch it covers has worked.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use greenlift_programme::programme::analysis::Standing;
use greenlift_programme::programme::bumps::{Added, Bumps, Entry, TicketRef};
use greenlift_programme::programme::load::{self, Programme};
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::orchestrator;
use serde_json::{json, Value};

use super::{
    default_root, now_unix, print_stdout, view_store, view_waits, CliError, CliOutcome, Format,
};

mod waits;

/// The longest `--why`, which bounds one `events.jsonl` line.
const WHY_MAX: usize = 1024;

pub(crate) struct BumpArgs<'a> {
    pub(crate) ticket: &'a str,
    pub(crate) why: Option<&'a str>,
    pub(crate) by: Option<&'a str>,
    pub(crate) root: Option<&'a Path>,
    pub(crate) format: Format,
}

fn state_dir() -> Result<PathBuf, CliError> {
    greenlift_core::paths::state_dir().map_err(CliError::Home)
}

fn usage(detail: impl Into<String>) -> CliError {
    CliError::Usage {
        detail: detail.into(),
    }
}

fn refusal(operation: &'static str, text: String) -> CliError {
    CliError::Operational {
        operation,
        cause: text.into(),
    }
}

fn bumps_error(error: greenlift_programme::programme::bumps::BumpError) -> CliError {
    CliError::Operational {
        operation: "programme bump",
        cause: Box::new(error),
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0) // only a clock before 1970 lands here; the order of the queue then ties
}

/// Who bumped: the flag, then the session as `agent:<id>`, then `person`.
fn by_of(flag: Option<&str>) -> String {
    if let Some(by) = flag.map(str::trim).filter(|by| !by.is_empty()) {
        return by.to_string();
    }
    match std::env::var("CLAUDE_CODE_SESSION_ID") {
        Ok(session) if !session.trim().is_empty() => format!("agent:{}", session.trim()),
        _ => "person".to_string(),
    }
}

/// `agent:<id>` as `agent:<8 characters>`, for text.
fn short_by(by: &str) -> String {
    match by.strip_prefix("agent:") {
        Some(id) => format!("agent:{}", id.chars().take(8).collect::<String>()),
        None => by.to_string(),
    }
}

fn valid_why(why: Option<&str>) -> Result<&str, CliError> {
    let why = why.map(str::trim).unwrap_or_default();
    if why.is_empty() {
        return Err(usage("--why is required: say why this ticket goes first"));
    }
    if why.len() > WHY_MAX {
        return Err(usage(format!("--why is over {WHY_MAX} bytes")));
    }
    Ok(why)
}

/// The queued ticket ids of one map, for `frontier`'s mark. A queue that
/// cannot be read marks nothing.
pub(super) fn queued_ids(repo: &Path, slug: &str) -> BTreeSet<String> {
    let Some(name) = repo
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
    else {
        return BTreeSet::new();
    };
    let Ok(state) = greenlift_core::paths::state_dir() else {
        return BTreeSet::new();
    };
    Bumps::in_state_dir(&state)
        .for_map(&name, slug)
        .map(|keys| keys.into_iter().map(|key| key.id).collect())
        .unwrap_or_default() // unreadable queue: mark nothing, the pass says so
}

/// The programme `repo`'s map `slug`, or why it cannot be read.
fn load_map(
    gate: &greenlift_programme::programme::gitgate::Gate,
    root: &Path,
    repo: &str,
    slug: &str,
) -> Result<Programme, String> {
    let repos = load::repositories_with_programmes(root).map_err(|error| error.to_string())?;
    let dir = repos
        .into_iter()
        .find(|dir| {
            dir.file_name()
                .is_some_and(|name| name.to_string_lossy() == repo)
        })
        .ok_or_else(|| {
            super::repos::removed_reason(root, repo)
                .unwrap_or_else(|| format!("no repository `{repo}` under {}", root.display()))
        })?;
    let listed = load::programmes_of(gate, &dir).map_err(|error| error.to_string())?;
    let found = listed
        .found
        .into_iter()
        .find(|found| found.slug == slug)
        .ok_or_else(|| format!("no programme `{slug}` in `{repo}`"))?;
    found.load(gate).map_err(|error| error.to_string())
}

/// Where a bumped ticket stands now.
enum BumpState {
    Ready,
    Blocked(Vec<String>),
    /// The `waits_on` conditions not yet met.
    Waiting(Vec<String>),
    /// A session or a branch works it.
    InFlight,
    /// Held by its handoff, or waiting for a review.
    Held,
    Closed,
    /// The map has no such ticket.
    Gone,
    /// The ticket is in the map but its standing could not be read.
    Unknown,
    NotEligible,
}

impl BumpState {
    fn word(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Blocked(_) => "blocked",
            Self::Waiting(_) => "waiting",
            Self::InFlight => "in-flight",
            Self::Held => "held",
            Self::Closed => "closed",
            Self::Gone => "gone",
            Self::Unknown => "unknown",
            Self::NotEligible => "map-not-eligible",
        }
    }
}

fn state_of(programme: &Programme, id: &str, standing: Option<&Standing>) -> BumpState {
    let Some(standing) = standing else {
        return if programme.tickets.contains_key(id) {
            BumpState::Unknown
        } else {
            BumpState::Gone
        };
    };
    if matches!(standing, Standing::Closed | Standing::OutOfScope) {
        return BumpState::Closed;
    }
    if !matches!(
        programme.map.status(),
        Some(MapStatus::Approved | MapStatus::Standing)
    ) || !programme.tickets.contains_key(id)
    {
        return BumpState::NotEligible;
    }
    match standing {
        Standing::Frontier => BumpState::Ready,
        Standing::Blocked(blockers) => BumpState::Blocked(blockers.clone()),
        Standing::Waiting(waits) => {
            BumpState::Waiting(waits.iter().map(|wait| wait.condition.clone()).collect())
        }
        Standing::InFlight { .. } => BumpState::InFlight,
        Standing::Held(_) | Standing::Review(_) => BumpState::Held,
        Standing::Closed | Standing::OutOfScope => BumpState::Closed,
    }
}

fn event(kind: &str, entry: &Entry, by: &str, why: &str) -> Value {
    json!({
        "at": orchestrator::now_rfc3339(),
        "kind": kind,
        "ticket": entry.ticket,
        "by": by,
        "why": why,
    })
}

fn journal(state: &Path, line: &Value) {
    if let Err(error) = orchestrator::append_json(state, line) {
        eprintln!("greenlift: warning: events.jsonl: {error}; the bump is kept");
    }
}

pub(crate) fn bump_command(args: &BumpArgs<'_>) -> Result<CliOutcome, CliError> {
    let ticket = TicketRef::parse(args.ticket).map_err(|error| usage(error.to_string()))?;
    let why = valid_why(args.why)?;
    let by = by_of(args.by);
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let root = match args.root {
        Some(root) => root.to_path_buf(),
        None => default_root(gate)?,
    };
    let programme = load_map(gate, &root, &ticket.repo, &ticket.slug).map_err(|cause| {
        refusal(
            "programme bump",
            format!("{cause}; see greenlift programme list"),
        )
    })?;
    if !programme.tickets.contains_key(&ticket.id) {
        return Err(refusal(
            "programme bump",
            format!(
                "no ticket `{}` in {}:{}; see greenlift programme frontier {}:{}",
                ticket.id, ticket.repo, ticket.slug, ticket.repo, ticket.slug
            ),
        ));
    }
    let gate_now = now_unix();
    let standings = programme
        .standings(gate, view_store().as_ref(), &view_waits(), gate_now)
        .map_err(|error| refusal("programme bump", error.to_string()))?;
    match state_of(&programme, &ticket.id, standings.get(&ticket.id)) {
        BumpState::Closed => {
            return Err(refusal(
                "programme bump",
                format!("{ticket} is closed or out of scope; nothing to start"),
            ))
        }
        BumpState::Blocked(blockers) => eprintln!(
            "greenlift: warning: {ticket} is blocked by {}; it starts once ready",
            blockers.join(", ")
        ),
        BumpState::Waiting(conditions) => eprintln!(
            "greenlift: warning: {ticket} waits on {}; it starts once met",
            conditions.join(", ")
        ),
        BumpState::InFlight => eprintln!(
            "greenlift: warning: {ticket} is in flight; the bump stays queued until a launch it covers has worked"
        ),
        BumpState::Held => eprintln!(
            "greenlift: warning: {ticket} is held; the drive starts it only once a hand launch frees it"
        ),
        BumpState::NotEligible => eprintln!(
            "greenlift: warning: {}:{} is not approved or standing; only an eligible map acts on a bump",
            ticket.repo, ticket.slug
        ),
        BumpState::Gone => {
            return Err(refusal(
                "programme bump",
                format!("{ticket} is not in the map; see greenlift programme frontier {}:{}", ticket.repo, ticket.slug),
            ))
        }
        BumpState::Unknown => eprintln!(
            "greenlift: warning: {ticket}'s standing could not be read; it is queued all the same"
        ),
        BumpState::Ready => {}
    }
    let state_path = state_dir()?;
    let bumps = Bumps::in_state_dir(&state_path);
    let added = bumps
        .add(&ticket, &by, why, now_ms())
        .map_err(bumps_error)?;
    let position = |entry: &Entry| -> usize {
        bumps
            .list()
            .ok()
            .and_then(|list| list.iter().position(|other| other.ticket == entry.ticket))
            .map_or(1, |at| at + 1)
    };
    match added {
        Added::Already(entry) => {
            let at = position(&entry);
            let line = match args.format {
                Format::Text => format!("already queued at position {at}\n"),
                Format::Json => format!(
                    "{}\n",
                    json!({"ticket": entry.ticket, "position": at, "by": entry.by, "already": true})
                ),
            };
            print_stdout(&line)?;
        }
        Added::New(entry) => {
            journal(&state_path, &event("ticket_bumped", &entry, &by, why));
            let line = match args.format {
                Format::Text => format!(
                    "bumped {ticket} (position {}, by {})\n",
                    position(&entry),
                    short_by(&by)
                ),
                Format::Json => format!(
                    "{}\n",
                    json!({"ticket": entry.ticket, "position": position(&entry), "by": by})
                ),
            };
            print_stdout(&line)?;
        }
    }
    Ok(CliOutcome::Accepted)
}

pub(crate) fn unbump_command(
    ticket: &str,
    why: Option<&str>,
    by: Option<&str>,
) -> Result<CliOutcome, CliError> {
    let ticket = TicketRef::parse(ticket).map_err(|error| usage(error.to_string()))?;
    let by = by_of(by);
    let state = state_dir()?;
    match Bumps::in_state_dir(&state)
        .remove(&ticket)
        .map_err(bumps_error)?
    {
        Some(entry) => {
            let why = why
                .map(str::trim)
                .filter(|why| !why.is_empty())
                .unwrap_or("unbumped");
            let why: String = why.chars().take(WHY_MAX).collect();
            journal(&state, &event("ticket_unbumped", &entry, &by, &why));
            print_stdout(&format!("unbumped {ticket}\n"))?;
            Ok(CliOutcome::Accepted)
        }
        None => Err(refusal(
            "programme unbump",
            format!("not queued: {ticket}; see greenlift programme bumps"),
        )),
    }
}

/// `5m`, `3h`, `2d`: the age of an entry.
fn age_text(at_ms: u64) -> String {
    let secs = now_ms().saturating_sub(at_ms) / 1000;
    greenlift_programme::programme::frontier::format_age(secs)
}

/// Text rows are cut to this many columns.
const COLUMNS: usize = 80;
/// What the line under a ready row starts with.
const WAITS_LEAD: &str = "  waits: ";

fn cut(text: &str, room: usize) -> String {
    let one_line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if one_line.chars().count() <= room {
        return one_line;
    }
    let kept: String = one_line.chars().take(room.saturating_sub(3)).collect();
    format!("{kept}...")
}

pub(crate) fn bumps_command(root: Option<&Path>, format: Format) -> Result<CliOutcome, CliError> {
    let state = state_dir()?;
    let queue = Bumps::in_state_dir(&state);
    for path in queue.unreadable() {
        eprintln!(
            "greenlift: warning: {}: unreadable bump entry, skipped",
            path.display()
        );
    }
    let entries = queue.list().map_err(bumps_error)?;
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let root = match root {
        Some(root) => root.to_path_buf(),
        None => default_root(gate)?,
    };
    let now = now_unix();
    let mut maps: std::collections::BTreeMap<(String, String), Option<Programme>> =
        std::collections::BTreeMap::new();
    let mut rows = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let state_word = match entry.key() {
            None => BumpState::Unknown.word(),
            Some(key) => {
                let programme = maps
                    .entry((key.repo.clone(), key.slug.clone()))
                    .or_insert_with(|| load_map(gate, &root, &key.repo, &key.slug).ok());
                match programme {
                    None => BumpState::NotEligible.word(),
                    Some(programme) => {
                        let standings =
                            programme.standings(gate, view_store().as_ref(), &view_waits(), now);
                        state_of(
                            programme,
                            &key.id,
                            standings.as_ref().ok().and_then(|s| s.get(&key.id)),
                        )
                        .word()
                    }
                }
            }
        };
        let waiting = (state_word == BumpState::Ready.word())
            .then(|| entry.key())
            .flatten()
            .map(|key| {
                let programme = maps.get(&(key.repo.clone(), key.slug.clone()));
                let programme = programme.and_then(Option::as_ref);
                waits::of(&state, gate, programme, &key, entry, now_ms())
            });
        rows.push((index + 1, entry, state_word, waiting));
    }
    let out = match format {
        Format::Json => {
            let list: Vec<Value> = rows
                .iter()
                .map(|(position, entry, state, waiting)| {
                    json!({
                        "position": position,
                        "ticket": entry.ticket,
                        "by": entry.by,
                        "why": entry.why,
                        "at_ms": entry.at_ms,
                        "age_secs": now_ms().saturating_sub(entry.at_ms) / 1000,
                        "state": state,
                        "waits": waiting.as_ref().map(waits::Shown::json),
                    })
                })
                .collect();
            format!("{}\n", Value::Array(list))
        }
        Format::Text if rows.is_empty() => "no bumps queued\n".to_string(),
        Format::Text => {
            let mut text = String::new();
            for (position, entry, state, waiting) in &rows {
                let head = format!(
                    "{position}\t{}\t{}\t{}\t{state}\t",
                    entry.ticket,
                    short_by(&entry.by),
                    age_text(entry.at_ms)
                );
                let room = COLUMNS.saturating_sub(head.chars().count());
                text.push_str(&format!("{head}{}\n", cut(&entry.why, room.max(12))));
                if let Some(waiting) = waiting {
                    let room = COLUMNS.saturating_sub(WAITS_LEAD.len());
                    text.push_str(&format!("{WAITS_LEAD}{}\n", cut(&waiting.detail, room)));
                }
            }
            text
        }
    };
    print_stdout(&out)?;
    Ok(CliOutcome::Accepted)
}
