//! `greenlift programme launches` and `greenlift programme wait` (drive-only
//! t11): a driver that comes after a clear finds the sessions the driver
//! before it launched, from their launch records, and waits on them as if
//! it had launched them. Neither claims or starts anything.

use crate::cli::ctx::say;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use greenlift_core::procs::interrupt;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive::{LaunchRow, RowReport, RowState};
use greenlift_programme::programme::launch as session;
use greenlift_programme::programme::launch::record::{self, Heartbeat, LaunchRecord, LaunchState};
use greenlift_programme::programme::watch::{transcript_last_tool, Transcripts};
use serde_json::{json, Value};

use super::launch::warn_no_live_heartbeat;
use super::{
    claim_io, claim_store, claim_target_read, now_unix, print_stdout, writing_session, CliError,
    CliOutcome, Fetch, Format, Loaded,
};

mod wait;
pub(crate) use wait::wait_command;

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
    /// A cluster launch that started no actor.
    unstarted: bool,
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
    unstarted: bool,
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
    // The exit status first: it is written after the result.
    let exit = record::read_exit(&record::exit_path(launches, &record.session));
    let result = record::read_result_file(launches, &record.session)?;
    let unstarted = record::unstarted(record, result.as_deref(), exit);
    let state = if unstarted {
        LaunchState::Ended(format!(
            "no actor started: {}",
            last_stderr_line(launches, &record.session)?
        ))
    } else {
        record::judge(record, live, result.as_deref())
    };
    Ok(Observed {
        state,
        claim_held,
        unstarted,
        result,
    })
}

/// The last line with text of the session's stderr.
fn last_stderr_line(launches: &Path, session: &str) -> std::io::Result<String> {
    let bytes = match std::fs::read(record::err_path(launches, session)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("nothing on stderr")
        .to_string())
}

/// Gives each running launch its heartbeat: read live from its transcript
/// (one index of the projects directory, only when a launch runs), else the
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

/// One programme's launches as read now, without their heartbeats.
pub(super) struct Listing {
    seen: Vec<Seen>,
    /// Each ticket a live `work` claim holds, with the session holding it.
    working: Vec<(String, String)>,
    /// The session that asks, whose own unrecorded claims are not listed.
    caller: Option<String>,
}

impl Listing {
    /// The newest launch of each ticket, and each live claim no record
    /// explains.
    fn rows(&self) -> BTreeMap<String, Row<'_>> {
        // `read_programme` sorts by launch time, so the newest wins.
        let mut rows: BTreeMap<String, Row<'_>> = BTreeMap::new();
        for one in &self.seen {
            rows.insert(one.record.ticket.clone(), Row::Launch(one));
        }
        for (ticket, holder) in &self.working {
            let recorded = self.seen.iter().any(|one| &one.record.session == holder);
            let callers_own = self.caller.as_deref() == Some(holder.as_str());
            let running = matches!(rows.get(ticket), Some(Row::Launch(one)) if one.state == LaunchState::Running);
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
        rows
    }

    /// The rows as `launches --json` prints them.
    pub(super) fn json_rows(&self) -> Vec<Value> {
        self.rows().values().map(row_json).collect()
    }

    /// The rows a drive pass reads, built from the listing, not its JSON.
    pub(super) fn launch_rows(&self) -> Vec<LaunchRow> {
        self.rows().values().map(launch_row).collect()
    }
}

/// [`row_json`]'s row, as far as a drive pass reads it.
fn launch_row(row: &Row<'_>) -> LaunchRow {
    match row {
        Row::Launch(seen) => {
            let (state, report, reason) = match &seen.state {
                LaunchState::Running => (RowState::Running, None, None),
                LaunchState::Reported(report) => (
                    match report.kind {
                        session::ReportKind::Done => RowState::Done,
                        session::ReportKind::Held => RowState::Held,
                    },
                    Some(RowReport {
                        text: report.text.clone(),
                    }),
                    None,
                ),
                LaunchState::Ended(why) => (RowState::Ended, None, Some(why.clone())),
            };
            LaunchRow {
                ticket: seen.record.ticket.clone(),
                session: seen.record.session.clone(),
                state,
                report,
                reason,
                claim_held: seen.claim_held,
                launched_at: Some(seen.record.launched_at),
                cluster: Some(seen.record.cluster),
                unstarted: Some(seen.unstarted),
            }
        }
        Row::Unrecorded { ticket, session } => LaunchRow {
            ticket: ticket.clone(),
            session: session.clone(),
            state: RowState::Unrecorded,
            report: None,
            reason: Some(UNRECORDED_REASON.to_string()),
            claim_held: true,
            launched_at: None,
            cluster: None,
            unstarted: None,
        },
    }
}

/// Why an `unrecorded` row is listed.
const UNRECORDED_REASON: &str = "a live claim with no launch record";

/// Reads the launch records and claims of one programme. Prints nothing: the
/// stderr lines of what was skipped come back beside the result, which may be
/// a failure.
pub(super) fn read_listing(
    launches: &Path,
    key: &claim::ClaimKey,
    slug: &str,
    store: &claim::Store,
    now: i64,
    caller: Option<&str>,
) -> (Vec<String>, Result<Listing, CliError>) {
    let read_error = |cause: std::io::Error| CliError::Operational {
        operation: "programme launches: reading the launch records",
        cause: Box::new(cause),
    };
    let found = match record::read_programme(launches, &key.repo_key, slug) {
        Ok(found) => found,
        Err(cause) => return (Vec::new(), Err(read_error(cause))),
    };
    let skipped = found
        .skipped
        .iter()
        .map(|skipped| format!("greenlift: warning: skipped launch record {skipped}"))
        .collect();
    let listing = || {
        let holds = store.holds(key, now).map_err(claim_io)?;
        let seen = found
            .records
            .into_iter()
            .map(|record| {
                let observed =
                    observe(&record, launches, store, &holds, now).map_err(read_error)?;
                let end = record::read_end(launches, &record.session);
                Ok(Seen {
                    record,
                    state: observed.state,
                    claim_held: observed.claim_held,
                    unstarted: observed.unstarted,
                    heartbeat: None,
                    end,
                })
            })
            .collect::<Result<Vec<Seen>, CliError>>()?;
        let working = holds
            .into_iter()
            .filter_map(|(ticket, hold)| match hold.holder {
                claim::Holder::Session {
                    id,
                    kind: claim::Kind::Work,
                } => Some((ticket, id)),
                // An unreadable claim names no session to list.
                claim::Holder::Unreadable => None,
            })
            .collect();
        Ok(Listing {
            seen,
            working,
            caller: caller.map(str::to_string),
        })
    };
    (skipped, listing())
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
                "actor": seen.record.actor,
                "cluster": seen.record.cluster,
                "unstarted": seen.unstarted,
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
            "reason": UNRECORDED_REASON,
            "pid": Value::Null,
            "launched_at": Value::Null,
            "claim_held": true,
            "actor": Value::Null,
            "cluster": Value::Null,
            "unstarted": Value::Null,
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
            let detail = if seen.record.cluster {
                format!("cluster actor · {detail}")
            } else {
                detail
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
    let (skipped, read) = read_listing(
        &launches,
        &state.key,
        &state.slug,
        &store,
        now,
        caller.as_deref(),
    );
    for line in &skipped {
        say(line);
    }
    let mut listing = read?;
    with_heartbeats(&mut listing.seen);
    let rows = listing.rows();
    let out = match args.format {
        Format::Json => format!("{}\n", Value::Array(listing.json_rows())),
        Format::Text => rows.values().map(|row| row_text(row, now)).collect(),
    };
    if rows.is_empty() && matches!(args.format, Format::Text) {
        say(format_args!("no launches for {}", state.slug));
    }
    print_stdout(&out)?;
    if args.prune && prune(&listing.seen, &launches, &state.open, now) > 0 {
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
                say(format_args!(
                    "greenlift: could not prune the launch {}: {error}",
                    one.record.session
                ));
            }
        }
    }
    if pruned.is_empty() {
        say("greenlift: pruned 0 launches");
    } else {
        say(format_args!(
            "greenlift: pruned {} launches: {}",
            pruned.len(),
            pruned.join(" ")
        ));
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
    settle_bound: Duration,
) -> Option<i32> {
    let (id, session) = (&record.ticket, &record.session);
    let read = record::await_exit(
        launches,
        record,
        record::ExitWait::within(settle_bound),
        now_unix(),
        || {
            say(format_args!(
                "greenlift: {id} {session} ended; waiting up to {} s for its exit status",
                settle_bound.as_secs()
            ));
        },
    );
    if read.is_unchecked() && report.is_some() && interrupt::pending().is_none() {
        let why = match read {
            record::ExitRead::Gone => "it ended without one".to_string(),
            record::ExitRead::TimedOut => {
                format!("it still ran after {} s", settle_bound.as_secs())
            }
            // `NoShell` is silent (no shell here writes a status).
            record::ExitRead::Status(_) | record::ExitRead::NoShell => return read.status(),
        };
        say(format_args!(
            "greenlift: warning: no exit status for session {session} ({why}); its report is unchecked"
        ));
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

#[cfg(test)]
mod wait_contract_tests {
    use super::super::super::outcome::exit_code;
    use super::super::launch::WaitStats;
    use super::wait::{lost_sight, rerun_command, Earlier, WAIT_DEFAULT_SECS};
    use super::*;

    #[test]
    fn the_rerun_line_names_the_dir_and_a_cap_only_when_they_differ() {
        assert_eq!(
            rerun_command("p", "t1", None, WAIT_DEFAULT_SECS),
            "greenlift programme wait p t1"
        );
        assert_eq!(
            rerun_command("p", "t1", Some(Path::new("/a b/r")), 60),
            "greenlift programme wait p t1 --dir '/a b/r' --wait 60"
        );
    }

    #[test]
    fn five_failed_reads_end_11_after_a_success_and_1_before_one() {
        let stats = WaitStats {
            elapsed_s: 1,
            cap_s: 5,
            polls: 5,
        };
        let after = lost_sight(
            ("p", "t1"),
            "s",
            "boom",
            Earlier::Read,
            Format::Text,
            &stats,
        );
        assert!(matches!(after, Ok(CliOutcome::WaitBlocked)));
        let before = lost_sight(
            ("p", "t1"),
            "s",
            "boom",
            Earlier::Never,
            Format::Text,
            &stats,
        );
        assert!(matches!(before, Ok(CliOutcome::OperationalFailure)));
    }

    #[test]
    fn the_wait_exits_are_the_contracts() {
        for (outcome, code) in [
            (CliOutcome::WaitUnknown, 3),
            (CliOutcome::WaitBad, 10),
            (CliOutcome::WaitBlocked, 11),
            (CliOutcome::WaitPending, 75),
            (CliOutcome::Sigint, 130),
            (CliOutcome::Sigterm, 143),
        ] {
            assert_eq!(exit_code(&outcome), code, "{outcome:?}");
        }
    }
}
