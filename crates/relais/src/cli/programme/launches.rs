//! `relais programme launches` and `relais programme wait` (drive-only
//! t11): a driver that comes after a clear finds the sessions the driver
//! before it launched, from their launch records, and waits on them as if
//! it had launched them. Neither claims or starts anything.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use greenlift_programme::programme::claim;
use greenlift_programme::programme::launch::record::{self, Heartbeat, LaunchRecord, LaunchState};
use greenlift_programme::programme::launch::{self as session, HEARTBEAT, POLL};
use greenlift_programme::programme::watch::{transcript_last_tool, Transcripts};
use serde_json::{json, Value};

use super::launch::{
    print_end, release_claim, settle, still_running, warn_no_live_heartbeat, Ending, Transcript,
};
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
    /// For a running launch: its last tool call, read live from the
    /// transcript, else the one its record carries.
    heartbeat: Option<Heartbeat>,
    /// The end line and resume command the session's follower wrote.
    end: Option<(String, String)>,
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

/// What one look at a launch saw.
struct Observed {
    state: LaunchState,
    claim_held: bool,
    result: Option<Vec<u8>>,
}

/// Reads one launch: its processes and claim first, its result file last.
/// A result file that exists but cannot be read is an error, never "no
/// result".
fn observe(
    record: &LaunchRecord,
    launches: &Path,
    store: &claim::Store,
    holds: &BTreeMap<String, claim::Hold>,
    now: i64,
) -> std::io::Result<Observed> {
    let claim_held = holds_work(holds, &record.ticket, &record.session);
    let live = record::liveness(record, now, claim_held, store.ended_at(&record.session));
    let result = record::read_result_file(launches, &record.session)?;
    Ok(Observed {
        state: record::judge(record, live, result.as_deref()),
        claim_held,
        result,
    })
}

/// Gives each running launch its heartbeat: read live from its transcript
/// (one walk of the projects directory, only when a launch runs), else the
/// record's. An actor's session has no transcript here: its record's only.
fn with_heartbeats(seen: &mut [Seen]) {
    let local_running = |one: &Seen| one.state == LaunchState::Running && !one.record.actor;
    let transcripts = if seen.iter().any(local_running) {
        match greenlift_core::paths::claude_projects_dir() {
            Ok(projects) => Some(Transcripts::index(&projects)),
            Err(error) => {
                warn_no_live_heartbeat(&error);
                None
            }
        }
    } else {
        None
    };
    for one in seen.iter_mut() {
        if one.state != LaunchState::Running {
            continue;
        }
        let live = if one.record.actor {
            None
        } else {
            transcripts
                .as_ref()
                .and_then(|index| index.path(&one.record.session))
                .and_then(transcript_last_tool)
        };
        one.heartbeat = live.or_else(|| one.record.heartbeat.clone());
    }
}

/// How long `wait` waits at most: a work claim's hold, after which the
/// claim no longer keeps the ticket either.
const WAIT_BOUND: Duration = Duration::from_secs(claim::WORK_HOLD_SECS.unsigned_abs());

/// How long `wait` waits for a reported session's exit status while the
/// session still runs: a real `claude` runs its SessionEnd hooks after it
/// prints the result.
const EXIT_SETTLE: Duration = Duration::from_secs(30);

/// The age in seconds of a launch's newest file, result or record.
fn files_age(launches: &Path, session: &str, now: i64) -> Option<i64> {
    let modified = |path: &Path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|since| i64::try_from(since.as_secs()).ok())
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
                "heartbeat": seen.heartbeat,
                "end": seen.end.as_ref().map(|(end, _)| end),
                "resume": seen.end.as_ref().map(|(_, resume)| resume),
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
            "heartbeat": Value::Null,
            "end": Value::Null,
            "resume": Value::Null,
        }),
    }
}

fn row_text(row: &Row<'_>, now: i64) -> String {
    let (ticket, session_id, state, detail) = match row {
        Row::Launch(seen) => {
            let detail = match &seen.state {
                LaunchState::Running => {
                    let base = match seen.record.pid {
                        Some(pid) => format!(
                            "pid {pid}, {} min",
                            (now - seen.record.launched_at).max(0) / 60
                        ),
                        None => "starting".to_string(),
                    };
                    match &seen.heartbeat {
                        Some(beat) => format!("{base} · last {}", beat.line(now)),
                        None => base,
                    }
                }
                LaunchState::Reported(report) => report.text.clone(),
                LaunchState::Ended(why) => why.clone(),
            };
            let detail = match (&seen.state, &seen.end) {
                (LaunchState::Running, _) | (_, None) => detail,
                (_, Some((end, resume))) => {
                    if end.ends_with(&detail) {
                        format!("{end} · {resume}")
                    } else {
                        format!("{detail} · {end} · {resume}")
                    }
                }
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
            "claim held, no launch record; do not launch it again".to_string(),
        ),
    };
    // Tabs, newlines and CRs become spaces (`printable` drops the other
    // control characters), so every row keeps four fields for `cut`.
    let field = |text: &str| session::printable(&text.replace(['\n', '\r'], " "));
    format!(
        "{}\t{}\t{state}\t{}\n",
        field(ticket),
        field(session_id),
        field(&detail)
    )
}

pub(crate) fn launches_command(args: &LaunchesArgs<'_>) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let store = claim_store()?;
    let now = now_unix();
    let Loaded { state, .. } =
        claim_target_read(gate, args.slug, args.dir, &store, now, args.fetch)?;
    // An explicit `--driver` must be usable; the environment's may be absent.
    let caller = match args.driver {
        Some(_) => Some(writing_session(args.driver)?),
        None => writing_session(None).ok(),
    };
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let launches = record::launches_dir(&state_dir);
    let read_error = |cause: std::io::Error| CliError::Operational {
        operation: "programme launches: reading the launch records",
        cause: Box::new(cause),
    };
    let found =
        record::read_programme(&launches, &state.key.repo_key, &state.slug).map_err(read_error)?;
    for skipped in &found.skipped {
        eprintln!("relais: warning: skipped launch record {skipped}");
    }
    let holds = store.holds(&state.key, now).map_err(claim_io)?;
    let seen: Vec<Seen> = found
        .records
        .into_iter()
        .map(|record| {
            let observed = observe(&record, &launches, &store, &holds, now).map_err(read_error)?;
            let record_session = record.session.clone();
            Ok(Seen {
                record,
                state: observed.state,
                claim_held: observed.claim_held,
                heartbeat: None,
                end: record::read_end(&launches, &record_session),
            })
        })
        .collect::<Result<Vec<Seen>, CliError>>()?;
    let mut seen = seen;
    with_heartbeats(&mut seen);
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
    if args.prune && prune(&seen, &launches, &state.open, now) > 0 {
        return Ok(CliOutcome::OperationalFailure);
    }
    Ok(CliOutcome::Accepted)
}

/// Deletes what `--prune` may (see [`record::prunable`]), after the listing
/// was printed, says what went, and returns how many deletions failed.
fn prune(seen: &[Seen], launches: &Path, open: &BTreeMap<String, String>, now: i64) -> usize {
    let mut pruned: Vec<&str> = Vec::new();
    let mut failed = 0;
    for one in seen {
        let age = files_age(launches, &one.record.session, now);
        if !record::prunable(&one.state, open.contains_key(&one.record.ticket), age) {
            continue;
        }
        match record::remove(launches, &one.record.session) {
            Ok(()) => pruned.push(&one.record.ticket),
            Err(error) => {
                failed += 1;
                eprintln!(
                    "relais: could not prune the launch {}: {error}",
                    one.record.session
                );
            }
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
    failed
}

/// The exit status of `record`'s session, waited for: the session writes its
/// result before it exits and the detaching shell writes the status after
/// (follow-ups f71). Says on stderr when a live session keeps it back, and
/// when a report is left with none to check it against.
fn exit_status(
    launches: &Path,
    record: &LaunchRecord,
    report: Option<&session::Report>,
) -> Option<i32> {
    let (id, session) = (&record.ticket, &record.session);
    let read = record::await_exit(
        launches,
        record,
        record::ExitWait::within(EXIT_SETTLE),
        now_unix(),
        || {
            eprintln!(
                "relais: {id} {session} ended; waiting up to {} s for its exit status",
                EXIT_SETTLE.as_secs()
            );
        },
    );
    if read.is_unchecked() && report.is_some() {
        let why = match read {
            record::ExitRead::Gone => "it ended without one".to_string(),
            record::ExitRead::TimedOut => {
                format!("it still ran after {} s", EXIT_SETTLE.as_secs())
            }
            // `NoShell` is silent (no shell here writes a status).
            record::ExitRead::Status(_) | record::ExitRead::NoShell => return read.status(),
        };
        eprintln!(
            "relais: warning: no exit status for session {session} ({why}); its report is unchecked"
        );
    }
    read.status()
}

/// What an ended session left: its result, or the reason it ended without one.
fn ended_session(observed: &Observed, session_id: &str) -> session::SessionResult {
    match (&observed.state, observed.result.as_deref()) {
        (LaunchState::Ended(why), bytes) if !bytes.is_some_and(session::has_result) => {
            session::SessionResult {
                result: None,
                report: None,
                problem: Some(why.clone()),
            }
        }
        (_, bytes) => session::read_result(bytes.unwrap_or_default(), session_id),
    }
}

pub(crate) fn wait_command(
    slug: &str,
    id: &str,
    dir: Option<&Path>,
    format: Format,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let store = claim_store()?;
    let started_at = now_unix();
    let Loaded { state, .. } = claim_target(gate, slug, dir, &store, started_at)?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let launches = record::launches_dir(&state_dir);
    let unreadable = |cause: std::io::Error| CliError::Operational {
        operation: "programme wait: reading the launch",
        cause: Box::new(cause),
    };
    let found =
        record::read_programme(&launches, &state.key.repo_key, &state.slug).map_err(unreadable)?;
    for skipped in &found.skipped {
        eprintln!("relais: warning: skipped launch record {skipped}");
    }
    let newest = found
        .records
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
    let lost = |cause: std::io::Error| {
        eprintln!(
            "relais: lost sight of session {session_id}; it may still run and hold the claim"
        );
        eprintln!("next: relais programme wait {slug} {id}");
        eprintln!("next: claude --resume {session_id}");
        unreadable(cause)
    };
    let clock = Instant::now();
    let mut next_tick = HEARTBEAT;
    let mut transcript = Transcript::new(&session_id);
    let observed = loop {
        // The launcher rewrites the record once the session has a pid; a
        // record pruned meanwhile leaves the last one read.
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                if let Ok(fresh) = serde_json::from_str::<LaunchRecord>(&text) {
                    record = fresh;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(lost(error)),
        }
        let now = now_unix();
        let holds = store.holds(&state.key, now).map_err(claim_io)?;
        let observed = observe(&record, &launches, &store, &holds, now).map_err(lost)?;
        if observed.state != LaunchState::Running {
            break observed;
        }
        let waited = clock.elapsed();
        if waited >= WAIT_BOUND {
            return Err(lost(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("still running after {} h", waited.as_secs() / 3600),
            )));
        }
        if waited >= next_tick {
            let heartbeat = if record.actor {
                record.heartbeat.clone()
            } else {
                transcript.last_tool().or_else(|| record.heartbeat.clone())
            };
            still_running(id, &session_id, waited, heartbeat.as_ref());
            next_tick += HEARTBEAT;
        }
        std::thread::sleep(POLL);
    };
    let ending = ended_session(&observed, &session_id);
    let exit = exit_status(&launches, &record, ending.report.as_ref());
    let ending = settle(ending, exit);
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
