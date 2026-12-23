//! The readers that gather `watch::judge`'s evidence from the host:
//! Claude Code's session registry, `pgrep` and the transcripts' mtimes.

use std::path::{Path, PathBuf};

use crate::programme::launch::record::Heartbeat;

// The registry and `pgrep` readers live in `greenlift_core::procs`, the one
// owner of "is this session alive" (follow-ups f65); callers keep these paths.
pub use greenlift_core::procs::{
    is_uuid, probe_argv, read_registry, registry_dir, Argv, Registry, RegistryAnswer, PGREP_BUDGET,
};

/// Unix seconds of the newest write to `session`'s transcripts under
/// `projects`: its main `.jsonl` and its subagents'. `None` when none is
/// found, or the id is not a uuid.
/// A single lookup: it lists `projects` and asks each slug. A reader of many
/// sessions indexes them once with [`Transcripts`].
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

/// Every main transcript, `<projects>/<slug>/<id>.jsonl`, by session id,
/// read once: a tick that reads many sessions lists `projects` and each slug
/// once instead of once per read. The first file found for a session wins,
/// as [`greenlift_core::paths::find_transcript`] picks it.
#[derive(Debug, Clone, Default)]
pub struct Transcripts {
    by_session: std::collections::HashMap<String, PathBuf>,
}

impl Transcripts {
    /// Lists `projects` and each slug, a symlinked one included, and nothing
    /// below. An unreadable directory is skipped, as `find_transcript` skips
    /// it.
    pub fn index(projects: &Path) -> Self {
        Self::index_listing(projects, greenlift_core::paths::list_dir)
    }

    /// [`Transcripts::index`] through the given directory lister, so a test
    /// can record what it lists.
    fn index_listing(projects: &Path, mut list: impl FnMut(&Path) -> Vec<PathBuf>) -> Self {
        let mut by_session = std::collections::HashMap::new();
        for slug in list(projects).into_iter().filter(|slug| slug.is_dir()) {
            for path in list(&slug) {
                let Some(session) = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.strip_suffix(".jsonl"))
                    .filter(|stem| is_uuid(stem))
                    .map(str::to_string)
                else {
                    continue;
                };
                if path.is_file() {
                    by_session.entry(session).or_insert(path);
                }
            }
        }
        Self { by_session }
    }

    /// The session's main transcript, when the index found one.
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
/// `path`.
fn tail_cwd(path: &Path, cap: u64) -> Option<PathBuf> {
    tail_find(path, cap, |entry| {
        entry
            .get("cwd")?
            .as_str()
            .filter(|cwd| !cwd.is_empty())
            .map(PathBuf::from)
    })
}

/// The session's last tool call in the last [`TRANSCRIPT_TAIL_BYTES`] of its
/// main transcript `main` (follow-ups f69): its label (see [`tool_label`])
/// and when it ran, from the line's `timestamp`, else the transcript's
/// mtime. `None` with no transcript or no tool call in the tail.
pub fn transcript_last_tool(main: &Path) -> Option<Heartbeat> {
    let (tool, at) = tail_find(main, TRANSCRIPT_TAIL_BYTES, |entry| {
        let content = entry.get("message")?.get("content")?.as_array()?;
        let call = content
            .iter()
            .rev()
            .find(|part| part.get("type").and_then(|kind| kind.as_str()) == Some("tool_use"))?;
        let at = entry
            .get("timestamp")
            .and_then(|stamp| stamp.as_str())
            .and_then(|stamp| chrono::DateTime::parse_from_rfc3339(stamp).ok())
            .map(|time| time.timestamp());
        Some((tool_label(call)?, at))
    })?;
    let at = at.or_else(|| transcript_mtime(main))?;
    Some(Heartbeat { tool, at })
}

/// The longest label [`tool_label`] gives, in characters.
pub(super) const TOOL_LABEL_CHARS: usize = 60;

/// A tool call's label: its name, then ` (<description>)` for a call whose
/// input carries a `description` (`Bash`, `Agent`, `Task`), cut to
/// [`TOOL_LABEL_CHARS`] characters ending `…`, control characters dropped.
/// Never any other input: a command can carry a token.
fn tool_label(call: &serde_json::Value) -> Option<String> {
    let name = call.get("name")?.as_str()?;
    let description = matches!(name, "Bash" | "Agent" | "Task")
        .then(|| call.get("input")?.get("description")?.as_str())
        .flatten()
        .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|text| !text.is_empty());
    let label = match description {
        Some(text) => format!("{name} ({text})"),
        None => name.to_string(),
    };
    let label = crate::programme::launch::printable(&label);
    if label.is_empty() {
        return None;
    }
    if label.chars().count() <= TOOL_LABEL_CHARS {
        return Some(label);
    }
    let kept: String = label.chars().take(TOOL_LABEL_CHARS - 1).collect();
    Some(format!("{}…", kept.trim_end()))
}

/// The last value `find` gives, reading the JSON lines of the last `cap`
/// bytes of `path` from the end: the one tail reader of a transcript. The
/// first line of a cut tail is partial and skipped.
fn tail_find<T>(
    path: &Path,
    cap: u64,
    mut find: impl FnMut(&serde_json::Value) -> Option<T>,
) -> Option<T> {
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
        find(&entry)
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const NOW: i64 = 1_800_000_000;
    const S: &str = "8bb6764f-151b-4253-babc-3bdc164677a0";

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
    fn transcript_at_probes_only_a_uuid() {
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

    #[test]
    fn a_transcript_below_a_slug_is_not_found() {
        let projects = greenlift_core::test_support::temp_dir("watch-deeper");
        let subagents = projects.join("-r").join(S).join("subagents");
        std::fs::create_dir_all(&subagents).unwrap();
        std::fs::write(subagents.join(format!("{S}.jsonl")), "{}").unwrap();
        assert_eq!(
            greenlift_core::paths::find_transcript(&projects, S),
            None,
            "deeper than one level"
        );
        assert_eq!(Transcripts::index(&projects).path(S), None);
        // The positive control: the same id one level down is found by both.
        let main = projects.join("-r").join(format!("{S}.jsonl"));
        std::fs::write(&main, "{}").unwrap();
        assert_eq!(
            greenlift_core::paths::find_transcript(&projects, S),
            Some(main.clone())
        );
        assert_eq!(Transcripts::index(&projects).path(S), Some(main.as_path()));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_slug_is_followed_and_a_directory_is_no_transcript() {
        let dir = greenlift_core::test_support::temp_dir("watch-symlink");
        let projects = dir.join("projects");
        let target = dir.join("elsewhere");
        let directory = "0f0e0d0c-0b0a-4908-8706-050403020100";
        std::fs::create_dir_all(&projects).unwrap();
        std::fs::create_dir_all(target.join(format!("{directory}.jsonl"))).unwrap();
        std::fs::write(target.join(format!("{S}.jsonl")), "{}").unwrap();
        std::os::unix::fs::symlink(&target, projects.join("-r")).unwrap();
        let main = projects.join("-r").join(format!("{S}.jsonl"));
        let index = Transcripts::index(&projects);
        assert_eq!(
            greenlift_core::paths::find_transcript(&projects, S),
            Some(main.clone())
        );
        assert_eq!(index.path(S), Some(main.as_path()));
        assert_eq!(
            greenlift_core::paths::find_transcript(&projects, directory),
            None
        );
        assert_eq!(index.path(directory), None);
    }

    #[test]
    fn neither_lookup_lists_a_directory_below_a_slug() {
        let projects = greenlift_core::test_support::temp_dir("watch-listed");
        let slug = projects.join("-r");
        std::fs::create_dir_all(slug.join(S).join("subagents")).unwrap();
        std::fs::write(slug.join(format!("{S}.jsonl")), "{}").unwrap();
        let mut listed = Vec::new();
        let mut record = |dir: &Path| {
            listed.push(dir.to_path_buf());
            greenlift_core::paths::list_dir(dir)
        };
        // An absent id, so the lookup cannot stop early.
        let absent = "0f0e0d0c-0b0a-4908-8706-050403020100";
        greenlift_core::paths::find_transcript_listing(&projects, absent, &mut record);
        assert_eq!(listed, [projects.to_path_buf()]);
        listed.clear();
        Transcripts::index_listing(&projects, |dir| {
            listed.push(dir.to_path_buf());
            greenlift_core::paths::list_dir(dir)
        });
        assert_eq!(listed, [projects.to_path_buf(), slug]);
    }

    fn tool_line(name: &str, input: serde_json::Value, stamp: &str) -> String {
        serde_json::json!({
            "type": "assistant",
            "timestamp": stamp,
            "message": {"content": [
                {"type": "text", "text": "x"},
                {"type": "tool_use", "name": name, "input": input},
            ]},
        })
        .to_string()
    }

    #[test]
    fn the_last_tool_call_is_named_with_its_description_and_time() {
        let dir = greenlift_core::test_support::temp_dir("watch-last-tool");
        let main = dir.join(format!("{S}.jsonl"));
        let lines = [
            tool_line(
                "Read",
                serde_json::json!({"file_path": "/a"}),
                "2026-12-10T10:00:00Z",
            ),
            tool_line(
                "Bash",
                serde_json::json!({"command": "cargo test", "description": "Run the\nsuite"}),
                "2026-12-10T10:05:00.123Z",
            ),
            r#"{"type":"user","message":{"content":[{"type":"tool_result"}]}}"#.to_string(),
            "not json".to_string(),
        ];
        std::fs::write(&main, lines.join("\n")).unwrap();
        let beat = transcript_last_tool(&main).expect("a heartbeat");
        assert_eq!(beat.tool, "Bash (Run the suite)");
        assert_eq!(beat.at, 1_796_897_100);
        assert_eq!(transcript_last_tool(&dir.join("missing.jsonl")), None);
        std::fs::write(&main, r#"{"type":"user","cwd":"/x"}"#).unwrap();
        assert_eq!(transcript_last_tool(&main), None, "no tool call yet");
    }

    #[test]
    fn a_label_never_carries_the_command_and_is_cut_by_characters() {
        let token = "ghp_secret123";
        let long = "é".repeat(70);
        let call = serde_json::json!({
            "name": "Bash",
            "input": {"command": format!("curl -H {token}"), "description": long},
        });
        let label = tool_label(&call).expect("label");
        assert!(!label.contains(token), "{label}");
        assert_eq!(label.chars().count(), TOOL_LABEL_CHARS);
        assert!(label.ends_with('…'), "{label}");
        assert!(label.starts_with("Bash (é"), "{label}");
        let read = serde_json::json!({"name": "Read", "input": {"description": "kept out", "file_path": "/etc/x"}});
        assert_eq!(tool_label(&read).as_deref(), Some("Read"));
        let escape =
            serde_json::json!({"name": "Bash", "input": {"description": "a\u{1b}[31mred"}});
        assert_eq!(tool_label(&escape).as_deref(), Some("Bash (ared)"));
    }

    #[test]
    fn a_tool_line_with_no_timestamp_takes_the_transcript_mtime() {
        let dir = greenlift_core::test_support::temp_dir("watch-last-tool-mtime");
        let main = dir.join(format!("{S}.jsonl"));
        let line = serde_json::json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Edit", "input": {}}]}});
        std::fs::write(&main, line.to_string()).unwrap();
        let beat = transcript_last_tool(&main).expect("a heartbeat");
        assert_eq!(beat.tool, "Edit");
        assert_eq!(Some(beat.at), transcript_mtime(&main));
    }
}
