//! Starting a programme ticket as an independent session (drive-only t05).
//!
//! A driver claims a ticket, then `relais programme launch` hands the claim
//! to a fresh session id and starts the ticket there through a
//! [`Launcher`]. The one launcher today runs Claude Code headless
//! (`claude -p --session-id`); a pod launcher can follow behind the same
//! trait. The pure parts live here: the session id, the brief, which
//! environment variables name the driver, and how the session's result is
//! read. The command itself, with its claim handling, is
//! `cli/programme/launch.rs`.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// The heading of the programme skill's section a ticket session follows.
/// `claude-plugin/skills/programme/SKILL.md` must keep it: a unit test
/// reads the skill, so a rewrite that renames it fails here first.
pub const TICKET_PROTOCOL_HEADING: &str = "### The ticket protocol";

/// The program the Claude Code launcher runs, unless [`LAUNCHER_ENV`] names
/// another.
pub const CLAUDE_PROGRAM: &str = "claude";

/// A test seam: the program run instead of `claude`, so tests stand a fake
/// launcher in. Read from the environment only.
pub const LAUNCHER_ENV: &str = "RELAIS_LAUNCHER";

/// The variable that carries the driver's session id into the session.
pub const DRIVER_ENV: &str = "RELAIS_DRIVER_SESSION";

/// The longest report line printed, in characters.
pub const REPORT_MAX_CHARS: usize = 200;

/// How often a waiting launcher says the session is still running.
pub const HEARTBEAT: Duration = Duration::from_secs(5 * 60);

/// How often the launcher looks whether the session ended.
const POLL: Duration = Duration::from_millis(200);

/// The driver's session-identity variables, dropped from the session's
/// environment: with them the session would act as, or report to, the
/// driver. Auth and provider settings (`CLAUDE_CODE_OAUTH_TOKEN`,
/// `CLAUDE_CODE_USE_BEDROCK`, …) pass through.
const IDENTITY_NAMES: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_PID",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "RELAIS_SESSION_ID",
    DRIVER_ENV,
];

/// Prefixes of identity variables: a child session's link to its parent,
/// and the parent's messaging channel.
const IDENTITY_PREFIXES: &[&str] = &["CLAUDE_CODE_CHILD_", "CLAUDE_CODE_MESSAGING_"];

/// Whether `name` is one of the driver's identity variables.
pub fn is_identity_variable(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    IDENTITY_NAMES.contains(&name)
        || IDENTITY_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// A random version-4 UUID, as Claude Code's `--session-id` takes it.
pub fn new_session_id() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    greenlift_core::procs::os_random(&mut bytes)?;
    Ok(format_uuid_v4(bytes))
}

/// `bytes` as a version-4, variant-1 UUID string.
fn format_uuid_v4(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// What the brief tells the session about its ticket.
pub struct BriefFacts<'a> {
    /// The main checkout of the map's repository.
    pub repo_path: &'a Path,
    pub slug: &'a str,
    pub id: &'a str,
    /// The ticket's `type`.
    pub kind: &'a str,
    pub session: &'a str,
    pub driver: &'a str,
}

/// The prompt a ticket session starts on: where its ticket and map are,
/// who it is and who drives it, which protocol it follows, and the one
/// line it must end with.
pub fn brief(facts: &BriefFacts<'_>) -> String {
    let BriefFacts {
        repo_path,
        slug,
        id,
        kind,
        session,
        driver,
    } = facts;
    let repo = repo_path.display();
    let heading = TICKET_PROTOCOL_HEADING.trim_start_matches('#').trim();
    format!(
        "You are a ticket agent in a relais programme drive, started by `relais programme launch` as your own session. \
Do ticket {id} of programme {slug} (repo {repo}). Read it with: git -C {repo} show origin/main:docs/programmes/{slug}/{id}.md, \
and the map's Destination and Notes in docs/programmes/{slug}/map.md.\n\n\
Your session id is {session}; the driver's is {driver}. The driver claimed the ticket and handed the claim to your session: \
a `relais programme claim` you run refreshes it. Never pass --steal, do not enter plan mode, and do not touch the map's Handoff or any other ticket.\n\n\
Follow the \"{heading}\" section of the relais `programme` skill for a {kind} ticket, on the branch prog/{slug}/{id}.\n\n\
End your final answer with exactly one last line: `DONE <PR>` or `HELD <reason>`."
    )
}

/// One session to start.
pub struct Launch {
    pub session: String,
    pub driver: String,
    /// `<slug>/<id>`, the session's display name.
    pub name: String,
    /// Where the session starts: the map's main checkout.
    pub cwd: PathBuf,
    pub brief: String,
    pub model: Option<String>,
    pub permission_mode: String,
    /// Where the session's result is written.
    pub result_file: PathBuf,
}

/// How a session ended: its exit code, or 128 plus the signal that killed
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ended {
    pub exit: i32,
}

/// A session that was started.
pub trait Running {
    /// `Some` once the session ended.
    fn try_end(&mut self) -> io::Result<Option<Ended>>;
}

/// Starts a ticket session. An error means nothing started.
pub trait Launcher {
    fn start(&self, launch: &Launch) -> io::Result<Box<dyn Running>>;
}

/// Waits for `running` to end, calling `tick` with the time waited every
/// `every`.
pub fn wait(
    running: &mut dyn Running,
    every: Duration,
    tick: &mut dyn FnMut(Duration),
) -> io::Result<Ended> {
    let started = Instant::now();
    let mut next = every;
    loop {
        if let Some(ended) = running.try_end()? {
            return Ok(ended);
        }
        let waited = started.elapsed();
        if waited >= next {
            tick(waited);
            next += every;
        }
        std::thread::sleep(POLL);
    }
}

/// The Claude Code launcher: `<program> -p <brief> --session-id <id>
/// --output-format json`, in its own session and process group, so a
/// launcher that is killed leaves the ticket running, with stdout in the
/// launch's result file.
pub struct ClaudeCode {
    pub program: PathBuf,
}

impl ClaudeCode {
    /// `claude`, or the program [`LAUNCHER_ENV`] names.
    pub fn from_environment() -> Self {
        let program = std::env::var_os(LAUNCHER_ENV)
            .filter(|value| !value.is_empty())
            .map_or_else(|| PathBuf::from(CLAUDE_PROGRAM), PathBuf::from);
        Self { program }
    }

    fn command(&self, launch: &Launch, stdout: File) -> Command {
        let mut command = Command::new(&self.program);
        command
            .arg("-p")
            .arg(&launch.brief)
            .args(["--session-id", &launch.session])
            .args(["--output-format", "json"])
            .args(["--permission-mode", &launch.permission_mode])
            .args(["-n", &launch.name]);
        if let Some(model) = &launch.model {
            command.args(["--model", model]);
        }
        for (name, _) in std::env::vars_os() {
            if is_identity_variable(&name) {
                command.env_remove(&name);
            }
        }
        command
            .env("RELAIS_SESSION_ID", &launch.session)
            .env(DRIVER_ENV, &launch.driver)
            .current_dir(&launch.cwd)
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(Stdio::inherit());
        greenlift_core::procs::own_session(command)
    }
}

impl Launcher for ClaudeCode {
    fn start(&self, launch: &Launch) -> io::Result<Box<dyn Running>> {
        let stdout = create_result_file(&launch.result_file)?;
        let child = self.command(launch, stdout).spawn()?;
        Ok(Box::new(ChildSession(child)))
    }
}

struct ChildSession(Child);

impl Running for ChildSession {
    fn try_end(&mut self) -> io::Result<Option<Ended>> {
        Ok(self.0.try_wait()?.map(|status| Ended {
            exit: exit_of(status),
        }))
    }
}

fn exit_of(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    -1
}

/// The result file, readable by its owner only, in a directory only its
/// owner can list: it holds the session's whole final answer.
fn create_result_file(path: &Path) -> io::Result<File> {
    let mut dir = std::fs::DirBuilder::new();
    dir.recursive(true);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        dir.mode(0o700);
        options.mode(0o600);
    }
    if let Some(parent) = path.parent() {
        dir.create(parent)?;
    }
    options.open(path)
}

/// Which line a session ended with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    Done,
    Held,
}

impl ReportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Held => "held",
        }
    }
}

/// The `DONE <PR>` or `HELD <reason>` line, made safe to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub kind: ReportKind,
    pub text: String,
}

/// What the result file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    /// The session's final answer, when the file held a result.
    pub result: Option<String>,
    pub report: Option<Report>,
    /// Why no report counts, when none does.
    pub problem: Option<String>,
}

/// Reads Claude Code's `-p --output-format json` result from `bytes`. A
/// report counts only from a result that is not an error and names
/// `session`: the last line of `result` that starts with `DONE ` or
/// `HELD `.
pub fn read_result(bytes: &[u8], session: &str) -> Read {
    let text = String::from_utf8_lossy(bytes);
    let Some(object) = result_object(&text) else {
        return Read {
            result: None,
            report: None,
            problem: Some("the session printed no JSON result".to_string()),
        };
    };
    let result = object
        .get("result")
        .and_then(Value::as_str)
        .map(str::to_string);
    let problem = if object.get("is_error").and_then(Value::as_bool) != Some(false) {
        Some("the result is an error".to_string())
    } else if object.get("session_id").and_then(Value::as_str) != Some(session) {
        Some(format!("the result is not session {session}'s"))
    } else {
        None
    };
    let report = match (&problem, &result) {
        (None, Some(result)) => report_line(result),
        _ => None,
    };
    let problem = match (problem, &report) {
        (Some(problem), _) => Some(problem),
        (None, None) => Some("no DONE or HELD line".to_string()),
        (None, Some(_)) => None,
    };
    Read {
        result,
        report,
        problem,
    }
}

/// The result object: the document itself, or the last `"type": "result"`
/// element of an array, or the last line that parses as one.
fn result_object(text: &str) -> Option<serde_json::Map<String, Value>> {
    let is_result = |value: &Value| value.get("type").and_then(Value::as_str) == Some("result");
    let pick = |value: Value| -> Option<serde_json::Map<String, Value>> {
        match value {
            Value::Object(map) => Some(map),
            Value::Array(items) => items
                .into_iter()
                .rev()
                .find(is_result)
                .and_then(|v| v.as_object().cloned()),
            _ => None,
        }
    };
    if let Ok(value) = serde_json::from_str::<Value>(text.trim()) {
        return pick(value);
    }
    text.lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .find(|value| value.is_object())
        .and_then(pick)
}

fn report_line(result: &str) -> Option<Report> {
    result.lines().rev().find_map(|line| {
        let line = printable(line);
        let line = line.trim();
        let kind = if line.starts_with("DONE ") {
            ReportKind::Done
        } else if line.starts_with("HELD ") {
            ReportKind::Held
        } else {
            return None;
        };
        Some(Report {
            kind,
            text: cut(line, REPORT_MAX_CHARS),
        })
    })
}

/// The last `n` lines of `result`, each made safe to print and cut.
pub fn tail_lines(result: &str, n: usize) -> Vec<String> {
    let lines: Vec<&str> = result.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..]
        .iter()
        .map(|line| cut(&printable(line), REPORT_MAX_CHARS))
        .collect()
}

/// `text` without escape sequences and control characters, so a line a
/// model wrote cannot move the cursor or recolour the terminal.
pub fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.next() {
                // CSI: parameters and intermediates up to a final byte.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC: up to BEL or ST.
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c == '\t' {
            out.push(' ');
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut cut: String = text.chars().take(max.saturating_sub(1)).collect();
        cut.push('…');
        cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn the_skill_keeps_the_ticket_protocol_heading() {
        let skill = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../claude-plugin/skills/programme/SKILL.md");
        let text = std::fs::read_to_string(&skill).expect("the programme skill");
        assert!(
            text.lines().any(|line| line == TICKET_PROTOCOL_HEADING),
            "{} has no `{TICKET_PROTOCOL_HEADING}` line: the launch brief names it",
            skill.display()
        );
    }

    #[test]
    fn a_session_id_is_a_version_4_uuid() {
        for _ in 0..1000 {
            let id = new_session_id().expect("os random");
            assert_eq!(id.len(), 36, "{id}");
            let bytes = id.as_bytes();
            for at in [8, 13, 18, 23] {
                assert_eq!(bytes[at], b'-', "{id}");
            }
            assert_eq!(bytes[14], b'4', "{id}");
            assert!(b"89ab".contains(&bytes[19]), "{id}");
            assert!(id
                .chars()
                .all(|c| c == '-' || c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        }
        assert_eq!(
            format_uuid_v4([0xff; 16]),
            "ffffffff-ffff-4fff-bfff-ffffffffffff"
        );
    }

    #[test]
    fn identity_variables_are_dropped_and_auth_is_kept() {
        for name in [
            "CLAUDECODE",
            "CLAUDE_PID",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_CODE_ENTRYPOINT",
            "CLAUDE_CODE_CHILD_SESSION",
            "CLAUDE_CODE_CHILD_NOTES_DIR",
            "CLAUDE_CODE_MESSAGING_SOCKET",
            "CLAUDE_CODE_MESSAGING_TOKEN",
            "RELAIS_SESSION_ID",
            "RELAIS_DRIVER_SESSION",
        ] {
            assert!(is_identity_variable(OsStr::new(name)), "{name}");
        }
        for name in [
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_VERTEX",
            "ANTHROPIC_API_KEY",
            "PATH",
        ] {
            assert!(!is_identity_variable(OsStr::new(name)), "{name}");
        }
    }

    fn result(is_error: bool, session: &str, text: &str) -> Vec<u8> {
        serde_json::json!({
            "type": "result",
            "subtype": "success",
            "is_error": is_error,
            "session_id": session,
            "result": text,
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn the_last_done_or_held_line_is_the_report() {
        let read = read_result(
            &result(
                false,
                "u",
                "work\nHELD not this one\nmore\nDONE https://x/pull/7\n",
            ),
            "u",
        );
        assert_eq!(
            read.report,
            Some(Report {
                kind: ReportKind::Done,
                text: "DONE https://x/pull/7".to_string()
            })
        );
        assert_eq!(read.problem, None);
        let held = read_result(&result(false, "u", "HELD needs a secret"), "u");
        assert_eq!(held.report.map(|r| r.kind), Some(ReportKind::Held));
    }

    #[test]
    fn an_error_a_foreign_session_or_no_line_is_no_report() {
        let error = read_result(&result(true, "u", "DONE x"), "u");
        assert_eq!(error.report, None);
        assert_eq!(error.problem.as_deref(), Some("the result is an error"));
        let foreign = read_result(&result(false, "other", "DONE x"), "u");
        assert_eq!(foreign.report, None);
        let none = read_result(&result(false, "u", "I did things"), "u");
        assert_eq!(none.problem.as_deref(), Some("no DONE or HELD line"));
        assert_eq!(none.result.as_deref(), Some("I did things"));
        let garbage = read_result(b"not json", "u");
        assert_eq!(garbage.result, None);
        assert!(garbage.problem.is_some());
        let empty = read_result(b"", "u");
        assert_eq!(empty.report, None);
    }

    #[test]
    fn an_array_or_a_stream_finds_the_result_object() {
        let array = format!(
            "[{{\"type\":\"system\"}},{}]",
            String::from_utf8(result(false, "u", "HELD a")).unwrap()
        );
        assert!(read_result(array.as_bytes(), "u").report.is_some());
        let stream = format!(
            "{{\"type\":\"system\"}}\n{}\n",
            String::from_utf8(result(false, "u", "HELD a")).unwrap()
        );
        assert!(read_result(stream.as_bytes(), "u").report.is_some());
    }

    #[test]
    fn a_report_loses_escape_sequences_and_is_cut() {
        let read = read_result(
            &result(
                false,
                "u",
                "DONE \u{1b}[31mred\u{1b}[0m \u{1b}]0;title\u{7}pr\u{8}",
            ),
            "u",
        );
        let text = read.report.expect("report").text;
        assert!(!text.contains('\u{1b}'), "{text:?}");
        assert_eq!(text, "DONE red pr");
        let long = format!("HELD {}", "x".repeat(500));
        let text = read_result(&result(false, "u", &long), "u")
            .report
            .expect("report")
            .text;
        assert_eq!(text.chars().count(), REPORT_MAX_CHARS);
        let tail = tail_lines("a\n\nb\u{1b}[1m\nc\nd\ne\nf", 5);
        assert_eq!(tail, vec!["b", "c", "d", "e", "f"]);
    }

    #[test]
    fn the_brief_names_the_ticket_both_sessions_and_the_last_line() {
        let text = brief(&BriefFacts {
            repo_path: Path::new("/r/alpha"),
            slug: "p",
            id: "t2",
            kind: "task",
            session: "sess-u",
            driver: "sess-d",
        });
        for needle in [
            "git -C /r/alpha show origin/main:docs/programmes/p/t2.md",
            "sess-u",
            "sess-d",
            "prog/p/t2",
            "\"The ticket protocol\"",
            "for a task ticket",
            "`DONE <PR>` or `HELD <reason>`",
        ] {
            assert!(text.contains(needle), "{needle} not in {text}");
        }
    }

    struct After(Cell<u32>);
    impl Running for After {
        fn try_end(&mut self) -> io::Result<Option<Ended>> {
            let left = self.0.get();
            if left == 0 {
                Ok(Some(Ended { exit: 0 }))
            } else {
                self.0.set(left - 1);
                Ok(None)
            }
        }
    }

    #[test]
    fn waiting_ticks_at_its_interval() {
        let mut ticks = 0;
        let ended = wait(&mut After(Cell::new(3)), Duration::ZERO, &mut |_| {
            ticks += 1
        })
        .expect("ends");
        assert_eq!(ended, Ended { exit: 0 });
        assert!(ticks >= 3, "{ticks}");
        let mut none = 0;
        wait(
            &mut After(Cell::new(2)),
            Duration::from_secs(3600),
            &mut |_| {
                none += 1;
            },
        )
        .expect("ends");
        assert_eq!(none, 0);
    }
}
