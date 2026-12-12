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

/// How long a gone process may take to leave its exit file.
const GRACE: Duration = Duration::from_secs(2);

/// A resumed session ends after this long even with no exit file.
const RESUMED_LIMIT: Duration = Duration::from_secs(48 * 3600);

/// How a resume's exit file reads: `None` while it is absent or empty (the
/// shell may be mid-write), else the status or `unknown`.
fn read_exit(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(match text.parse::<i32>() {
        Ok(code) => code.to_string(),
        Err(_) => "unknown".to_string(),
    })
}

/// What a resumed follow waits on.
struct Resumed<'a> {
    session: &'a str,
    exit_file: &'a Path,
    pid: u32,
    limit: Duration,
    grace: Duration,
}

/// Prints the resumed session's transcript until it ends, and returns how
/// it ended. A gone process (`alive` says so; a pid owned by another user
/// reads as gone and a reused pid as alive, which the limit bounds) gets a
/// short grace before it counts as having no exit file.
fn wait_resumed(
    wait: &Resumed<'_>,
    alive: &dyn Fn(u32) -> bool,
    say: &mut dyn FnMut(&str),
) -> String {
    let mut tail = Tail::new();
    let started = std::time::Instant::now();
    loop {
        let mut exit = read_exit(wait.exit_file);
        if exit.is_none() && !alive(wait.pid) {
            std::thread::sleep(wait.grace);
            exit = read_exit(wait.exit_file);
            if exit.is_none() {
                drain(&mut tail, wait.session, say);
                return "ended (exit unknown: no exit file)".to_string();
            }
        }
        // Judged before the read, so what the session wrote last is read
        // once more after it ended.
        drain(&mut tail, wait.session, say);
        if let Some(code) = exit {
            return format!("ended (exit {code})");
        }
        if started.elapsed() >= wait.limit {
            return "stopped following after 48 h".to_string();
        }
        std::thread::sleep(POLL);
    }
}

fn drain(tail: &mut Tail, session: &str, say: &mut dyn FnMut(&str)) {
    for entry in tail.lines(session) {
        for line in herdr::render(&entry) {
            say(&line);
        }
    }
}

/// `follow` for a session the watcher resumed (t40): no launch record, so
/// the end is the resume's exit file, the process's absence, or 48 h.
pub(crate) fn follow_resumed_command(
    session_id: &str,
    cwd: Option<&Path>,
    exit_file: &Path,
    pid: u32,
    label: &str,
) -> Result<CliOutcome, CliError> {
    say(&format!(
        "relais: following {label} (session {session_id}); waiting for {}",
        exit_file.display()
    ));
    let ending = wait_resumed(
        &Resumed {
            session: session_id,
            exit_file,
            pid,
            limit: RESUMED_LIMIT,
            grace: GRACE,
        },
        &greenlift_core::procs::alive,
        &mut |line| say(line),
    );
    say(&ending);
    let dir = cwd.map_or_else(|| ".".to_string(), |dir| dir.to_string_lossy().into_owned());
    say(&format!(
        "cd {} && claude --resume {session_id}",
        super::shell_quote(&dir)
    ));
    mark_ended(label);
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(exit_file: &Path, pid: u32, limit: Duration) -> String {
        let wait = Resumed {
            session: "s",
            exit_file,
            pid,
            limit,
            grace: Duration::from_millis(20),
        };
        wait_resumed(&wait, &|pid| pid == 1, &mut |_| {})
    }

    #[test]
    fn an_exit_file_reads_when_whole() {
        let dir = greenlift_core::test_support::temp_dir("follow-exit");
        let file = dir.join("s-1.exit");
        assert_eq!(read_exit(&file), None, "absent");
        std::fs::write(&file, "").unwrap();
        assert_eq!(read_exit(&file), None, "empty");
        std::fs::write(&file, "3\n").unwrap();
        assert_eq!(read_exit(&file).as_deref(), Some("3"));
        std::fs::write(&file, "x").unwrap();
        assert_eq!(read_exit(&file).as_deref(), Some("unknown"));
    }

    #[test]
    fn a_resume_ends_on_its_own_exit_file_and_not_a_stale_one() {
        let dir = greenlift_core::test_support::temp_dir("follow-own");
        std::fs::write(dir.join("s-1.exit"), "0").unwrap();
        let own = dir.join("s-2.exit");
        std::fs::write(&own, "").unwrap();
        let writer = {
            let own = own.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(700));
                std::fs::write(own, "3").unwrap();
            })
        };
        // Pid 1 is alive for the fake, so only the file can end it.
        assert_eq!(wait(&own, 1, Duration::from_secs(30)), "ended (exit 3)");
        writer.join().unwrap();
    }

    #[test]
    fn a_gone_process_with_no_exit_file_ends_after_the_grace() {
        let dir = greenlift_core::test_support::temp_dir("follow-gone");
        assert_eq!(
            wait(&dir.join("never.exit"), 2, Duration::from_secs(30)),
            "ended (exit unknown: no exit file)"
        );
    }

    #[test]
    fn a_file_written_during_the_grace_counts() {
        let dir = greenlift_core::test_support::temp_dir("follow-grace");
        let own = dir.join("s-3.exit");
        let writer = {
            let own = own.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(5));
                std::fs::write(own, "0").unwrap();
            })
        };
        let wait = Resumed {
            session: "s",
            exit_file: &own,
            pid: 2,
            limit: Duration::from_secs(30),
            grace: Duration::from_millis(300),
        };
        let ending = wait_resumed(&wait, &|_| false, &mut |_| {});
        writer.join().unwrap();
        assert_eq!(ending, "ended (exit 0)");
    }

    #[test]
    fn a_follow_past_its_limit_stops() {
        let dir = greenlift_core::test_support::temp_dir("follow-limit");
        assert_eq!(
            wait(&dir.join("never.exit"), 1, Duration::ZERO),
            "stopped following after 48 h"
        );
    }
}
