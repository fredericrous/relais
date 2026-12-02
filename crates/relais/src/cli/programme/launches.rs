//! `relais programme launches` and `relais programme wait` (drive-only
//! t11): a driver that comes after a clear finds the sessions the driver
//! before it launched, from their launch records, and waits on them as if
//! it had launched them. Neither claims or starts anything.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use relais::programme::claim;
use relais::programme::launch::record::{self, LaunchRecord, LaunchState};
use relais::programme::launch::{self as session, HEARTBEAT, POLL};
use serde_json::{json, Value};

use super::launch::{launches_dir, print_end, release_claim, settle, still_running, Ending};
use super::{
    claim_io, claim_store, claim_target, claim_target_read, now_unix, print_stdout,
    writing_session, CliError, CliOutcome, Fetch, Format, Loaded,
};

/// What `launches` was asked for.
pub(crate) struct LaunchesArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) driver: Option<&'a str>,
    pub(crate) prune: bool,
    pub(crate) fetch: Fetch,
    pub(crate) format: Format,
}

/// A launch with what was read of it now.
struct Seen {
    record: LaunchRecord,
    state: LaunchState,
    claim_held: bool,
}

/// One listed row: a launch, or a live claim no record explains.
enum Row<'a> {
    Launch(&'a Seen),
    Unrecorded { ticket: String, session: String },
}

/// Whether `session` holds `id`'s `work` claim in `holds`.
fn holds_work(holds: &BTreeMap<String, claim::Hold>, id: &str, session: &str) -> bool {
    matches!(
        holds.get(id).map(|hold| &hold.holder),
        Some(claim::Holder::Session { id: holder, kind: claim::Kind::Work }) if holder == session
    )
}

/// Reads one launch: its processes and claim first, its result file last.
fn observe(
    record: &LaunchRecord,
    launches: &Path,
    store: &claim::Store,
    holds: &BTreeMap<String, claim::Hold>,
    now: i64,
) -> (LaunchState, bool, Option<Vec<u8>>) {
    let claim_held = holds_work(holds, &record.ticket, &record.session);
    let live = record::liveness(record, now, claim_held, store.ended_at(&record.session));
    let result = std::fs::read(record::result_path(launches, &record.session)).ok();
    (
        record::judge(record, live, result.as_deref(), now),
        claim_held,
        result,
    )
}

/// The age in seconds of a launch's newest file, result or record.
fn files_age(launches: &Path, session: &str, now: i64) -> Option<i64> {
    let modified = |path: &Path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|since| since.as_secs() as i64)
    };
    let newest = [
        modified(&record::result_path(launches, session)),
        modified(&record::record_path(launches, session)),
    ]
    .into_iter()
    .flatten()
    .max()?;
    Some(now - newest)
}

fn row_json(row: &Row<'_>) -> Value {
    match row {
        Row::Launch(seen) => {
            let (report, reason) = match &seen.state {
                LaunchState::Reported(report) => (
                    json!({"kind": report.kind.as_str(), "text": report.text}),
                    Value::Null,
                ),
                LaunchState::Ended(why) => (Value::Null, json!(why)),
                LaunchState::Running => (Value::Null, Value::Null),
            };
            json!({
                "ticket": seen.record.ticket,
                "session": seen.record.session,
                "driver": seen.record.driver,
                "state": seen.state.word(),
                "report": report,
                "reason": reason,
                "pid": seen.record.pid,
                "launched_at": seen.record.launched_at,
                "claim_held": seen.claim_held,
            })
        }
        Row::Unrecorded { ticket, session } => json!({
            "ticket": ticket,
            "session": session,
            "driver": Value::Null,
            "state": "unrecorded",
            "report": Value::Null,
            "reason": "a live claim with no launch record",
            "pid": Value::Null,
            "launched_at": Value::Null,
            "claim_held": true,
        }),
    }
}

fn row_text(row: &Row<'_>, now: i64) -> String {
    let (ticket, session_id, state, detail) = match row {
        Row::Launch(seen) => {
            let detail = match &seen.state {
                LaunchState::Running => match seen.record.pid {
                    Some(pid) => format!(
                        "pid {pid}, {} min",
                        (now - seen.record.launched_at).max(0) / 60
                    ),
                    None => "starting".to_string(),
                },
                LaunchState::Reported(report) => report.text.clone(),
                LaunchState::Ended(why) => why.clone(),
            };
            (
                seen.record.ticket.as_str(),
                seen.record.session.as_str(),
                seen.state.word(),
                detail,
            )
        }
        Row::Unrecorded { ticket, session } => (
            ticket.as_str(),
            session.as_str(),
            "unrecorded",
            "claim held, no launch record".to_string(),
        ),
    };
    // `printable` turns tabs into spaces and drops newlines, so every row
    // keeps four fields for `cut` and `awk`.
    format!(
        "{}\t{}\t{state}\t{}\n",
        session::printable(ticket),
        session::printable(session_id),
        session::printable(&detail)
    )
}

pub(crate) fn launches_command(args: &LaunchesArgs<'_>) -> Result<CliOutcome, CliError> {
    let store = claim_store()?;
    let now = now_unix();
    let Loaded { state, .. } = claim_target_read(args.slug, args.dir, &store, now, args.fetch)?;
    let caller = writing_session(args.driver).ok();
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let launches = launches_dir(&state_dir);
    let records =
        record::read_programme(&launches, &state.key.repo_key, &state.slug).map_err(|cause| {
            CliError::Operational {
                operation: "programme launches: reading the launch records",
                cause: Box::new(cause),
            }
        })?;
    let holds = store.holds(&state.key, now).map_err(claim_io)?;
    let seen: Vec<Seen> = records
        .into_iter()
        .map(|record| {
            let (state, claim_held, _) = observe(&record, &launches, &store, &holds, now);
            Seen {
                record,
                state,
                claim_held,
            }
        })
        .collect();
    // The newest launch of each ticket; `read_programme` sorts by launch time.
    let mut rows: BTreeMap<String, Row<'_>> = BTreeMap::new();
    for one in &seen {
        rows.insert(one.record.ticket.clone(), Row::Launch(one));
    }
    for (ticket, hold) in &holds {
        let claim::Holder::Session {
            id: holder,
            kind: claim::Kind::Work,
        } = &hold.holder
        else {
            continue;
        };
        let recorded = seen.iter().any(|one| &one.record.session == holder);
        let callers_own = caller.as_deref() == Some(holder.as_str());
        let running =
            matches!(rows.get(ticket), Some(Row::Launch(one)) if one.state == LaunchState::Running);
        if !recorded && !callers_own && !running {
            rows.insert(
                ticket.clone(),
                Row::Unrecorded {
                    ticket: ticket.clone(),
                    session: holder.clone(),
                },
            );
        }
    }
    let out = match args.format {
        Format::Json => {
            let list: Vec<Value> = rows.values().map(row_json).collect();
            format!("{}\n", Value::Array(list))
        }
        Format::Text => rows.values().map(|row| row_text(row, now)).collect(),
    };
    if rows.is_empty() && matches!(args.format, Format::Text) {
        eprintln!("no launches for {}", state.slug);
    }
    print_stdout(&out)?;
    if args.prune {
        prune(&seen, &launches, &state.open, now);
    }
    Ok(CliOutcome::Accepted)
}

/// Deletes what `--prune` may (see [`record::prunable`]), after the listing
/// was printed, and says what went.
fn prune(seen: &[Seen], launches: &Path, open: &BTreeMap<String, String>, now: i64) {
    let mut pruned: Vec<&str> = Vec::new();
    for one in seen {
        let age = files_age(launches, &one.record.session, now);
        if !record::prunable(&one.state, open.contains_key(&one.record.ticket), age) {
            continue;
        }
        match record::remove(launches, &one.record.session) {
            Ok(()) => pruned.push(&one.record.ticket),
            Err(error) => eprintln!(
                "relais: warning: could not prune the launch {}: {error}",
                one.record.session
            ),
        }
    }
    if pruned.is_empty() {
        eprintln!("relais: pruned 0 launches");
    } else {
        eprintln!(
            "relais: pruned {} launches: {}",
            pruned.len(),
            pruned.join(" ")
        );
    }
}

pub(crate) fn wait_command(
    slug: &str,
    id: &str,
    dir: Option<&Path>,
    format: Format,
) -> Result<CliOutcome, CliError> {
    let store = claim_store()?;
    let started_at = now_unix();
    let Loaded { state, .. } = claim_target(slug, dir, &store, started_at)?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let launches = launches_dir(&state_dir);
    let lost = |cause: std::io::Error| CliError::Operational {
        operation: "programme wait: reading the launch",
        cause: Box::new(cause),
    };
    let newest = record::read_programme(&launches, &state.key.repo_key, &state.slug)
        .map_err(lost)?
        .into_iter()
        .rfind(|record| record.ticket == id);
    let Some(mut record) = newest else {
        eprintln!(
            "relais: no launch record for {id} in {slug}; run: relais programme launches {slug}"
        );
        return Ok(CliOutcome::UnknownRun);
    };
    let session_id = record.session.clone();
    let path = record::record_path(&launches, &session_id);
    let clock = Instant::now();
    let mut next_tick = HEARTBEAT;
    let (state_now, result) = loop {
        // The launcher rewrites the record once the session has a pid.
        let text = std::fs::read_to_string(&path).map_err(lost)?;
        if let Ok(fresh) = serde_json::from_str::<LaunchRecord>(&text) {
            record = fresh;
        }
        let now = now_unix();
        let holds = store.holds(&state.key, now).map_err(claim_io)?;
        let (judged, _, result) = observe(&record, &launches, &store, &holds, now);
        if judged != LaunchState::Running {
            break (judged, result);
        }
        let waited = clock.elapsed();
        if waited >= next_tick {
            still_running(id, &session_id, waited);
            next_tick += HEARTBEAT;
        }
        std::thread::sleep(POLL);
    };
    let ending = match (&state_now, result.as_deref()) {
        (LaunchState::Ended(why), bytes) if !bytes.is_some_and(session::has_result) => {
            session::SessionResult {
                result: None,
                report: None,
                problem: Some(why.clone()),
            }
        }
        (_, bytes) => session::read_result(bytes.unwrap_or_default(), &session_id),
    };
    let exit = record::read_exit(&record::exit_path(&launches, &session_id));
    let mut ending = ending;
    settle(&mut ending, exit);
    if release_claim(&store, &state.key, id, &session_id, now_unix()) {
        eprintln!("relais: released leftover claim {session_id}");
    }
    print_end(
        &Ending {
            repo: &state.repo,
            slug,
            id,
            session: &session_id,
            driver: &record.driver,
        },
        format,
        exit,
        ending,
    )
}
