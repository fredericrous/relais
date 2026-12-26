//! `greenlift programme merge-map <O> <A> <B> <P> [<L> <S> <X> <Y>]`: the git
//! merge driver for programme maps (docs/plans/2026-12-18-programme-map-
//! merge-driver.md). Git's own text merge runs first; the semantic merge of
//! `greenlift_programme::programme::map_merge` acts only where git would stop
//! or where git's clean result breaks the map's shape.
//!
//! Exit contract: 0 merged (`%A` holds the result), 1 refused (`%A` holds
//! the markers, written last through a temp file and a rename), 70 any
//! internal error (`%A` untouched).
//!
//! A signal between the temp file's creation and the rename leaves a
//! `<A>.greenlift-merge-<pid>` file beside the map and `%A` intact; the next
//! `git status` shows it.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use greenlift_programme::programme::map_merge::{clean_text_objections, merge, MapMerge};
use serde_json::json;

use super::{CliError, CliOutcome};

/// At most this many refusal reasons are printed before `+N more`.
const MAX_REASON_LINES: usize = 5;
/// A larger `%L` is clamped: git never passes one, and a marker line this
/// long is already unreadable.
const MAX_MARKER_SIZE: usize = 1000;
/// How long `git merge-file` may run.
const GIT_TIMEOUT: Duration = Duration::from_secs(30);
/// Set to a number of seconds to hold the driver after the journal write
/// (test seam: a kill in that window must leave `%A` untouched). Capped.
#[cfg(debug_assertions)]
const HOLD_ENV: &str = "GREENLIFT_MERGE_MAP_HOLD_AFTER_JOURNAL_SECS";
#[cfg(debug_assertions)]
const HOLD_CAP_SECS: u64 = 120;

pub(crate) struct MergeMapArgs<'a> {
    pub(crate) base: &'a Path,
    pub(crate) ours: &'a Path,
    pub(crate) theirs: &'a Path,
    pub(crate) path: &'a str,
    pub(crate) marker_size: Option<usize>,
    pub(crate) base_label: Option<&'a str>,
    pub(crate) ours_label: Option<&'a str>,
    pub(crate) theirs_label: Option<&'a str>,
}

/// What git's own text merge came to.
#[derive(Debug, PartialEq, Eq)]
enum TextMerge {
    Clean(Vec<u8>),
    Conflicted(Vec<u8>),
}

/// The three file contents the driver was given.
struct Versions {
    base: Vec<u8>,
    ours: Vec<u8>,
    theirs: Vec<u8>,
}

/// The labels and marker size of the conflict output.
struct Markers {
    size: usize,
    ours: String,
    base: String,
    theirs: String,
}

/// What the driver decided to write into `%A`.
#[derive(Debug, PartialEq, Eq)]
enum Decision {
    /// git's clean text merge stands.
    Text(Vec<u8>),
    /// The semantic merge.
    Merged(Vec<u8>),
    /// Markers, and one reason per line to resolve by hand.
    Refused {
        markers: Vec<u8>,
        reasons: Vec<String>,
    },
}

impl Decision {
    fn word(&self) -> &'static str {
        match self {
            Self::Text(_) => "text",
            Self::Merged(_) => "merged",
            Self::Refused { .. } => "refused",
        }
    }

    fn reasons(&self) -> &[String] {
        match self {
            Self::Refused { reasons, .. } => reasons,
            Self::Text(_) | Self::Merged(_) => &[],
        }
    }

    fn contents(&self) -> &[u8] {
        match self {
            Self::Text(bytes) | Self::Merged(bytes) => bytes,
            Self::Refused { markers, .. } => markers,
        }
    }
}

/// A whole-file diff3 conflict holding all three inputs, for a clean text
/// merge that semantic validation rejects.
fn whole_file_conflict(versions: &Versions, markers: &Markers) -> Vec<u8> {
    let eol: &[u8] = if versions.ours.windows(2).any(|pair| pair == b"\r\n") {
        b"\r\n"
    } else {
        b"\n"
    };
    let mut out = Vec::new();
    let part = |out: &mut Vec<u8>, bytes: &[u8]| {
        out.extend_from_slice(bytes);
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            out.extend_from_slice(eol);
        }
    };
    let line = |ch: char, label: &str| -> Vec<u8> {
        let run: String = std::iter::repeat_n(ch, markers.size).collect();
        let text = if label.is_empty() {
            run
        } else {
            format!("{run} {label}")
        };
        [text.as_bytes(), eol].concat()
    };
    out.extend(line('<', &markers.ours));
    part(&mut out, &versions.ours);
    out.extend(line('|', &markers.base));
    part(&mut out, &versions.base);
    out.extend(line('=', ""));
    part(&mut out, &versions.theirs);
    out.extend(line('>', &markers.theirs));
    out
}

/// The pure decision: what to write given the inputs and git's text merge.
fn decide(versions: &Versions, text: TextMerge, markers: &Markers) -> Decision {
    let semantic = || merge(&versions.base, &versions.ours, &versions.theirs);
    match text {
        TextMerge::Clean(merged) => {
            let objections = match (
                std::str::from_utf8(&merged),
                std::str::from_utf8(&versions.ours),
                std::str::from_utf8(&versions.theirs),
            ) {
                (Ok(merged), Ok(ours), Ok(theirs)) => clean_text_objections(merged, ours, theirs),
                _ => vec!["not UTF-8".to_string()],
            };
            if objections.is_empty() {
                return Decision::Text(merged);
            }
            match semantic() {
                MapMerge::Merged(text) => Decision::Merged(text.into_bytes()),
                MapMerge::Refused(mut reasons) => {
                    for objection in objections.into_iter().rev() {
                        if !reasons.contains(&objection) {
                            reasons.insert(0, objection);
                        }
                    }
                    Decision::Refused {
                        markers: whole_file_conflict(versions, markers),
                        reasons,
                    }
                }
            }
        }
        TextMerge::Conflicted(marked) => match semantic() {
            MapMerge::Merged(text) => Decision::Merged(text.into_bytes()),
            MapMerge::Refused(reasons) => Decision::Refused {
                markers: marked,
                reasons,
            },
        },
    }
}

/// The stderr lines of a refusal: one per reason (at most five, then
/// `+N more`), then what to run next.
fn refusal_lines(path: &str, reasons: &[String]) -> Vec<String> {
    let mut lines: Vec<String> = reasons
        .iter()
        .take(MAX_REASON_LINES)
        .map(|reason| format!("greenlift programme merge-map: {path}: refused: {reason}"))
        .collect();
    if reasons.len() > MAX_REASON_LINES {
        lines.push(format!("+{} more", reasons.len() - MAX_REASON_LINES));
    }
    lines.push(format!(
        "resolve the markers in {path}, then: git add {path} && git rebase --continue (or git merge --continue, git cherry-pick --continue)"
    ));
    lines
}

/// Run `git merge-file -p` on the three files. Conflicts give
/// `Conflicted`; anything else that is not a clean merge is an error.
fn text_merge(args: &MergeMapArgs<'_>, markers: &Markers) -> Result<TextMerge, String> {
    let mut command = Command::new("git");
    command
        .arg("merge-file")
        .arg("-p")
        .arg(format!("--marker-size={}", markers.size))
        .args([
            "-L",
            &markers.ours,
            "-L",
            &markers.base,
            "-L",
            &markers.theirs,
        ])
        .arg(args.ours)
        .arg(args.base)
        .arg(args.theirs)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("git merge-file could not start: {error}"))?;
    fn drain<R: Read + Send + 'static>(
        stream: Option<R>,
    ) -> std::thread::JoinHandle<std::io::Result<Vec<u8>>> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut stream) = stream {
                stream.read_to_end(&mut bytes)?;
            }
            Ok(bytes)
        })
    }
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= GIT_TIMEOUT => {
                let _ = child.kill(); // already exited between the poll and the kill is fine
                let _ = child.wait(); // reaping only
                return Err(format!(
                    "git merge-file timed out after {}s",
                    GIT_TIMEOUT.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(error) => return Err(format!("git merge-file could not be waited for: {error}")),
        }
    };
    let collected = |name: &str, handle: std::thread::JoinHandle<std::io::Result<Vec<u8>>>| {
        handle
            .join()
            .map_err(|_| format!("git merge-file {name} reader panicked"))?
            .map_err(|error| format!("git merge-file {name} could not be read: {error}"))
    };
    let out = collected("stdout", stdout)?;
    let err = collected("stderr", stderr)?;
    match status.code() {
        Some(0) => Ok(TextMerge::Clean(out)),
        Some(count) if (1..=127).contains(&count) => Ok(TextMerge::Conflicted(out)),
        other => Err(format!(
            "git merge-file failed ({}): {}",
            other.map_or("killed by a signal".to_string(), |c| format!("exit {c}")),
            String::from_utf8_lossy(&err).trim()
        )),
    }
}

/// One `map_merge` line in the events journal, best effort.
fn journal(path: &str, decision: &Decision) {
    let line = json!({
        "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
        "kind": "map_merge",
        "path": path,
        "result": decision.word(),
        "reasons": decision.reasons(),
    });
    let written = greenlift_core::paths::state_dir()
        .map_err(|error| error.to_string())
        .and_then(|state| {
            greenlift_programme::programme::orchestrator::append_json(&state, &line)
                .map_err(|error| error.to_string())
        });
    if let Err(error) = written {
        eprintln!("greenlift: warning: events.jsonl: {error}; the merge goes on");
    }
}

/// Hold for `HOLD_ENV` seconds, capped; a test kills the driver here. Debug
/// builds only: the integration test runs the debug binary.
#[cfg(debug_assertions)]
fn hold_for_test() {
    let seconds = std::env::var(HOLD_ENV)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
        .min(HOLD_CAP_SECS);
    if seconds > 0 {
        std::thread::sleep(Duration::from_secs(seconds));
    }
}

/// Release builds carry no test seam.
#[cfg(not(debug_assertions))]
fn hold_for_test() {}

/// Replace `target` with `bytes`: temp file beside it, then rename.
fn write_atomically(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".greenlift-merge-{}", std::process::id()));
    let temp: PathBuf = target.with_file_name(name);
    let written = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if let Ok(meta) = std::fs::metadata(target) {
            std::fs::set_permissions(&temp, meta.permissions())?;
        }
        std::fs::rename(&temp, target)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp); // the write already failed; the temp is litter
    }
    written
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn run(args: &MergeMapArgs<'_>) -> Result<Decision, String> {
    let versions = Versions {
        base: read(args.base)?,
        ours: read(args.ours)?,
        theirs: read(args.theirs)?,
    };
    let markers = Markers {
        size: args.marker_size.unwrap_or(7).clamp(1, MAX_MARKER_SIZE),
        ours: args.ours_label.unwrap_or("ours").to_string(),
        base: args.base_label.unwrap_or("base").to_string(),
        theirs: args.theirs_label.unwrap_or("theirs").to_string(),
    };
    let text = text_merge(args, &markers)?;
    let decision = decide(&versions, text, &markers);
    journal(args.path, &decision);
    hold_for_test();
    write_atomically(args.ours, decision.contents())
        .map_err(|error| format!("cannot write {}: {error}", args.ours.display()))?;
    Ok(decision)
}

pub(crate) fn merge_map_command(args: &MergeMapArgs<'_>) -> Result<CliOutcome, CliError> {
    match run(args) {
        Ok(decision @ Decision::Refused { .. }) => {
            for line in refusal_lines(args.path, decision.reasons()) {
                eprintln!("{line}");
            }
            Ok(CliOutcome::OperationalFailure)
        }
        Ok(Decision::Text(_) | Decision::Merged(_)) => Ok(CliOutcome::Accepted),
        Err(error) => {
            // Not an `Err` return: the table maps every `CliError` to a
            // code other than 70, and `DriverFailed` is the plan's "driver
            // failed, %A untouched".
            eprintln!("greenlift programme merge-map: {error}");
            Ok(CliOutcome::DriverFailed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn markers() -> Markers {
        Markers {
            size: 7,
            ours: "A".into(),
            base: "O".into(),
            theirs: "B".into(),
        }
    }

    fn versions(base: &str, ours: &str, theirs: &str) -> Versions {
        Versions {
            base: base.into(),
            ours: ours.into(),
            theirs: theirs.into(),
        }
    }

    #[test]
    fn the_whole_file_conflict_keeps_all_three_inputs() {
        let out = whole_file_conflict(&versions("o\n", "a\n", "b"), &markers());
        assert_eq!(
            String::from_utf8(out).unwrap(),
            format!(
                "{} A\na\n{} O\no\n{}\nb\n{} B\n",
                "<".repeat(7),
                "|".repeat(7),
                "=".repeat(7),
                ">".repeat(7)
            )
        );
    }

    #[test]
    fn the_whole_file_conflict_honours_the_marker_size() {
        let mut sized = markers();
        sized.size = 9;
        let out = whole_file_conflict(&versions("o\n", "a\n", "b\n"), &sized);
        assert!(String::from_utf8(out)
            .unwrap()
            .starts_with(&format!("{} A\n", "<".repeat(9))));
    }

    #[test]
    fn refusal_lines_cap_at_five_then_count_the_rest() {
        let reasons: Vec<String> = (0..8).map(|n| format!("r{n}")).collect();
        let lines = refusal_lines("m.md", &reasons);
        assert_eq!(lines.len(), 7);
        assert_eq!(lines[0], "greenlift programme merge-map: m.md: refused: r0");
        assert_eq!(lines[5], "+3 more");
        assert_eq!(
            lines[6],
            "resolve the markers in m.md, then: git add m.md && git rebase --continue (or git merge --continue, git cherry-pick --continue)"
        );
    }

    #[test]
    fn a_clean_text_merge_that_is_not_utf8_is_refused() {
        let invalid_utf8 = Versions {
            base: b"o\n".to_vec(),
            ours: b"\xff\n".to_vec(),
            theirs: b"o\n".to_vec(),
        };
        let decision = decide(
            &invalid_utf8,
            TextMerge::Clean(b"\xff\n".to_vec()),
            &markers(),
        );
        assert!(matches!(decision, Decision::Refused { .. }));
    }
}
