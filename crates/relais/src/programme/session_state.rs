//! A session's own state, written by its hooks (fleet-orchestrator t26).
//!
//! The relais plugin appends one JSON line per change to
//! `<relais state>/sessions/<session>.state`: `working`, `idle`, `waiting`
//! (with its kind) or `ended`, each with the session's pid, its process
//! start, cwd and entrypoint. [`marker`] reads the last line; `watch`
//! trusts it before any signal read from outside the process: no timer
//! is involved, and a line whose pid is gone or was reused is no evidence
//! (a session killed with `kill -9` writes no `ended`).

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::watch::is_uuid;

/// How much of a file's end is read to find its last line.
const TAIL_BYTES: u64 = 4096;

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

/// The wait kind a Notification's `notification_type` names.
pub fn wait_kind(notification_type: &str) -> WaitKind {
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
    /// A session id or state that is not in the vocabulary: a usage error.
    Invalid(String),
    /// The file could not be written.
    Io(String),
}

/// What a hook writes: the state, and who the session is.
pub struct HookLine<'a> {
    pub state: &'a str,
    pub kind: Option<&'a str>,
    pub pid: u32,
    pub cwd: Option<&'a str>,
    pub entrypoint: Option<&'a str>,
}

/// Whether `session` and `state` are in the vocabulary: checked before any
/// lookup, so a usage error is never reported as an operational one.
pub fn validate(session: &str, state: &str) -> Result<(), AppendError> {
    if !is_uuid(session) {
        return Err(AppendError::Invalid(format!("not a session id: {session}")));
    }
    if !matches!(state, "working" | "idle" | "waiting" | "ended") {
        return Err(AppendError::Invalid(format!(
            "invalid --state '{state}' (expected working|idle|waiting|ended)"
        )));
    }
    Ok(())
}

// holds-until: 2027-03-01 — files grow by one ~200-byte line per event and are
// not pruned; the tick's ticket (t27) prunes ended sessions' files.
/// Appends one line for `session`. A session id that is not a uuid, or a
/// state not in the vocabulary, is an error and writes nothing.
pub fn append(
    state_dir: &Path,
    session: &str,
    line: &HookLine<'_>,
    now: i64,
) -> Result<(), AppendError> {
    validate(session, line.state)?;
    let path = file(state_dir, session)
        .ok_or_else(|| AppendError::Invalid(format!("not a session id: {session}")))?;
    let value = json!({
        "at": now,
        "state": line.state,
        "kind": line.kind,
        "pid": line.pid,
        "procStart": greenlift_core::procs::start_time(line.pid),
        "cwd": line.cwd,
        "entrypoint": line.entrypoint,
    });
    let io = |e: std::io::Error| AppendError::Io(format!("cannot write {}: {e}", path.display()));
    std::fs::create_dir_all(dir(state_dir)).map_err(io)?;
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(io)?;
    // One write call: lines of two hooks never interleave.
    out.write_all(format!("{value}\n").as_bytes()).map_err(io)
}

/// The last parsed line of `session`'s file, as JSON.
fn last_line(state_dir: &Path, session: &str) -> Option<Value> {
    let mut f = std::fs::File::open(file(state_dir, session)?).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))
        .ok()?;
    // The seek may land inside a multi-byte character: read bytes, and the
    // broken first line (never the last) is dropped by the lossy decoding.
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .and_then(|line| serde_json::from_str(line).ok())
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
    if pid == 0 || !alive(pid) {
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

/// `(pid, cwd, entrypoint)` of the registry file naming `session`, from
/// `<registry dir>/*.json` (only the fields a hook line records).
pub fn registry_identity(
    registry_dir: &Path,
    session: &str,
) -> Option<(u32, Option<String>, Option<String>)> {
    for entry in std::fs::read_dir(registry_dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(value) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        else {
            continue;
        };
        if value.get("sessionId").and_then(Value::as_str) != Some(session) {
            continue;
        }
        let pid = u32::try_from(value.get("pid")?.as_u64()?).ok()?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        return Some((pid, text("cwd"), text("entrypoint")));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "8bb6764f-151b-4253-babc-3bdc164677a0";

    fn me() -> u32 {
        std::process::id()
    }

    fn put(dir: &Path, state: &str, kind: Option<&str>, pid: u32) {
        append(
            dir,
            S,
            &HookLine {
                state,
                kind,
                pid,
                cwd: Some("/w"),
                entrypoint: Some("cli"),
            },
            1,
        )
        .unwrap();
    }

    #[test]
    fn the_last_line_wins_and_each_state_reads_back() {
        let tmp = greenlift_core::test_support::temp_dir("session-state");
        let alive = |_| true;
        assert_eq!(marker(&tmp, S, alive), None, "no file, no marker");
        put(&tmp, "working", None, me());
        assert_eq!(marker(&tmp, S, alive), Some(Marker::Working));
        put(&tmp, "waiting", Some("permission_prompt"), me());
        assert_eq!(
            marker(&tmp, S, alive),
            Some(Marker::Waiting(WaitKind::Permission))
        );
        put(&tmp, "idle", None, me());
        assert_eq!(marker(&tmp, S, alive), Some(Marker::Idle));
        put(&tmp, "ended", None, me());
        assert_eq!(marker(&tmp, S, |_| false), Some(Marker::Ended));
    }

    #[test]
    fn a_gone_pid_is_no_evidence_and_so_is_a_reused_one() {
        let tmp = greenlift_core::test_support::temp_dir("session-state");
        put(&tmp, "working", None, me());
        assert_eq!(marker(&tmp, S, |_| false), None, "kill -9: pid gone");
        // Same pid, another process start.
        let path = file(&tmp, S).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut line: Value = serde_json::from_str(text.trim()).unwrap();
        assert!(line["procStart"].is_string(), "this platform reads a start");
        line["procStart"] = json!("not the start of this process");
        std::fs::write(&path, format!("{line}\n")).unwrap();
        assert_eq!(marker(&tmp, S, |_| true), None);
    }

    #[test]
    fn a_tail_that_starts_inside_a_character_still_reads_the_last_line() {
        let tmp = greenlift_core::test_support::temp_dir("session-state");
        let path = file(&tmp, S).unwrap();
        std::fs::create_dir_all(dir(&tmp)).unwrap();
        let filler = format!("{{\"state\":\"idle\",\"cwd\":\"{}\"}}\n", "é".repeat(3000));
        std::fs::write(&path, filler).unwrap();
        put(&tmp, "working", None, me());
        assert_eq!(marker(&tmp, S, |_| true), Some(Marker::Working));
    }

    #[test]
    fn pid_0_is_never_a_live_session() {
        let tmp = greenlift_core::test_support::temp_dir("session-state");
        put(&tmp, "working", None, 0);
        assert_eq!(marker(&tmp, S, |_| true), None);
    }

    #[test]
    fn the_registry_names_the_pid_cwd_and_entrypoint_of_a_session() {
        let tmp = greenlift_core::test_support::temp_dir("session-state-registry");
        std::fs::write(
            tmp.join("7.json"),
            format!(
                r#"{{"pid":7,"sessionId":"{S}","cwd":"/w","entrypoint":"cli","peerProtocol":1}}"#
            ),
        )
        .unwrap();
        assert_eq!(
            registry_identity(&tmp, S),
            Some((7, Some("/w".into()), Some("cli".into())))
        );
        assert_eq!(registry_identity(&tmp, "other"), None);
    }

    #[test]
    fn an_id_that_is_not_a_uuid_writes_nothing() {
        let tmp = greenlift_core::test_support::temp_dir("session-state");
        let line = HookLine {
            state: "idle",
            kind: None,
            pid: 1,
            cwd: None,
            entrypoint: None,
        };
        assert!(append(&tmp, "../x", &line, 1).is_err());
        assert!(!dir(&tmp).exists());
        assert!(validate(S, "napping").is_err());
        assert!(validate(S, "idle").is_ok());
        let bad = HookLine {
            state: "napping",
            ..line
        };
        assert!(append(&tmp, S, &bad, 1).is_err());
    }

    #[test]
    fn notification_kinds_name_what_the_session_waits_for() {
        assert_eq!(wait_kind("permission_prompt"), WaitKind::Permission);
        assert_eq!(wait_kind("idle_prompt"), WaitKind::Idle);
        assert_eq!(wait_kind("elicitation_dialog"), WaitKind::Question);
        assert_eq!(wait_kind("something_new"), WaitKind::Other);
    }
}
