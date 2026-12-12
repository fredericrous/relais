//! `relais programme follow`: print a launched session's transcript as
//! readable lines until it ends (fleet-orchestrator t35). It is what a herdr
//! viewer pane runs. It reads files only: it never signals, resumes or
//! attaches to the session, so the session stays the tick's.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use relais::programme::herdr;
use relais::programme::launch::record::{self, LaunchRecord};
use relais::programme::launch::{self as session, Report};

use super::{CliError, CliOutcome};

/// How often the transcript is read for new lines.
const POLL: Duration = Duration::from_millis(500);

/// Reads whole lines that were appended to a file since the last read.
struct Tail {
    path: Option<PathBuf>,
    offset: u64,
    partial: Vec<u8>,
}

impl Tail {
    fn new() -> Self {
        Self {
            path: None,
            offset: 0,
            partial: Vec::new(),
        }
    }

    /// The JSON lines written since the last call; the transcript is looked
    /// up until it exists.
    fn lines(&mut self, session: &str) -> Vec<serde_json::Value> {
        if self.path.is_none() {
            self.path = greenlift_core::paths::claude_projects_dir()
                .ok()
                .and_then(|projects| greenlift_core::paths::find_transcript(&projects, session));
        }
        let Some(path) = &self.path else {
            return Vec::new();
        };
        let Ok(mut file) = std::fs::File::open(path) else {
            return Vec::new();
        };
        // A shorter file is a new one: read it from its start.
        if file.metadata().is_ok_and(|meta| meta.len() < self.offset) {
            self.offset = 0;
            self.partial.clear();
        }
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        self.offset += bytes.len() as u64;
        self.partial.extend_from_slice(&bytes);
        let mut entries = Vec::new();
        while let Some(end) = self.partial.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.partial.drain(..=end).collect();
            if let Ok(entry) = serde_json::from_slice(&line) {
                entries.push(entry);
            }
        }
        entries
    }
}

fn read_record(launches: &Path, session: &str) -> Option<LaunchRecord> {
    let bytes = std::fs::read(record::record_path(launches, session)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn alive(record: &LaunchRecord, launches: &Path) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    if let Ok(Some(bytes)) = record::read_result_file(launches, &record.session) {
        if session::has_result(&bytes) {
            return false;
        }
    }
    record::liveness(record, now, false, None).session_alive
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// How the session ended, as the line the pane shows.
fn end_line(launches: &Path, session_id: &str) -> String {
    let ending = match record::read_result_file(launches, session_id) {
        Ok(Some(bytes)) => session::read_result(&bytes, session_id),
        _ => session::SessionResult {
            result: None,
            report: None,
            problem: Some("no result file".to_string()),
        },
    };
    match ending.report {
        Some(Report { kind, text }) => format!("{} {text}", kind.as_str().to_uppercase()),
        None => format!(
            "ended with no DONE or HELD line: {}",
            ending.problem.unwrap_or_default()
        ),
    }
}

pub(crate) fn follow_command(session_id: &str, cwd: Option<&Path>) -> Result<CliOutcome, CliError> {
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let launches = record::launches_dir(&state_dir);
    let Some(mut record) = read_record(&launches, session_id) else {
        return Err(CliError::Usage {
            detail: format!(
                "no launch record for session {session_id}\nsee: relais programme launches <slug>"
            ),
        });
    };
    let ticket = record.ticket.clone();
    say(&format!(
        "relais: following {} {} {} (session {session_id})",
        record.repo, record.slug, ticket
    ));
    let mut tail = Tail::new();
    loop {
        // Judged before the read, so what the session wrote last is read
        // once more after it ended.
        if let Some(fresh) = read_record(&launches, session_id) {
            record = fresh;
        }
        let running = alive(&record, &launches);
        for entry in tail.lines(session_id) {
            for line in herdr::render(&entry) {
                say(&line);
            }
        }
        if !running {
            break;
        }
        std::thread::sleep(POLL);
    }
    say(&end_line(&launches, session_id));
    let dir = cwd.map_or_else(|| ".".to_string(), |dir| dir.to_string_lossy().into_owned());
    say(&format!(
        "cd {} && claude --resume {session_id}",
        super::shell_quote(&dir)
    ));
    mark_ended(&ticket);
    Ok(CliOutcome::Accepted)
}

/// Renames the pane this follower runs in, so the next launch can count and
/// close the ended ones. A failure is dropped: the pane still shows the end.
fn mark_ended(ticket: &str) {
    use relais::programme::herdr::Api;
    let Ok(pane) = std::env::var("HERDR_PANE_ID") else {
        return;
    };
    if let Some(cli) = herdr::Cli::from_environment() {
        let _ = cli.call(&["pane", "rename", &pane, &herdr::ended_name(ticket)]);
    }
}
