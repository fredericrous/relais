//! A session's own state, written by its hooks (fleet-orchestrator t26).
//!
//! The greenlift plugin appends one JSON line per change to
//! `<greenlift state>/sessions/<session>.state`: `working`, `idle`, `waiting`
//! (with its kind) or `ended`, each with the session's pid, its process
//! start, cwd and entrypoint, and whether that process had a controlling
//! terminal (`tty`, fleet-orchestrator t31). [`marker`] reads the last line; `watch`
//! trusts it before any signal read from outside the process: no timer
//! is involved, and a line whose pid is gone or was reused is no evidence
//! (a session killed with `kill -9` writes no `ended`).

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::host::{is_uuid, read_registry, RegistryAnswer};

/// How much of a file's end is read to find its last line.
const TAIL_BYTES: u64 = 4096;

/// The most of a working directory a line records: with the other fields a
/// line stays well under [`TAIL_BYTES`], so the tail always holds it whole.
const CWD_BYTES: usize = 1000;

/// The most of a session name a line records: a line stays well under
/// [`TAIL_BYTES`] with it.
const NAME_BYTES: usize = 500;

/// The most of a wait kind a line records.
const KIND_BYTES: usize = 200;

/// What a session's last line says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    Working,
    Idle,
    /// Waiting on the person, and for what.
    Waiting(WaitKind),
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitKind {
    /// A permission prompt.
    Permission,
    /// An idle prompt: the session asked for input and nobody typed.
    Idle,
    /// An `AskUserQuestion`.
    Question,
    /// A notification of a kind not listed here.
    Other,
}

impl Marker {
    /// `working`, `idle`, `waiting: permission`, `ended`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Idle => "idle",
            Self::Waiting(WaitKind::Permission) => "waiting: permission",
            Self::Waiting(WaitKind::Idle) => "waiting: idle",
            Self::Waiting(WaitKind::Question) => "waiting: question",
            Self::Waiting(WaitKind::Other) => "waiting: other",
            Self::Ended => "ended",
        }
    }
}

/// The states a hook reports: the vocabulary of `--state`. The command line
/// parses it through a mirror enum in the CLI layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Working,
    Idle,
    Waiting,
    Ended,
}

impl State {
    /// The word written in a line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Idle => "idle",
            Self::Waiting => "waiting",
            Self::Ended => "ended",
        }
    }
}

/// The wait kind a Notification's `notification_type` names.
fn wait_kind(notification_type: &str) -> WaitKind {
    match notification_type {
        "permission_prompt" => WaitKind::Permission,
        "idle_prompt" => WaitKind::Idle,
        "question" | "elicitation_dialog" => WaitKind::Question,
        _ => WaitKind::Other,
    }
}

/// `<state dir>/sessions`.
pub fn dir(state_dir: &Path) -> PathBuf {
    state_dir.join("sessions")
}

fn file(state_dir: &Path, session: &str) -> Option<PathBuf> {
    is_uuid(session).then(|| dir(state_dir).join(format!("{session}.state")))
}

/// Why a line was not written.
#[derive(Debug)]
pub enum AppendError {
    /// A session id that is not a uuid: a usage error.
    Invalid(String),
    /// The file could not be written.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl std::fmt::Display for AppendError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(reason) => write!(out, "{reason}"),
            Self::Io { path, source } => write!(out, "cannot write {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for AppendError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Invalid(_) => None,
            Self::Io { source, .. } => Some(source),
        }
    }
}

/// What a hook writes: the state, and who the session is.
pub struct HookLine<'a> {
    pub state: State,
    pub kind: Option<&'a str>,
    /// The session's process, `None` when no registry file names a live one
    /// (an `ended` line needs none).
    pub pid: Option<u32>,
    pub cwd: Option<&'a str>,
    pub entrypoint: Option<&'a str>,
    /// Whether the process had a controlling terminal when the line was
    /// written; `None` when it was not asked (an entrypoint `cli`, already
    /// attached) or could not be read. Only a live process shows it, so the
    /// line keeps it for the tick to read once the process is gone.
    pub tty: Option<bool>,
    /// The session's name, and when it was set (unix milliseconds), as the
    /// registry names them while the session lives. An `ended` line takes
    /// both from the previous line when no registry entry was read, so the
    /// name outlives the registry file.
    pub name: Option<&'a str>,
    pub name_since: Option<i64>,
}

/// Whether `session` is a session id, checked before any lookup so a usage
/// error is never reported as an operational one.
pub fn validate_session(session: &str) -> Result<(), AppendError> {
    if is_uuid(session) {
        Ok(())
    } else {
        Err(AppendError::Invalid(format!("not a session id: {session}")))
    }
}

/// `text` cut to at most `max` bytes, at a character boundary.
fn truncated(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

// holds-until: 2027-03-01 — files grow by one ~200-byte line per event and are
// not pruned; the tick's ticket (t27) prunes ended sessions' files.
/// Appends one line for `session`, in a directory and file only the user
/// can read. A session id that is not a uuid is an error and writes nothing.
pub fn append(
    state_dir: &Path,
    session: &str,
    line: &HookLine<'_>,
    now: i64,
) -> Result<(), AppendError> {
    validate_session(session)?;
    let path = file(state_dir, session)
        .ok_or_else(|| AppendError::Invalid(format!("not a session id: {session}")))?;
    let proc_start = line.pid.and_then(greenlift_core::procs::start_time);
    let previous = last_record(state_dir, session);
    let tty = sticky_tty(previous.as_ref(), line.pid, proc_start.as_deref(), line.tty);
    // A live registry entry decides the name (a rename, or none); only
    // when none was read does the previous line's name carry over, the two
    // fields together.
    let (name, name_since) = if line.pid.is_some() {
        (line.name.map(str::to_owned), line.name_since)
    } else {
        previous
            .as_ref()
            .map_or((None, None), |last| (last.name.clone(), last.name_since))
    };
    let record = json!({
        "at": now,
        "state": line.state.as_str(),
        "kind": line.kind.map(|kind| truncated(kind, KIND_BYTES)),
        "pid": line.pid,
        "procStart": proc_start,
        "cwd": line.cwd.map(|cwd| truncated(cwd, CWD_BYTES)),
        "entrypoint": line.entrypoint,
        "tty": tty,
        "name": name.as_deref().map(|name| truncated(name, NAME_BYTES)),
        "nameSince": name_since,
    });
    let io_error = |source: std::io::Error| AppendError::Io {
        path: path.clone(),
        source,
    };
    create_private_dir(&dir(state_dir)).map_err(io_error)?;
    let mut out = private_append_options().open(&path).map_err(io_error)?;
    // One write call: lines of two hooks never interleave.
    out.write_all(format!("{record}\n").as_bytes())
        .map_err(io_error)
}

/// The `tty` a new line records: a `true` the previous line recorded for the
/// same process (pid and start) is kept whatever the probe says now, since a
/// terminal closing under a live `claude` leaves it the person's session;
/// otherwise the probe's answer. A process that exited during the hook (its
/// start no longer reads and the probe got no answer) with the previous
/// line's pid counts as the same: its death must not erase the evidence the
/// tick reads next. A pid reused in that instant would inherit the `true`,
/// which only leaves a session to the person.
// holds-until: 2027-06-01 — or two hooks of one session seen concurrent: the previous line
// is read, then the new one appended, with no lock between them; two hooks of
// one process racing at the instant its terminal closes can lose a `true` and
// fall back to the entrypoint rule. A per-session lock around the read and the
// append ends it, if lost `true`s show up in the state files.
fn sticky_tty(
    previous: Option<&Record>,
    pid: Option<u32>,
    proc_start: Option<&str>,
    probe: Option<bool>,
) -> Option<bool> {
    let same_process = previous.is_some_and(|previous| {
        pid.is_some()
            && previous.pid == pid
            && match proc_start {
                Some(start) => previous.proc_start.as_deref() == Some(start),
                None => probe.is_none(),
            }
    });
    if same_process && previous.and_then(|previous| previous.tty) == Some(true) {
        Some(true)
    } else {
        probe
    }
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

fn private_append_options() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// The last parsed line of `session`'s file, as JSON.
pub fn last_line(state_dir: &Path, session: &str) -> Option<Value> {
    let mut state_file = std::fs::File::open(file(state_dir, session)?).ok()?;
    let len = state_file.metadata().ok()?.len();
    state_file
        .seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))
        .ok()?;
    // The seek may land inside a multi-byte character: read bytes, and the
    // broken first line (never the last) is dropped by the lossy decoding.
    let mut bytes = Vec::new();
    state_file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .and_then(|line| serde_json::from_str(line).ok())
}

/// A session's last line as written, before any check of its process:
/// the tick's root reader (fleet-orchestrator t21) judges a dead pid itself,
/// where [`marker`] reads it as no evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub at: i64,
    pub state: String,
    pub kind: Option<String>,
    pub pid: Option<u32>,
    pub proc_start: Option<String>,
    pub cwd: Option<String>,
    pub entrypoint: Option<String>,
    /// What the line recorded of the process's terminal; `None` for a line
    /// written before t31, or with no answer.
    pub tty: Option<bool>,
    /// The session's name and when it was set (unix milliseconds); `None`
    /// for a line written before t54, or for an unnamed session.
    /// `name_since` is meaningful only when `name` is set. A reader other
    /// than this module (greenbelay) reads both through `greenlift find-session
    /// --json`, not from the file.
    pub name: Option<String>,
    pub name_since: Option<i64>,
}

impl Record {
    /// Whether the line says the session ended.
    pub fn is_ended(&self) -> bool {
        self.marker() == Some(Marker::Ended)
    }

    /// The marker the line's state names, whatever its process: `None` for
    /// a state this build does not know.
    pub fn marker(&self) -> Option<Marker> {
        match self.state.as_str() {
            "working" => Some(Marker::Working),
            "idle" => Some(Marker::Idle),
            "waiting" => Some(Marker::Waiting(wait_kind(
                self.kind.as_deref().unwrap_or(""),
            ))),
            "ended" => Some(Marker::Ended),
            _ => None,
        }
    }
}

/// The last line of `session`'s file, raw; `None` when there is none or it
/// does not read.
pub fn last_record(state_dir: &Path, session: &str) -> Option<Record> {
    let line = last_line(state_dir, session)?;
    let text = |key: &str| line.get(key).and_then(Value::as_str).map(str::to_owned);
    Some(Record {
        at: line.get("at")?.as_i64()?,
        state: line.get("state")?.as_str()?.to_owned(),
        kind: text("kind"),
        pid: line
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok()),
        proc_start: text("procStart"),
        cwd: text("cwd"),
        entrypoint: text("entrypoint"),
        tty: line.get("tty").and_then(Value::as_bool),
        name: text("name"),
        name_since: line.get("nameSince").and_then(Value::as_i64),
    })
}

/// A session that carries a name, as its state file's last line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub session: String,
    pub record: Record,
}

// holds-until: 2027-03-01 — the scan opens every state file and the files are not
// pruned; the tick's ticket (t27) prunes ended sessions' files. Past a few
// thousand files, a name index is the next step.
/// Every session whose last line names `name`: a session not ended first,
/// then the newest `at`, then the later `nameSince`, then the higher session
/// id, so the order is the same on every run. A file that is not a session's,
/// cannot be read or has no complete last line is skipped. The scan reads one
/// short tail per file and the files are not pruned, so its cost grows with
/// the sessions ever run.
pub fn find_by_name(state_dir: &Path, name: &str) -> Vec<Named> {
    let Ok(entries) = std::fs::read_dir(dir(state_dir)) else {
        return Vec::new();
    };
    // A name is stored cut at `NAME_BYTES`: the query is cut the same way.
    let name = truncated(name, NAME_BYTES);
    let mut found: Vec<Named> = entries
        .flatten()
        .filter_map(|entry| {
            let file_name = entry.file_name();
            let session = file_name
                .to_str()?
                .strip_suffix(".state")
                .filter(|stem| is_uuid(stem))?
                .to_owned();
            let record = last_record(state_dir, &session)?;
            (record.name.as_deref() == Some(name)).then_some(Named { session, record })
        })
        .collect();
    found.sort_by(|a, b| {
        a.record
            .is_ended()
            .cmp(&b.record.is_ended())
            .then(b.record.at.cmp(&a.record.at))
            .then(b.record.name_since.cmp(&a.record.name_since))
            .then(b.session.cmp(&a.session))
    });
    found
}

/// The sessions with a state file in `state_dir` written at or after
/// `since` (unix seconds), by their file's mtime.
pub fn sessions_since(state_dir: &Path, since: i64) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir(state_dir)) else {
        return Vec::new();
    };
    let mut found: Vec<String> = entries
        .flatten()
        .filter(|entry| {
            entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|age| i64::try_from(age.as_secs()).ok())
                .is_some_and(|at| at >= since)
        })
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()?
                .strip_suffix(".state")
                .filter(|stem| is_uuid(stem))
                .map(str::to_owned)
        })
        .collect();
    found.sort();
    found
}

/// What the last line says of `session`, or `None` when there is none, it
/// does not read, or its process is gone or was replaced by another that
/// reused the pid (an `ended` line needs no process).
pub fn marker(state_dir: &Path, session: &str, alive: impl Fn(u32) -> bool) -> Option<Marker> {
    let line = last_line(state_dir, session)?;
    let state = line.get("state")?.as_str()?;
    if state == "ended" {
        return Some(Marker::Ended);
    }
    let pid = u32::try_from(line.get("pid")?.as_u64()?).ok()?;
    if !alive(pid) {
        return None;
    }
    if let (Some(written), Some(now)) = (
        line.get("procStart").and_then(Value::as_str),
        greenlift_core::procs::start_time(pid),
    ) {
        if written != now {
            return None;
        }
    }
    match state {
        "working" => Some(Marker::Working),
        "idle" => Some(Marker::Idle),
        "waiting" => Some(Marker::Waiting(wait_kind(
            line.get("kind").and_then(Value::as_str).unwrap_or(""),
        ))),
        _ => None,
    }
}

/// Whether `pid` has a controlling terminal, by `ps -o tty=`: `??` or `-`
/// is none; a `ps` that fails is no answer.
pub fn has_tty(pid: u32) -> Option<bool> {
    let out = std::process::Command::new("ps")
        .args(["-o", "tty=", "-p", &pid.to_string()])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    Some(tty_named(&String::from_utf8_lossy(&out.stdout)))
}

/// Whether `ps -o tty=` output names a terminal: macOS prints `??`, Linux
/// `?`, some systems `-` for none.
fn tty_named(ps_output: &str) -> bool {
    let tty = ps_output.trim();
    !(tty.is_empty() || matches!(tty, "?" | "??" | "-"))
}

/// Who a session is, as Claude Code's registry names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryIdentity {
    pub pid: u32,
    pub cwd: Option<String>,
    pub entrypoint: Option<String>,
    pub name: Option<String>,
    pub name_since: Option<i64>,
}

/// The identity of the live process the registry in `registry_dir` names for
/// `session`; `None` when it names none (or only gone ones). Read by
/// [`super::host::read_registry`], so a file of a `peerProtocol` this build
/// does not know is no evidence here either.
pub fn registry_identity(
    registry_dir: &Path,
    session: &str,
    alive: impl Fn(u32) -> bool,
) -> Option<RegistryIdentity> {
    let registry = read_registry(registry_dir);
    let RegistryAnswer::Live(pid) = registry.answer(session, alive) else {
        return None;
    };
    let entry = registry.entry_of(session, pid)?;
    Some(RegistryIdentity {
        pid,
        cwd: entry
            .cwd
            .as_ref()
            .map(|cwd| cwd.to_string_lossy().into_owned()),
        entrypoint: entry.entrypoint.clone(),
        name: entry.name.clone(),
        name_since: entry.name_since,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = "8bb6764f-151b-4253-babc-3bdc164677a0";

    fn own_pid() -> u32 {
        std::process::id()
    }

    fn put(state_dir: &Path, state: State, kind: Option<&str>, pid: Option<u32>) {
        append(
            state_dir,
            SESSION,
            &HookLine {
                state,
                kind,
                pid,
                cwd: Some("/w"),
                entrypoint: Some("cli"),
                tty: None,
                name: None,
                name_since: None,
            },
            1,
        )
        .unwrap();
    }

    fn put_tty(state_dir: &Path, pid: Option<u32>, tty: Option<bool>) {
        append(
            state_dir,
            SESSION,
            &HookLine {
                state: State::Working,
                kind: None,
                pid,
                cwd: Some("/w"),
                entrypoint: Some("sdk-cli"),
                tty,
                name: None,
                name_since: None,
            },
            1,
        )
        .unwrap();
    }

    #[test]
    fn the_tty_is_recorded_and_read_back_and_an_old_or_odd_line_reads_none() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        put_tty(&state_dir, Some(own_pid()), Some(false));
        assert_eq!(last_record(&state_dir, SESSION).unwrap().tty, Some(false));
        let path = file(&state_dir, SESSION).unwrap();
        for (odd, label) in [
            (json!(null), "null"),
            (json!("yes"), "a string"),
            (json!(1), "a number"),
        ] {
            let mut line: Value = serde_json::from_str(
                std::fs::read_to_string(&path)
                    .unwrap()
                    .lines()
                    .last()
                    .unwrap(),
            )
            .unwrap();
            line["tty"] = odd;
            std::fs::write(&path, format!("{line}\n")).unwrap();
            assert_eq!(
                last_record(&state_dir, SESSION).unwrap().tty,
                None,
                "{label}"
            );
        }
        let mut line: Value =
            serde_json::from_str(std::fs::read_to_string(&path).unwrap().trim()).unwrap();
        line.as_object_mut().unwrap().remove("tty");
        std::fs::write(&path, format!("{line}\n")).unwrap();
        assert_eq!(
            last_record(&state_dir, SESSION).unwrap().tty,
            None,
            "a line written before t31"
        );
    }

    #[test]
    fn a_recorded_tty_sticks_for_the_same_process_only() {
        let record = |pid: u32, start: &str, tty: Option<bool>| Record {
            at: 1,
            state: "working".into(),
            kind: None,
            pid: Some(pid),
            proc_start: Some(start.into()),
            cwd: None,
            entrypoint: Some("sdk-cli".into()),
            tty,
            name: None,
            name_since: None,
        };
        let had = record(7, "1.0", Some(true));
        assert_eq!(
            sticky_tty(Some(&had), Some(7), Some("1.0"), Some(false)),
            Some(true)
        );
        assert_eq!(
            sticky_tty(Some(&had), Some(7), Some("1.0"), None),
            Some(true)
        );
        assert_eq!(
            sticky_tty(Some(&had), Some(8), Some("1.0"), Some(false)),
            Some(false),
            "another pid"
        );
        assert_eq!(
            sticky_tty(Some(&had), Some(7), Some("2.0"), Some(false)),
            Some(false),
            "a reused pid"
        );
        assert_eq!(
            sticky_tty(Some(&had), Some(7), None, None),
            Some(true),
            "the process exited mid-hook: its start no longer reads"
        );
        assert_eq!(
            sticky_tty(Some(&had), Some(7), None, Some(false)),
            Some(false),
            "no start but a probe answered: not known to be the same process"
        );
        assert_eq!(
            sticky_tty(Some(&had), None, None, None),
            None,
            "an ended line"
        );
        let had_not = record(7, "1.0", Some(false));
        assert_eq!(
            sticky_tty(Some(&had_not), Some(7), Some("1.0"), Some(true)),
            Some(true)
        );
        assert_eq!(
            sticky_tty(None, Some(7), Some("1.0"), Some(false)),
            Some(false)
        );
    }

    #[test]
    fn append_keeps_a_true_of_the_same_process_over_a_later_probe() {
        if greenlift_core::procs::start_time(own_pid()).is_none() {
            return; // no start-time reader here: the same process cannot be told
        }
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        put_tty(&state_dir, Some(own_pid()), Some(true));
        put_tty(&state_dir, Some(own_pid()), Some(false));
        assert_eq!(last_record(&state_dir, SESSION).unwrap().tty, Some(true));
        put_tty(&state_dir, None, None);
        assert_eq!(last_record(&state_dir, SESSION).unwrap().tty, None);
    }

    #[test]
    fn ps_names_a_terminal_unless_it_prints_a_none_marker() {
        for (output, named) in [
            ("ttys003\n", true),
            ("pts/0", true),
            ("  ttys012  ", true),
            ("??", false),
            ("?\n", false),
            ("-", false),
            ("", false),
            ("\n", false),
        ] {
            assert_eq!(tty_named(output), named, "{output:?}");
        }
    }

    #[test]
    fn the_last_line_wins_and_each_state_reads_back() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        let alive = |_| true;
        assert_eq!(
            marker(&state_dir, SESSION, alive),
            None,
            "no file, no marker"
        );
        put(&state_dir, State::Working, None, Some(own_pid()));
        assert_eq!(marker(&state_dir, SESSION, alive), Some(Marker::Working));
        put(
            &state_dir,
            State::Waiting,
            Some("permission_prompt"),
            Some(own_pid()),
        );
        assert_eq!(
            marker(&state_dir, SESSION, alive),
            Some(Marker::Waiting(WaitKind::Permission))
        );
        put(&state_dir, State::Idle, None, Some(own_pid()));
        assert_eq!(marker(&state_dir, SESSION, alive), Some(Marker::Idle));
        put(&state_dir, State::Ended, None, None);
        assert_eq!(marker(&state_dir, SESSION, |_| false), Some(Marker::Ended));
    }

    #[test]
    fn a_gone_pid_is_no_evidence_and_so_is_a_reused_one() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        put(&state_dir, State::Working, None, Some(own_pid()));
        assert_eq!(
            marker(&state_dir, SESSION, |_| false),
            None,
            "kill -9: pid gone"
        );
        if cfg!(windows) {
            return; // no start-time reader on Windows: only the pid check applies
        }
        // Same pid, another process start.
        let path = file(&state_dir, SESSION).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut line: Value = serde_json::from_str(text.trim()).unwrap();
        assert!(line["procStart"].is_string(), "this platform reads a start");
        line["procStart"] = json!("not the start of this process");
        std::fs::write(&path, format!("{line}\n")).unwrap();
        assert_eq!(marker(&state_dir, SESSION, |_| true), None);
    }

    #[test]
    fn a_line_without_a_pid_is_no_evidence_of_a_running_session() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        put(&state_dir, State::Working, None, None);
        assert_eq!(marker(&state_dir, SESSION, |_| true), None);
        let text = std::fs::read_to_string(file(&state_dir, SESSION).unwrap()).unwrap();
        let line: Value = serde_json::from_str(text.trim()).unwrap();
        assert!(line["pid"].is_null());
    }

    #[test]
    fn a_tail_that_starts_inside_a_character_still_reads_the_last_line() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        let path = file(&state_dir, SESSION).unwrap();
        std::fs::create_dir_all(dir(&state_dir)).unwrap();
        let filler = format!("{{\"state\":\"idle\",\"cwd\":\"{}\"}}\n", "é".repeat(3000));
        std::fs::write(&path, filler).unwrap();
        put(&state_dir, State::Working, None, Some(own_pid()));
        assert_eq!(marker(&state_dir, SESSION, |_| true), Some(Marker::Working));
    }

    #[test]
    fn a_long_cwd_is_cut_at_a_character_boundary_and_the_line_stays_in_the_tail() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        let long_cwd = "é".repeat(3000);
        append(
            &state_dir,
            SESSION,
            &HookLine {
                state: State::Working,
                kind: None,
                pid: Some(own_pid()),
                cwd: Some(&long_cwd),
                entrypoint: Some("cli"),
                tty: None,
                name: None,
                name_since: None,
            },
            1,
        )
        .unwrap();
        let text = std::fs::read_to_string(file(&state_dir, SESSION).unwrap()).unwrap();
        assert!(text.len() < 1500, "{} bytes", text.len());
        let line: Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(line["cwd"].as_str().unwrap().len(), CWD_BYTES);
        assert_eq!(marker(&state_dir, SESSION, |_| true), Some(Marker::Working));
    }

    #[cfg(unix)]
    #[test]
    fn the_directory_and_file_are_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        put(&state_dir, State::Idle, None, Some(own_pid()));
        let mode_of = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode_of(&dir(&state_dir)), 0o700);
        assert_eq!(mode_of(&file(&state_dir, SESSION).unwrap()), 0o600);
    }

    #[test]
    fn the_registry_names_the_live_pid_cwd_and_entrypoint_of_a_session() {
        let registry_dir = greenlift_core::test_support::temp_dir("session-state-registry");
        std::fs::write(
            registry_dir.join("7.json"),
            format!(
                r#"{{"pid":7,"sessionId":"{SESSION}","cwd":"/w","entrypoint":"cli","peerProtocol":1}}"#
            ),
        )
        .unwrap();
        assert_eq!(
            registry_identity(&registry_dir, SESSION, |pid| pid == 7),
            Some(RegistryIdentity {
                pid: 7,
                cwd: Some("/w".into()),
                entrypoint: Some("cli".into()),
                name: None,
                name_since: None,
            })
        );
        assert_eq!(
            registry_identity(&registry_dir, SESSION, |_| false),
            None,
            "a gone pid names no session"
        );
        assert_eq!(registry_identity(&registry_dir, "other", |_| true), None);
        std::fs::write(
            registry_dir.join("8.json"),
            format!(r#"{{"pid":8,"sessionId":"{SESSION}","peerProtocol":2}}"#),
        )
        .unwrap();
        assert_eq!(
            registry_identity(&registry_dir, SESSION, |pid| pid == 8),
            None,
            "an unknown peerProtocol is no evidence"
        );
    }

    #[test]
    fn an_id_that_is_not_a_uuid_writes_nothing() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        let line = HookLine {
            state: State::Idle,
            kind: None,
            pid: Some(1),
            cwd: None,
            entrypoint: None,
            tty: None,
            name: None,
            name_since: None,
        };
        assert!(append(&state_dir, "../x", &line, 1).is_err());
        assert!(!dir(&state_dir).exists());
        assert!(validate_session(SESSION).is_ok());
        assert!(validate_session("../x").is_err());
    }

    #[test]
    fn notification_kinds_name_what_the_session_waits_for() {
        assert_eq!(wait_kind("permission_prompt"), WaitKind::Permission);
        assert_eq!(wait_kind("idle_prompt"), WaitKind::Idle);
        assert_eq!(wait_kind("elicitation_dialog"), WaitKind::Question);
        assert_eq!(wait_kind("something_new"), WaitKind::Other);
    }

    const OTHER: &str = "11111111-2222-4333-8444-555555555555";

    /// A `nameSince` that orders the two sessions opposite to their ids.
    fn since_of(session: &str) -> i64 {
        100 - i64::from(session.as_bytes()[0])
    }

    fn put_named(
        state_dir: &Path,
        session: &str,
        state: State,
        pid: Option<u32>,
        name: Option<&str>,
        at: i64,
    ) {
        append(
            state_dir,
            session,
            &HookLine {
                state,
                kind: None,
                pid,
                cwd: Some("/w"),
                entrypoint: Some("cli"),
                tty: None,
                name,
                name_since: name.map(|_| since_of(session)),
            },
            at,
        )
        .unwrap();
    }

    #[test]
    fn an_ended_line_keeps_the_name_the_registry_file_no_longer_gives() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        let pid = Some(own_pid());
        put_named(
            &state_dir,
            SESSION,
            State::Working,
            pid,
            Some("follow-ups/held"),
            1,
        );
        put_named(&state_dir, SESSION, State::Ended, None, None, 2);
        let last = last_record(&state_dir, SESSION).unwrap();
        assert_eq!(last.state, "ended");
        assert_eq!(last.name.as_deref(), Some("follow-ups/held"));
        assert_eq!(last.name_since, Some(since_of(SESSION)));
        // A rename shows in the next line; a registry entry with no name stays unnamed.
        put_named(&state_dir, SESSION, State::Idle, pid, Some("renamed"), 3);
        let renamed = last_record(&state_dir, SESSION).unwrap();
        assert_eq!(renamed.name.as_deref(), Some("renamed"));
        put_named(&state_dir, SESSION, State::Idle, pid, None, 4);
        assert_eq!(last_record(&state_dir, SESSION).unwrap().name, None);
        // No previous line: an ended line writes no name.
        put_named(&state_dir, OTHER, State::Ended, None, None, 5);
        assert_eq!(last_record(&state_dir, OTHER).unwrap().name, None);
    }

    #[test]
    fn a_long_name_is_cut_and_the_line_stays_in_the_tail_and_is_still_found() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        let long = "é".repeat(2000);
        put_named(
            &state_dir,
            SESSION,
            State::Working,
            Some(own_pid()),
            Some(&long),
            1,
        );
        let text = std::fs::read_to_string(file(&state_dir, SESSION).unwrap()).unwrap();
        assert!(text.len() < 2000, "{} bytes", text.len());
        let stored = last_record(&state_dir, SESSION).unwrap().name.unwrap();
        assert_eq!(stored.len(), NAME_BYTES);
        assert_eq!(find_by_name(&state_dir, &long).len(), 1);
    }

    #[test]
    fn find_by_name_puts_a_live_session_first_and_breaks_ties_stably() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        let pid = Some(own_pid());
        put_named(&state_dir, SESSION, State::Working, pid, Some("a/b"), 1);
        put_named(&state_dir, SESSION, State::Ended, None, None, 9);
        put_named(&state_dir, OTHER, State::Working, pid, Some("a/b"), 2);
        let found = find_by_name(&state_dir, "a/b");
        let order: Vec<&str> = found.iter().map(|named| named.session.as_str()).collect();
        assert_eq!(
            order,
            [OTHER, SESSION],
            "a live session precedes an ended, newer one"
        );
        assert_eq!(found[1].record.at, 9);
        // Two ended sessions in the same second: the later `nameSince` first.
        put_named(&state_dir, OTHER, State::Ended, None, None, 9);
        let order: Vec<String> = find_by_name(&state_dir, "a/b")
            .into_iter()
            .map(|named| named.session)
            .collect();
        // The ids would put SESSION first: the later `nameSince` of OTHER wins.
        assert_eq!(order, [OTHER.to_owned(), SESSION.to_owned()]);
        assert!(find_by_name(&state_dir, "nope").is_empty());
    }

    #[test]
    fn find_by_name_skips_a_non_session_file_and_a_truncated_last_line() {
        let state_dir = greenlift_core::test_support::temp_dir("session-state");
        put_named(
            &state_dir,
            SESSION,
            State::Working,
            Some(own_pid()),
            Some("x"),
            1,
        );
        std::fs::write(
            dir(&state_dir).join("not-a-session.state"),
            "{\"name\":\"x\"}\n",
        )
        .unwrap();
        std::fs::write(
            file(&state_dir, OTHER).unwrap(),
            "{\"at\":3,\"state\":\"work",
        )
        .unwrap();
        let found = find_by_name(&state_dir, "x");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].session, SESSION);
    }
}
