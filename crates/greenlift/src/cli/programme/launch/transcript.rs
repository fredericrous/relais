//! The transcript a launch follows, its pulse and its last line.

use crate::cli::ctx::say;

use super::super::{print_stdout, CliError, CliOutcome, Format};
use super::warn_no_live_heartbeat;
use greenlift_programme::programme::launch as session;
use greenlift_programme::programme::launch::record::{self, Heartbeat, LaunchRecord};
use greenlift_programme::programme::watch::transcript_last_tool;
use serde_json::json;
use std::path::{Path, PathBuf};

/// The session's last tool call, read for a wait (follow-ups f69): the
/// transcript is looked up until found, then kept, so a beat reads the
/// projects directory only while the session has none yet.
pub(in crate::cli::programme) struct Transcript {
    session: String,
    pub(super) path: Option<PathBuf>,
    /// The projects directory could not be found, and that was said.
    warned: bool,
}

impl Transcript {
    pub(in crate::cli::programme) fn new(session: &str) -> Self {
        Self {
            session: session.to_string(),
            path: None,
            warned: false,
        }
    }

    /// The last tool call, or `None` with no transcript or none yet.
    pub(in crate::cli::programme) fn last_tool(&mut self) -> Option<Heartbeat> {
        if self.path.is_none() {
            let projects = match greenlift_core::paths::claude_projects_dir() {
                Ok(projects) => projects,
                Err(error) => {
                    if !self.warned {
                        self.warned = true;
                        warn_no_live_heartbeat(&error);
                    }
                    return None;
                }
            };
            self.path = greenlift_core::paths::find_transcript(&projects, &self.session);
        }
        transcript_last_tool(self.path.as_deref()?)
    }
}

/// The waiting launch's beat: reads the heartbeat and rewrites the record
/// with it, pid and start token kept. A failed write warns once.
pub(super) struct Pulse {
    record: LaunchRecord,
    pub(super) transcript: Transcript,
    /// The failed-write warnings printed: at most one.
    pub(super) warnings: u32,
}

impl Pulse {
    pub(super) fn new(record: LaunchRecord) -> Self {
        let transcript = Transcript::new(&record.session);
        Self {
            record,
            transcript,
            warnings: 0,
        }
    }

    pub(super) fn beat(&mut self, launches: &Path) -> Option<Heartbeat> {
        let heartbeat = self.transcript.last_tool();
        if heartbeat.is_some() && heartbeat != self.record.heartbeat {
            self.record.heartbeat = heartbeat.clone();
            self.write(launches);
        }
        heartbeat
    }

    pub(super) fn write(&mut self, launches: &Path) {
        if let Err(error) = record::write(launches, &self.record) {
            if self.warnings == 0 {
                self.warnings += 1;
                say(format_args!(
                    "greenlift: warning: could not write the heartbeat to {}: {error}; \
                     the wait goes on",
                    record::record_path(launches, &self.record.session).display()
                ));
            }
        }
    }
}

/// Who a session's end is about.
pub(in crate::cli::programme) struct Ending<'a> {
    pub(in crate::cli::programme) repo: &'a str,
    pub(in crate::cli::programme) slug: &'a str,
    pub(in crate::cli::programme) id: &'a str,
    pub(in crate::cli::programme) session: &'a str,
    pub(in crate::cli::programme) driver: &'a str,
}

/// The verb name in a wait's `--json` object.
pub(in crate::cli::programme) const WAIT_VERB: &str = "greenlift programme wait";

/// What a wait measured, for the contract's `--json` object (ADR-0114).
pub(in crate::cli::programme) struct WaitStats {
    pub(in crate::cli::programme) elapsed_s: u64,
    pub(in crate::cli::programme) cap_s: u64,
    pub(in crate::cli::programme) polls: u64,
}

/// A `programme wait`'s verdict on an ended session, as the contract's
/// exits: a HELD report is bad (10), a session with no report is blocked (11).
pub(super) fn wait_outcome(ending: &session::SessionResult) -> CliOutcome {
    match &ending.report {
        Some(report) if report.kind == session::ReportKind::Held => CliOutcome::WaitBad,
        Some(_) => CliOutcome::Accepted,
        None => CliOutcome::WaitBlocked,
    }
}

/// Prints the session's end on stdout, and on stderr what to do when it
/// left no report.
/// `launch` and `wait` both end here; `exit` is `None` when the session was
/// not this process's child. With `wait`, the exits are the wait contract's
/// and `--json` is its object, the session's own data under `detail`.
pub(in crate::cli::programme) fn print_end(
    who: &Ending<'_>,
    format: Format,
    exit: Option<i32>,
    ending: session::SessionResult,
    wait: Option<&WaitStats>,
) -> Result<CliOutcome, CliError> {
    let (slug, id, session_id) = (who.slug, who.id, who.session);
    let outcome = match wait {
        Some(_) => wait_outcome(&ending),
        None if ending.report.is_some() => CliOutcome::Accepted,
        None => CliOutcome::Failed,
    };
    match format {
        Format::Json => {
            let report = ending
                .report
                .as_ref()
                .map(|report| json!({"kind": report.kind.as_str(), "text": report.text}));
            let line = match wait {
                None => json!({
                    "repo": who.repo,
                    "slug": slug,
                    "ticket": id,
                    "session": session_id,
                    "driver": who.driver,
                    "exit": exit,
                    "report": report,
                    "result": ending.result,
                }),
                Some(stats) => {
                    let code = crate::cli::outcome::exit_code(&outcome);
                    let state = match code {
                        0 => "ok",
                        10 => "bad",
                        _ => "blocked",
                    };
                    json!({
                        "verb": WAIT_VERB,
                        "target": format!("{slug}/{id}"),
                        "state": state,
                        "exit": code,
                        "elapsed_s": stats.elapsed_s,
                        "cap_s": stats.cap_s,
                        "polls": stats.polls,
                        "detail": {
                            "repo": who.repo,
                            "slug": slug,
                            "ticket": id,
                            "session": session_id,
                            "driver": who.driver,
                            "session_exit": exit,
                            "report": report,
                            "result": ending.result,
                        },
                    })
                }
            };
            print_stdout(&format!("{line}\n"))?;
        }
        Format::Text => {
            let tail = match &ending.report {
                Some(report) => report.text.clone(),
                None => match exit {
                    Some(exit) => format!("ended without a report (exit {exit})"),
                    None => "ended without a report".to_string(),
                },
            };
            print_stdout(&format!("{slug} {id} {session_id}: {tail}\n"))?;
        }
    }
    if ending.report.is_some() {
        return Ok(outcome);
    }
    let why = ending.problem.unwrap_or_else(|| match exit {
        Some(exit) => format!("the session exited {exit}"),
        None => "the session ended".to_string(),
    });
    say(format_args!(
        "greenlift: {slug}/{id} session {session_id} ended without a report: {why}"
    ));
    for line in session::tail_lines(ending.result.as_deref().unwrap_or(""), 5) {
        say(format_args!("  {line}"));
    }
    say(format_args!("next: claude --resume {session_id}"));
    say(format_args!(
        "next: check the branch prog/{slug}/{id} and its PR before the ticket is claimed again"
    ));
    Ok(outcome)
}
