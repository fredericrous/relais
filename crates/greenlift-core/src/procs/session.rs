//! Claude Code's session registry and the `pgrep` probe of a session id: the
//! one reading of "is this session alive" for greenlift (follow-ups f65). The
//! registry is `~/.claude/sessions/<pid>.json`, one file per session, gated on
//! `peerProtocol = 1`; the probe asks `pgrep -f` for the id in a process's
//! arguments. greenbelay reads the same files for its own question (which
//! session owns a worktree) and shares no code with this.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long one `pgrep` may take before it is killed and read as no
/// answer.
pub const PGREP_BUDGET: Duration = Duration::from_secs(2);

/// The registry format this reader knows.
const SUPPORTED_PEER_PROTOCOL: u64 = 1;

/// One parsed registry file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEntry {
    pub session: String,
    pub pid: u32,
    /// The directory the session runs in, when the file names one.
    pub cwd: Option<PathBuf>,
    /// How the session was started (`cli`, `sdk-cli`...), when the file names it.
    pub entrypoint: Option<String>,
    /// The name the session answers to (`/rename`, `--name`), when it has one.
    pub name: Option<String>,
    /// When the name was set, in unix milliseconds, as the file records it.
    pub name_since: Option<i64>,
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
    use crate::paths;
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
        name: registry_file
            .get("name")
            .and_then(serde_json::Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
        name_since: registry_file
            .get("nameSince")
            .and_then(serde_json::Value::as_i64),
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
    pub fn entry_of(&self, session: &str, pid: u32) -> Option<&HostEntry> {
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

/// Asks `pgrep -f -- <pattern>` whether a process has `pattern` in its
/// arguments, killed past [`PGREP_BUDGET`]: the one `pgrep` of a session
/// id. A caller passes only a pattern it has checked (a uuid, or hex and
/// dashes): nothing here escapes it.
pub fn pgrep_argv(pattern: &str) -> Argv {
    let Ok(mut child) = Command::new("pgrep")
        .args(["-f", "--", pattern])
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

/// [`pgrep_argv`] for `session`, when it is a canonical uuid: the gate on
/// what becomes a pattern. One call per session, in turn: a hung `pgrep`
/// costs the run up to the budget per session.
pub fn probe_argv(session: &str) -> Argv {
    if !is_uuid(session) {
        return Argv::NotProbed;
    }
    pgrep_argv(session)
}

/// What the host registry says of one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryAnswer {
    /// A file names it, and its pid runs.
    Live(u32),
    /// Every file naming it has a gone pid (a `kill -9` leaves its file).
    Killed(u32),
    /// The registry read whole, with at least one file, names it nowhere.
    Nowhere,
    /// The registry does not decide: unreadable, empty, or a file that
    /// does not read might have named it.
    NoAnswer,
}

/// What `pgrep -f -- <session>` said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Argv {
    /// A process has the session id in its arguments.
    Running,
    /// No process has.
    NoMatch,
    /// The session id is not a canonical uuid: no pattern is built from it.
    NotProbed,
    /// `pgrep` failed, hung or is missing.
    NoAnswer,
}

/// Whether `session` is a canonical 8-4-4-4-12 hex uuid: only such an id
/// becomes a `pgrep` pattern or a file name to look for.
pub fn is_uuid(session: &str) -> bool {
    let groups: Vec<&str> = session.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.chars().all(|c| c.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "8bb6764f-151b-4253-babc-3bdc164677a0";

    #[test]
    fn the_registry_answers_only_when_it_read_whole_and_held_a_file() {
        let entry = |session: &str, pid| HostEntry {
            session: session.into(),
            pid,
            cwd: None,
            entrypoint: None,
            name: None,
            name_since: None,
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
        let dir = crate::test_support::temp_dir("watch-registry");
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
                    name: None,
                    name_since: None,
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
    fn only_a_canonical_uuid_is_probed() {
        assert!(is_uuid(S));
        assert!(!is_uuid("s1"));
        assert!(!is_uuid("8bb6764f-151b-4253-babc-3bdc164677a"));
        assert!(!is_uuid("8bb6764f-151b-4253-babc-3bdc164677a0/.."));
        assert!(!is_uuid(".*"));
        assert_eq!(probe_argv("s1"), Argv::NotProbed);
        assert_eq!(probe_argv(".*"), Argv::NotProbed);
    }
}
