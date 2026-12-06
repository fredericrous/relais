//! The readers that gather [`super::judge`]'s evidence from the host:
//! Claude Code's session registry, `pgrep` and the transcripts' mtimes.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{is_uuid, Argv, RegistryAnswer};

/// How long one `pgrep` may take before it is killed and read as no
/// answer.
pub const PGREP_BUDGET: Duration = Duration::from_secs(2);

/// The registry format this reader knows.
const SUPPORTED_PEER_PROTOCOL: u64 = 1;

/// One parsed registry file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HostEntry {
    pub(crate) session: String,
    pub(crate) pid: u32,
    /// The directory the session runs in, when the file names one.
    pub(crate) cwd: Option<PathBuf>,
    /// How the session was started (`cli`, `sdk-cli`...), when the file names it.
    pub(crate) entrypoint: Option<String>,
}

/// The registry as read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Registry {
    entries: Vec<HostEntry>,
    /// The directory listed and every `*.json` in it parsed.
    complete: bool,
}

/// `$CLAUDE_CONFIG_DIR/sessions`, else `~/.claude/sessions`: the same
/// config directory `paths::claude_projects_dir` answers from.
pub fn registry_dir() -> Option<PathBuf> {
    use greenlift_core::paths;
    let config = match paths::dir_override(paths::CLAUDE_CONFIG_DIR_ENV) {
        Some(dir) => dir,
        None => paths::home_dir().ok()?.join(".claude"),
    };
    Some(config.join("sessions"))
}

/// Reads every `*.json` file of the registry `dir`. A missing directory is
/// an empty, complete registry (which still decides nothing: see
/// [`Registry::answer`]).
pub fn read_registry(dir: &Path) -> Registry {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Registry {
                entries: Vec::new(),
                complete: true,
            };
        }
        Err(_) => return Registry::default(),
    };
    let mut registry = Registry {
        entries: Vec::new(),
        complete: true,
    };
    for entry in entries {
        let Ok(entry) = entry else {
            registry.complete = false;
            continue;
        };
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        match std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| parse_entry(&text))
        {
            Some(found) => registry.entries.push(found),
            None => registry.complete = false,
        }
    }
    registry
}

fn parse_entry(text: &str) -> Option<HostEntry> {
    let registry_file: serde_json::Value = serde_json::from_str(text).ok()?;
    if registry_file.get("peerProtocol")?.as_u64()? != SUPPORTED_PEER_PROTOCOL {
        return None;
    }
    Some(HostEntry {
        session: registry_file.get("sessionId")?.as_str()?.to_owned(),
        pid: u32::try_from(registry_file.get("pid")?.as_u64()?).ok()?,
        cwd: registry_file
            .get("cwd")
            .and_then(serde_json::Value::as_str)
            .map(PathBuf::from),
        entrypoint: registry_file
            .get("entrypoint")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
    })
}

impl Registry {
    /// The working directory a file naming `session` records, the first
    /// one found.
    pub fn cwd_of(&self, session: &str) -> Option<PathBuf> {
        self.entries
            .iter()
            .filter(|entry| entry.session == session)
            .find_map(|entry| entry.cwd.clone())
    }

    /// The first file naming `session` with this `pid`.
    pub(crate) fn entry_of(&self, session: &str, pid: u32) -> Option<&HostEntry> {
        self.entries
            .iter()
            .find(|entry| entry.session == session && entry.pid == pid)
    }

    /// What the registry says of `session`, `alive` answering for a pid.
    pub fn answer(&self, session: &str, alive: impl Fn(u32) -> bool) -> RegistryAnswer {
        let pids: Vec<u32> = self
            .entries
            .iter()
            .filter(|entry| entry.session == session)
            .map(|entry| entry.pid)
            .collect();
        if let Some(&pid) = pids.iter().find(|&&pid| alive(pid)) {
            return RegistryAnswer::Live(pid);
        }
        match pids.first() {
            Some(&pid) if self.complete => RegistryAnswer::Killed(pid),
            None if self.complete && !self.entries.is_empty() => RegistryAnswer::Nowhere,
            _ => RegistryAnswer::NoAnswer,
        }
    }
}

/// Asks `pgrep -f -- <session>` whether a process has the session id in
/// its arguments, killed past [`PGREP_BUDGET`]. One call per session, in
/// turn: a hung `pgrep` costs the run up to the budget per session. The
/// uuid check is the gate on what becomes a pattern, so it stays here even
/// though [`transcript_at`] repeats it.
pub fn probe_argv(session: &str) -> Argv {
    if !is_uuid(session) {
        return Argv::NotProbed;
    }
    let Ok(mut child) = Command::new("pgrep")
        .args(["-f", "--", session])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Argv::NoAnswer;
    };
    let deadline = Instant::now() + PGREP_BUDGET;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return match status.code() {
                    Some(0) => Argv::Running,
                    Some(1) => Argv::NoMatch,
                    _ => Argv::NoAnswer,
                };
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) | Err(_) => {
                let _ = child.kill(); // past its budget: the answer is "no answer"
                let _ = child.wait(); // reaping only
                return Argv::NoAnswer;
            }
        }
    }
}

/// Unix seconds of the newest write to `session`'s transcripts under
/// `projects`: its main `.jsonl` and its subagents'. `None` when none is
/// found, or the id is not a uuid.
/// A single lookup: it walks the whole tree. A reader of many sessions
/// indexes them once with [`Transcripts`].
pub fn transcript_at(projects: &Path, session: &str) -> Option<i64> {
    if !is_uuid(session) {
        return None;
    }
    transcript_mtime(&greenlift_core::paths::find_transcript(projects, session)?)
}

/// The newest mtime of a main transcript and its `subagents/*.jsonl`.
pub fn transcript_mtime(main: &Path) -> Option<i64> {
    let mut files = greenlift_core::paths::subagent_transcripts(main);
    files.push(main.to_path_buf());
    files
        .iter()
        .filter_map(|path| {
            std::fs::metadata(path)
                .and_then(|meta| meta.modified())
                .ok()
        })
        .filter_map(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .filter_map(|since| i64::try_from(since.as_secs()).ok())
        .max()
}

/// Every main transcript under a `projects` directory, by session id,
/// found in one walk: a tick that reads many sessions walks the tree once
/// instead of once per read (the tree held 7.2 GB in 1,397 directories on
/// 2026-12-03, about 0.4 s a walk under load). The first file found for a
/// session wins, as [`greenlift_core::paths::find_transcript`] picks it.
#[derive(Debug, Clone, Default)]
pub struct Transcripts {
    by_session: std::collections::HashMap<String, PathBuf>,
}

impl Transcripts {
    /// Walks `projects` once. An unreadable directory is skipped, as
    /// `find_transcript` skips it.
    pub fn index(projects: &Path) -> Self {
        let mut by_session = std::collections::HashMap::new();
        let mut stack = vec![projects.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    stack.push(path);
                    continue;
                }
                let Some(session) = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.strip_suffix(".jsonl"))
                    .filter(|stem| is_uuid(stem))
                else {
                    continue;
                };
                by_session.entry(session.to_string()).or_insert(path);
            }
        }
        Self { by_session }
    }

    /// The session's main transcript, when the walk found one.
    pub fn path(&self, session: &str) -> Option<&Path> {
        self.by_session.get(session).map(PathBuf::as_path)
    }
}

/// How much of a transcript's end [`transcript_cwd`] reads.
pub const TRANSCRIPT_TAIL_BYTES: u64 = 1024 * 1024;

/// The `cwd` of the last line that names one in the last
/// [`TRANSCRIPT_TAIL_BYTES`] of `session`'s transcript, read only. `None`
/// for a non-uuid id, no transcript, an unreadable one, or no such line.
/// A single lookup, as [`transcript_at`].
pub fn transcript_cwd(projects: &Path, session: &str) -> Option<PathBuf> {
    if !is_uuid(session) {
        return None;
    }
    transcript_cwd_at(&greenlift_core::paths::find_transcript(projects, session)?)
}

/// [`transcript_cwd`] of a transcript already found.
pub fn transcript_cwd_at(main: &Path) -> Option<PathBuf> {
    tail_cwd(main, TRANSCRIPT_TAIL_BYTES)
}

/// The `cwd` of the last JSON line naming one, in the last `cap` bytes of
/// `path`. The first line of a cut tail is partial and skipped.
fn tail_cwd(path: &Path, cap: u64) -> Option<PathBuf> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(cap);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.lines().collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    lines.iter().rev().find_map(|line| {
        let entry: serde_json::Value = serde_json::from_str(line).ok()?;
        entry
            .get("cwd")?
            .as_str()
            .filter(|cwd| !cwd.is_empty())
            .map(PathBuf::from)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;
    const S: &str = "8bb6764f-151b-4253-babc-3bdc164677a0";

    #[test]
    fn the_registry_answers_only_when_it_read_whole_and_held_a_file() {
        let entry = |session: &str, pid| HostEntry {
            session: session.into(),
            pid,
            cwd: None,
            entrypoint: None,
        };
        let registry = Registry {
            entries: vec![entry(S, 10), entry(S, 11), entry("other", 12)],
            complete: true,
        };
        assert_eq!(
            registry.answer(S, |pid| pid == 11),
            RegistryAnswer::Live(11)
        );
        assert_eq!(registry.answer(S, |_| false), RegistryAnswer::Killed(10));
        assert_eq!(registry.answer("x", |_| false), RegistryAnswer::Nowhere);
        let partial = Registry {
            complete: false,
            ..registry.clone()
        };
        assert_eq!(partial.answer(S, |pid| pid == 10), RegistryAnswer::Live(10));
        assert_eq!(partial.answer(S, |_| false), RegistryAnswer::NoAnswer);
        assert_eq!(partial.answer("x", |_| false), RegistryAnswer::NoAnswer);
        let empty = Registry {
            entries: Vec::new(),
            complete: true,
        };
        assert_eq!(empty.answer(S, |_| false), RegistryAnswer::NoAnswer);
    }

    #[test]
    fn the_registry_reads_json_files_of_protocol_1_and_never_a_key_file() {
        let dir = greenlift_core::test_support::temp_dir("watch-registry");
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        write(
            "10.json",
            &format!(r#"{{"pid":10,"sessionId":"{S}","peerProtocol":1,"cwd":"/w"}}"#),
        );
        // A key file that would not parse: reading it would make the registry incomplete.
        write("10.abcdef.key", "not json");
        let registry = read_registry(&dir);
        assert_eq!(
            registry,
            Registry {
                entries: vec![HostEntry {
                    session: S.into(),
                    pid: 10,
                    cwd: Some(PathBuf::from("/w")),
                    entrypoint: None,
                }],
                complete: true
            }
        );
        write("11.json", r#"{"pid":11,"sessionId":"x","peerProtocol":2}"#);
        let newer = read_registry(&dir);
        assert!(!newer.complete, "a protocol-2 file is no evidence");
        assert_eq!(newer.entries.len(), 1);
        assert!(read_registry(&dir.join("missing")).complete);
        assert_eq!(registry.cwd_of(S), Some(PathBuf::from("/w")));
        assert_eq!(registry.cwd_of("x"), None);
    }

    #[test]
    fn the_transcript_cwd_is_the_last_line_naming_one_in_the_tail() {
        let projects = greenlift_core::test_support::temp_dir("watch-cwd");
        let slug = projects.join("-r");
        std::fs::create_dir_all(&slug).unwrap();
        let main = slug.join(format!("{S}.jsonl"));
        let lines = [
            r#"{"cwd":"/first"}"#,
            r#"{"cwd":"/last","type":"user"}"#,
            r#"{"type":"summary"}"#,
            "not json",
        ];
        std::fs::write(&main, lines.join("\n")).unwrap();
        assert_eq!(transcript_cwd(&projects, S), Some(PathBuf::from("/last")));
        assert_eq!(transcript_cwd(&projects, "s1"), None);
        // A cut tail skips its partial first line and reads no further back.
        let cut = u64::try_from(lines[1..].join("\n").len()).unwrap();
        assert_eq!(tail_cwd(&main, cut), None);
        assert_eq!(tail_cwd(&main, cut + 1), Some(PathBuf::from("/last")));
        assert_eq!(tail_cwd(&slug.join("missing.jsonl"), cut), None);
    }

    #[test]
    fn only_a_canonical_uuid_is_probed() {
        assert!(is_uuid(S));
        assert!(!is_uuid("s1"));
        assert!(!is_uuid("8bb6764f-151b-4253-babc-3bdc164677a"));
        assert!(!is_uuid("8bb6764f-151b-4253-babc-3bdc164677a0/.."));
        assert!(!is_uuid(".*"));
        assert_eq!(probe_argv("s1"), Argv::NotProbed);
        assert_eq!(probe_argv(".*"), Argv::NotProbed);
        assert_eq!(transcript_at(Path::new("/"), "s1"), None);
    }

    #[test]
    fn the_transcript_age_counts_the_subagents() {
        let projects = greenlift_core::test_support::temp_dir("watch-transcript");
        let slug = projects.join("-r");
        std::fs::create_dir_all(slug.join(S).join("subagents")).unwrap();
        let main = slug.join(format!("{S}.jsonl"));
        let agent = slug.join(S).join("subagents").join("agent-a1.jsonl");
        std::fs::write(&main, "{}").unwrap();
        std::fs::write(&agent, "{}").unwrap();
        let at = |secs: i64| {
            std::time::UNIX_EPOCH + Duration::from_secs(u64::try_from(secs).expect("positive"))
        };
        let set = |path: &Path, secs| {
            std::fs::File::options()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(at(secs)))
                .unwrap();
        };
        set(&main, NOW - 3600);
        set(&agent, NOW - 60);
        assert_eq!(transcript_at(&projects, S), Some(NOW - 60));
        let index = Transcripts::index(&projects);
        assert_eq!(index.path(S), Some(main.as_path()));
        assert_eq!(
            index.path("agent-a1"),
            None,
            "a subagent file is not a session"
        );
        assert_eq!(transcript_mtime(&main), Some(NOW - 60));
    }
}
