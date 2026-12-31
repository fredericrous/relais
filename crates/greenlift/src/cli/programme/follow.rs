//! `greenlift programme follow`: print a launched session's transcript as
//! readable lines until it ends (fleet-orchestrator t35). It is what a herdr
//! viewer pane runs. It reads files only: it never signals, resumes or
//! attaches to the session, so the session stays the tick's.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_programme::programme::herdr;
use greenlift_programme::programme::launch::record::{self, LaunchRecord};
use greenlift_programme::programme::launch::{self as session, Report};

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

/// Writes one line and flushes it. A failure (a closed pane or pipe) is the
/// follower's signal to stop: nothing reads what it prints (t39).
fn say(out: &mut impl Write, line: &str) -> std::io::Result<()> {
    writeln!(out, "{line}")?;
    out.flush()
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
    let Some(record) = read_record(&launches, session_id) else {
        return Err(CliError::Usage {
            detail: format!(
                "no launch record for session {session_id}\nsee: greenlift programme launches <slug>"
            ),
        });
    };
    let ticket = record.ticket.clone();
    let mut out = std::io::stdout().lock();
    // A closed stdout ends the follower quietly: there is no pane to tell.
    let mut tail = Tail::new();
    let end_file = match pump(&mut out, &mut tail, &launches, session_id, cwd, record) {
        Ok(end_file) => end_file,
        Err(error) => {
            return Ok(stopped(
                &error,
                greenlift_core::procs::stdout_is_regular_file(),
            ));
        }
    };
    close_when_ended(&ticket, end_file);
    Ok(CliOutcome::Accepted)
}

/// How a follower that could not write ends. A closed pipe or pane is the
/// normal case (exit 0, like `head` closing a pipe; Rust ignores SIGPIPE, so
/// it arrives as an error; `NotConnected` is a closed socket or pane, with
/// nobody left to tell; `EIO` is a write to a pty whose pane was closed, seen
/// when SIGHUP is ignored, but not when stdout is a regular file, where it is
/// a real disk error); any other error is told on stderr and fails.
/// `mark_ended` is skipped either way: the pane is gone or unwritable.
fn stopped(error: &std::io::Error, stdout_is_file: bool) -> CliOutcome {
    use std::io::ErrorKind::{BrokenPipe, NotConnected};
    if matches!(error.kind(), BrokenPipe | NotConnected)
        || (greenlift_core::procs::closed_terminal(error) && !stdout_is_file)
    {
        return CliOutcome::Accepted;
    }
    // Not `eprintln!`: it panics when stderr is closed too (a dead pane).
    let _ = writeln!(std::io::stderr(), "greenlift: follow stopped: {error}"); // stderr closed too: nobody is left to tell
    CliOutcome::OperationalFailure
}

/// Prints the transcript until the session ends, then its end line. Returns
/// the first write error, so a follower whose stdout is gone stops polling,
/// and whether the `.end` file was kept (`Lost`: the pane must keep the lines).
fn pump(
    out: &mut impl Write,
    tail: &mut Tail,
    launches: &Path,
    session_id: &str,
    cwd: Option<&Path>,
    mut record: LaunchRecord,
) -> std::io::Result<EndFile> {
    say(
        out,
        &format!(
            "greenlift: following {} {} {} (session {session_id})",
            record.repo, record.slug, record.ticket
        ),
    )?;
    loop {
        // Judged before the read, so what the session wrote last is read
        // once more after it ended.
        if let Some(fresh) = read_record(launches, session_id) {
            record = fresh;
        }
        let running = alive(&record, launches);
        for entry in tail.lines(session_id) {
            for line in herdr::render(&entry) {
                say(out, &line)?;
            }
        }
        if !running {
            break;
        }
        std::thread::sleep(POLL);
    }
    let end = end_line(launches, session_id);
    let resume = resume_line(cwd, session_id);
    // The pane closes after this: the launch's files keep what it showed.
    let kept = match write_end_file(launches, session_id, &end, &resume) {
        Ok(()) => EndFile::Kept,
        Err(error) => {
            // Not `eprintln!`: it panics when stderr is closed too.
            let _ = writeln!(
                std::io::stderr(),
                "greenlift: could not write the end file, the pane stays open: {error}"
            ); // stderr closed too: nobody is left to tell
            EndFile::Lost
        }
    };
    say(out, &end)?;
    say(out, &resume)?;
    Ok(kept)
}

/// Whether the end line and resume command outlive the pane that showed them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EndFile {
    Kept,
    Lost,
}

/// Writes the end line and the resume command to a temp name, then renames
/// it, so a reader never sees half a file.
fn write_end_file(
    launches: &Path,
    session_id: &str,
    end: &str,
    resume: &str,
) -> std::io::Result<()> {
    let path = record::end_path(launches, session_id);
    let mut temp = path.clone().into_os_string();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let body = format!("{}\n{}\n", end.replace(['\n', '\r', '\t'], " "), resume);
    std::fs::write(&temp, body)?;
    std::fs::rename(&temp, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp); // best effort: the rename error is the one reported
    })
}

/// The command that continues the session where it ran.
fn resume_line(cwd: Option<&Path>, session_id: &str) -> String {
    let dir = cwd.map_or_else(|| ".".to_string(), |dir| dir.to_string_lossy().into_owned());
    format!(
        "cd {} && claude --resume {session_id}",
        super::shell_quote(&dir)
    )
}

/// The pane this follower runs in is closed once its session ended. Closing
/// it sends this process SIGHUP, so a detached helper does it: a new session
/// of its own, stdio null. When the helper cannot be started the pane is
/// renamed `<ticket> [ended]` instead, and the tick's sweep closes it. The
/// same happens when the end file was not kept: the pane then holds the end
/// line and the resume command, so it must not close at once.
fn close_when_ended(ticket: &str, end_file: EndFile) {
    let Ok(pane) = std::env::var("HERDR_PANE_ID") else {
        return;
    };
    if herdr::disabled() {
        return;
    }
    close_or_mark(ticket, &pane, end_file, &spawn_closer, &mark_ended);
}

fn close_or_mark(
    ticket: &str,
    pane: &str,
    end_file: EndFile,
    spawn: &dyn Fn(&str) -> std::io::Result<()>,
    mark: &dyn Fn(&str),
) {
    match end_file {
        EndFile::Lost => mark(ticket),
        EndFile::Kept => {
            if spawn(pane).is_err() {
                mark(ticket);
            }
        }
    }
}

pub(crate) fn spawn_closer(pane: &str) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut command = std::process::Command::new(exe);
    command
        .args(["programme", "close-pane", pane])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // setsid(2) in pre_exec: the helper outlives the pane's hangup.
    greenlift_core::procs::own_session(command)
        .spawn()
        .map(drop)
}

/// `greenlift programme close-pane <pane>` (hidden): what the detached helper
/// runs. A failure is one line in the watch log, never an exit status
/// anyone reads.
pub(crate) fn close_pane_command(pane: &str) -> Result<CliOutcome, CliError> {
    let Some(cli) = herdr::Cli::from_environment() else {
        return Ok(CliOutcome::OperationalFailure);
    };
    if let Err(cause) = herdr::close_up(&cli, pane) {
        let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
        let now = super::now_unix();
        herdr::note_cause(
            &greenlift_programme::programme::watch::resume::watch_dir(&state_dir),
            &cause,
            now,
            herdr::SKIP_WINDOW,
        );
        return Ok(CliOutcome::OperationalFailure);
    }
    Ok(CliOutcome::Accepted)
}

/// Renames the pane this follower runs in, so the next launch can count and
/// close the ended ones. A failure is dropped: the pane still shows the end.
fn mark_ended(ticket: &str) {
    use greenlift_programme::programme::herdr::Api;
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
    Some(
        text.parse::<i32>()
            .map_or_else(|_| "unknown".to_string(), |code| code.to_string()),
    )
}

/// What a resumed follow waits on.
struct Resumed<'a> {
    session: &'a str,
    exit_file: &'a Path,
    pid: u32,
    limit: Duration,
    grace: Duration,
}

type Say<'a> = &'a mut dyn FnMut(&str) -> std::io::Result<()>;

/// Prints the resumed session's transcript until it ends, and returns how
/// it ended. A gone process (`alive` says so; a pid owned by another user
/// reads as gone and a reused pid as alive, which the limit bounds) gets a
/// short grace before it counts as having no exit file. A write error (a
/// closed pane) stops it, as in `pump`. The flag says the session ended:
/// after the 48 h limit it may still run, and its pane is not marked ended.
fn wait_resumed(
    wait: &Resumed<'_>,
    alive: &dyn Fn(u32) -> bool,
    say: Say<'_>,
) -> std::io::Result<(String, bool)> {
    let mut tail = Tail::new();
    let started = std::time::Instant::now();
    loop {
        let mut exit = read_exit(wait.exit_file);
        if exit.is_none() && !alive(wait.pid) {
            std::thread::sleep(wait.grace);
            exit = read_exit(wait.exit_file);
            if exit.is_none() {
                drain(&mut tail, wait.session, say)?;
                return Ok(("ended (exit unknown: no exit file)".to_string(), true));
            }
        }
        // Judged before the read, so what the session wrote last is read
        // once more after it ended.
        drain(&mut tail, wait.session, say)?;
        if let Some(code) = exit {
            return Ok((format!("ended (exit {code})"), true));
        }
        if started.elapsed() >= wait.limit {
            return Ok(("stopped following after 48 h".to_string(), false));
        }
        std::thread::sleep(POLL);
    }
}

fn drain(tail: &mut Tail, session: &str, say: Say<'_>) -> std::io::Result<()> {
    for entry in tail.lines(session) {
        for line in herdr::render(&entry) {
            say(&line)?;
        }
    }
    Ok(())
}

/// `follow` for a session the watcher resumed (t40): no launch record, so
/// the end is the resume's exit file, the process's absence, or 48 h. A
/// closed stdout ends it quietly, as for a launch (t39).
pub(crate) fn follow_resumed_command(
    session_id: &str,
    cwd: Option<&Path>,
    exit_file: &Path,
    pid: u32,
    label: &str,
) -> Result<CliOutcome, CliError> {
    let mut out = std::io::stdout().lock();
    let mut over = false;
    let mut run = |out: &mut std::io::StdoutLock<'_>| -> std::io::Result<()> {
        say(
            out,
            &format!(
                "greenlift: following {label} (session {session_id}); waiting for {}",
                exit_file.display()
            ),
        )?;
        let (ending, ended) = wait_resumed(
            &Resumed {
                session: session_id,
                exit_file,
                pid,
                limit: RESUMED_LIMIT,
                grace: GRACE,
            },
            &greenlift_core::procs::alive,
            &mut |line| say(out, line),
        )?;
        over = ended;
        say(out, &ending)?;
        let dir = cwd.map_or_else(|| ".".to_string(), |dir| dir.to_string_lossy().into_owned());
        say(
            out,
            &format!(
                "cd {} && claude --resume {session_id}",
                super::shell_quote(&dir)
            ),
        )
    };
    if let Err(error) = run(&mut out) {
        return Ok(stopped(
            &error,
            greenlift_core::procs::stdout_is_regular_file(),
        ));
    }
    if over {
        mark_ended(label);
    }
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Accepts `ok` writes, then fails like a closed pipe.
    struct Closing {
        ok: usize,
        lines: usize,
    }

    impl Write for Closing {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.lines >= self.ok {
                return Err(std::io::ErrorKind::BrokenPipe.into());
            }
            self.lines += buf.iter().filter(|byte| **byte == b'\n').count();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn record(pid: Option<u32>) -> LaunchRecord {
        LaunchRecord {
            version: 1,
            repo: "r".into(),
            repo_key: "r".into(),
            slug: "s".into(),
            ticket: "t1".into(),
            session: "t39-no-such-session-id".into(),
            driver: "d".into(),
            pid,
            started: None,
            launcher_pid: None,
            launched_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs() as i64),
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: false,
        }
    }

    #[test]
    fn a_failed_end_write_marks_the_pane_instead_of_closing_it() {
        let marked = std::cell::RefCell::new(Vec::new());
        let spawned = std::cell::RefCell::new(0);
        let spawn = |_: &str| {
            *spawned.borrow_mut() += 1;
            Ok(())
        };
        let mark = |ticket: &str| marked.borrow_mut().push(ticket.to_string());
        close_or_mark("t1", "p1", EndFile::Lost, &spawn, &mark);
        assert_eq!(*spawned.borrow(), 0);
        assert_eq!(*marked.borrow(), vec!["t1".to_string()]);
        close_or_mark("t2", "p1", EndFile::Kept, &spawn, &mark);
        assert_eq!(*spawned.borrow(), 1);
        assert_eq!(marked.borrow().len(), 1);
    }

    #[test]
    fn the_end_file_is_renamed_into_place_and_tabs_are_stripped() {
        let dir = greenlift_core::test_support::temp_dir("follow-endfile");
        write_end_file(&dir, "sess", "DONE a\tb\nc", "cd . && claude --resume sess").unwrap();
        let body = std::fs::read_to_string(record::end_path(&dir, "sess")).unwrap();
        assert_eq!(body, "DONE a b c\ncd . && claude --resume sess\n");
        assert!(!dir.join("sess.end.tmp").exists());
        // An unwritable target directory fails instead of panicking.
        assert!(write_end_file(&dir.join("missing"), "sess", "x", "y").is_err());
    }

    /// t39: a follower whose stdout is closed returns at its first failed
    /// write, even while its session still runs, instead of polling on.
    #[test]
    fn a_closed_stdout_ends_the_follower_while_the_session_runs() {
        let dir = greenlift_core::test_support::temp_dir("follow-closed");
        let mut out = Closing { ok: 0, lines: 0 };
        let live = record(Some(std::process::id()));
        assert!(pump(
            &mut out,
            &mut Tail::new(),
            &dir,
            "t39-no-such-session-id",
            None,
            live
        )
        .is_err());
    }

    /// The loop's own write is checked: the header is accepted, a transcript
    /// line is not, and the session still runs.
    #[test]
    fn a_closed_stdout_ends_the_follower_at_a_transcript_line() {
        let dir = greenlift_core::test_support::temp_dir("follow-line");
        let transcript = dir.join("t.jsonl");
        std::fs::write(
            &transcript,
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"hello\"}]}}\n",
        )
        .unwrap();
        let mut tail = Tail::new();
        tail.path = Some(transcript);
        let mut out = Closing { ok: 1, lines: 0 };
        let live = record(Some(std::process::id()));
        assert!(pump(
            &mut out,
            &mut tail,
            &dir,
            "t39-no-such-session-id",
            None,
            live
        )
        .is_err());
        assert_eq!(out.lines, 1);
    }

    /// Only a closed pipe or pane is a quiet exit.
    #[test]
    fn only_a_closed_pipe_or_pane_is_a_quiet_exit() {
        let pipe = std::io::Error::from(std::io::ErrorKind::BrokenPipe);
        assert!(matches!(stopped(&pipe, false), CliOutcome::Accepted));
        let gone = std::io::Error::from(std::io::ErrorKind::NotConnected);
        assert!(matches!(stopped(&gone, false), CliOutcome::Accepted));
        // A closed pty gives EIO (pilot: herdr pane close with SIGHUP ignored).
        #[cfg(unix)]
        {
            let pty = std::io::Error::from_raw_os_error(5); // EIO on macOS and Linux
            assert!(matches!(stopped(&pty, false), CliOutcome::Accepted));
            // The same errno on a redirect to disk is a real failure.
            assert!(matches!(
                stopped(&pty, true),
                CliOutcome::OperationalFailure
            ));
        }
        let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
        assert!(matches!(
            stopped(&full, false),
            CliOutcome::OperationalFailure
        ));
    }

    /// The end line and the resume command are written too: a pane closed
    /// at the end is an error, and an open one gets all three lines.
    #[test]
    fn a_closed_stdout_at_the_end_line_is_an_error() {
        let dir = greenlift_core::test_support::temp_dir("follow-end");
        // No pid and no process with this session in its argv: the session
        // reads as ended at once.
        let mut out = Closing { ok: 1, lines: 0 };
        assert!(pump(
            &mut out,
            &mut Tail::new(),
            &dir,
            "t39-no-such-session-id",
            None,
            record(None)
        )
        .is_err());
        let mut open = Closing { ok: 99, lines: 0 };
        assert!(pump(
            &mut open,
            &mut Tail::new(),
            &dir,
            "t39-no-such-session-id",
            None,
            record(None)
        )
        .is_ok());
        assert_eq!(open.lines, 3);
    }

    fn wait(exit_file: &Path, pid: u32, limit: Duration) -> String {
        let wait = Resumed {
            session: "s",
            exit_file,
            pid,
            limit,
            grace: Duration::from_millis(20),
        };
        wait_resumed(&wait, &|pid| pid == 1, &mut |_| Ok(()))
            .unwrap()
            .0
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
    fn a_resume_ends_when_its_own_exit_file_is_written() {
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
        let ending = wait_resumed(&wait, &|_| false, &mut |_| Ok(())).unwrap().0;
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
