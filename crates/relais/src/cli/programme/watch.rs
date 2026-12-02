//! `relais programme watch` (drive-only t20): which sessions of a programme
//! are alive, silent, dead or ended, and with `--end-dead` the dead ones'
//! claims freed. The judgement lives in [`relais::programme::watch`]; this
//! file gathers the evidence, prints the rows and frees.

use std::path::{Path, PathBuf};

use relais::programme::claim;
use relais::programme::launch::printable;
use relais::programme::watch::{self, Evidence, RegistryAnswer, State, Watched};
use serde_json::{json, Value};

use super::super::ctx::shared_state;
use super::{
    claim_io, claim_store, claim_target, now_unix, print_stdout, CliError, CliOutcome, Format,
    Loaded,
};

/// What `watch` was asked for.
pub(crate) struct WatchArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) end_dead: bool,
    pub(crate) format: Format,
}

/// Where the host's evidence is read.
struct Host {
    registry: Option<PathBuf>,
    projects: Option<PathBuf>,
}

impl Host {
    fn locate() -> Self {
        Self {
            registry: watch::registry_dir(),
            projects: greenlift_core::paths::claude_projects_dir().ok(),
        }
    }

    /// Reads one session's evidence now: tombstone, registry, argv,
    /// transcript.
    fn evidence(&self, store: &claim::Store, session: &str) -> Evidence {
        let registry = self
            .registry
            .as_deref()
            .map_or(RegistryAnswer::NoAnswer, |dir| {
                watch::read_registry(dir).answer(session, greenlift_core::procs::alive)
            });
        Evidence {
            registry,
            argv: watch::probe_argv(session),
            transcript_at: self
                .projects
                .as_deref()
                .and_then(|projects| watch::transcript_at(projects, session)),
            tombstone: store.ended_at(session).is_some(),
        }
    }
}

/// One listed session.
struct Row {
    watched: Watched,
    state: State,
    silent_min: Option<i64>,
    pid: Option<u32>,
}

fn observe(host: &Host, store: &claim::Store, watched: Watched, now: i64) -> Row {
    let evidence = host.evidence(store, &watched.session);
    let pid = match evidence.registry {
        RegistryAnswer::Live(pid) | RegistryAnswer::Killed(pid) => Some(pid),
        RegistryAnswer::Nowhere | RegistryAnswer::NoAnswer => None,
    };
    Row {
        state: watch::judge(&watched, &evidence, now),
        silent_min: watch::silent_minutes(&evidence, now),
        pid,
        watched,
    }
}

fn row_json(row: &Row) -> Value {
    json!({
        "session": row.watched.session,
        "role": row.watched.role.as_str(),
        "state": row.state.as_str(),
        "silent_min": row.silent_min,
        "tickets": row.watched.tickets,
        "pid": row.pid,
    })
}

/// One text row: five tab-separated fields, `-` for an empty one; a tab,
/// newline or CR inside a field becomes a space.
fn row_text(row: &Row) -> String {
    let field = |text: &str| printable(&text.replace(['\t', '\n', '\r'], " "));
    let tickets = if row.watched.tickets.is_empty() {
        "-".to_string()
    } else {
        row.watched.tickets.join(",")
    };
    format!(
        "{}\t{}\t{}\t{}\t{}\n",
        field(&row.watched.session),
        row.watched.role.as_str(),
        row.state.as_str(),
        row.silent_min
            .map_or_else(|| "-".to_string(), |min| min.to_string()),
        field(&tickets),
    )
}

/// The programme's sessions as its claims name them now.
fn watched_now(
    store: &claim::Store,
    key: &claim::ClaimKey,
    now: i64,
) -> Result<Vec<Watched>, CliError> {
    let records = store.records(key).map_err(claim_io)?;
    Ok(watch::sessions(&records, now))
}

/// Why a row judged `dead` at the listing is not freed after its second
/// read: it no longer holds a claim here, or it is no longer `dead`.
fn skip_reason(again: Option<&Row>) -> Option<String> {
    match again {
        None => Some("now holds no claim".to_string()),
        Some(row) if row.state != State::Dead => Some(format!("now {}", row.state.as_str())),
        Some(_) => None,
    }
}

pub(crate) fn watch_command(args: &WatchArgs<'_>) -> Result<CliOutcome, CliError> {
    let store = claim_store()?;
    let now = now_unix();
    let Loaded { state, .. } = claim_target(args.slug, args.dir, &store, now)?;
    let host = Host::locate();
    let rows: Vec<Row> = watched_now(&store, &state.key, now)?
        .into_iter()
        .map(|watched| observe(&host, &store, watched, now))
        .collect();
    let out = match args.format {
        Format::Json => format!("{}\n", Value::Array(rows.iter().map(row_json).collect())),
        Format::Text => rows.iter().map(row_text).collect(),
    };
    if rows.is_empty() && args.format == Format::Text {
        eprintln!("no sessions hold a work claim in {}", state.slug);
    }
    print_stdout(&out)?;
    if !args.end_dead {
        return Ok(CliOutcome::Accepted);
    }
    let dead: Vec<&str> = rows
        .iter()
        .filter(|row| row.state == State::Dead)
        .map(|row| row.watched.session.as_str())
        .collect();
    if dead.is_empty() {
        return Ok(CliOutcome::Accepted);
    }
    let shared = shared_state()?;
    let retry = format!("retry: relais programme watch {} --end-dead", state.slug);
    let mut failed = false;
    for session in dead {
        // The evidence is read again just before the free: a session resumed
        // since the listing is not freed. One resumed between this read and
        // the free's lock still loses its claims; the window is this one
        // session's read, and its next claim takes them back.
        let now = now_unix();
        let again = watched_now(&store, &state.key, now)?
            .into_iter()
            .find(|watched| watched.session == session)
            .map(|watched| observe(&host, &store, watched, now));
        if let Some(why) = skip_reason(again.as_ref()) {
            eprintln!("skipped {session}: {why}");
            continue;
        }
        // As the SessionEnd hook frees: in every programme the session holds,
        // its shared claims within the hook's deadline.
        let pass = relais::shared_state::node::end_session(
            &shared,
            &store,
            session,
            now,
            Some(relais::hook::respond::SHARED_CLAIM_DEADLINE),
        );
        if let Err(error) = &pass.shared {
            failed = true;
            eprintln!("failed {session}: shared claims: {error}; {retry}");
        }
        match pass.local {
            Ok(local) if !local.failures.is_empty() => {
                failed = true;
                for line in local.failure_lines() {
                    eprintln!("failed {session}: {line}; {retry}");
                }
            }
            Ok(local) if local.skipped > 0 => eprintln!(
                "lock busy: {session} marked ended; its claims go at the next locked write"
            ),
            Ok(local) => eprintln!("freed {session}: {} claims", local.done),
            Err(error) => {
                failed = true;
                eprintln!("failed {session}: {error}; {retry}");
            }
        }
    }
    Ok(if failed {
        CliOutcome::OperationalFailure
    } else {
        CliOutcome::Accepted
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use relais::programme::watch::Role;

    fn row_in(state: State) -> Row {
        Row {
            watched: Watched {
                session: "s".into(),
                role: Role::Ticket,
                tickets: vec!["t1".into()],
                last_claim_at: Some(1),
            },
            state,
            silent_min: None,
            pid: None,
        }
    }

    #[test]
    fn a_row_read_again_is_freed_only_when_still_dead() {
        assert_eq!(skip_reason(Some(&row_in(State::Dead))), None);
        assert_eq!(
            skip_reason(Some(&row_in(State::Alive))).as_deref(),
            Some("now alive")
        );
        assert_eq!(
            skip_reason(Some(&row_in(State::Unknown))).as_deref(),
            Some("now unknown")
        );
        assert_eq!(skip_reason(None).as_deref(), Some("now holds no claim"));
    }

    #[test]
    fn a_text_row_is_five_fields_with_dashes_for_empty_ones() {
        let row = Row {
            watched: Watched {
                session: "a\tb\nc".into(),
                role: Role::Driver,
                tickets: Vec::new(),
                last_claim_at: None,
            },
            state: State::Ended,
            silent_min: None,
            pid: None,
        };
        assert_eq!(row_text(&row), "a b c\tdriver\tended\t-\t-\n");
        let row = Row {
            watched: Watched {
                session: "s".into(),
                role: Role::Ticket,
                tickets: vec!["t1".into(), "t2".into()],
                last_claim_at: Some(1),
            },
            state: State::Silent,
            silent_min: Some(31),
            pid: Some(42),
        };
        assert_eq!(row_text(&row), "s\tticket\tsilent\t31\tt1,t2\n");
        assert_eq!(
            row_json(&row),
            json!({"session": "s", "role": "ticket", "state": "silent", "silent_min": 31, "tickets": ["t1", "t2"], "pid": 42})
        );
    }
}
