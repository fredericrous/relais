//! `relais programme replay` (f215): builds the `Done` fold brief from a
//! recorded ticket-session answer exactly as a drive pass does, and prints it.
//! It reads the map and the result file and writes nothing: no map file, no
//! `events.json`, no `events.jsonl`, no repository. It never runs a model:
//! the brief tells the fold to open and merge a PR, so a run of it cannot be
//! write-free. The person (or a test) reads the brief, or hands it to a model
//! under plan mode by hand.

use std::path::Path;

use greenlift_programme::programme::drive::{self, Event, EventKind, Left};
use greenlift_programme::programme::launch;

use super::{print_stdout, programme_error, resolve_dir, CliError, CliOutcome, Fetch, Format};

pub(crate) struct ReplayArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) result: &'a Path,
    pub(crate) ticket: Option<&'a str>,
    pub(crate) format: Format,
}

fn usage(detail: String) -> CliError {
    CliError::Usage { detail }
}

/// The ticket the launch record beside `result` names; `None` when there is
/// no record, an error when one exists and cannot be read.
fn ticket_beside(result: &Path) -> Result<Option<String>, CliError> {
    let Some(stem) = result.file_stem().and_then(|stem| stem.to_str()) else {
        return Ok(None);
    };
    let record = result.with_file_name(format!("{stem}.launch.json"));
    let bytes = match std::fs::read(&record) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(usage(format!("cannot read {}: {error}", record.display()))),
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| usage(format!("{} is not JSON: {error}", record.display())))?;
    value
        .get("ticket")
        .and_then(|t| t.as_str())
        .map(|ticket| Some(ticket.to_string()))
        .ok_or_else(|| usage(format!("{} names no ticket", record.display())))
}

/// The answer and `DONE` line of a result a drive would fold: a clean result
/// of session `session` that ends in a `DONE` report. Anything else (an error
/// result, another session's, a `HELD` or no report) is refused, as the drive
/// builds no `Done` event from it.
fn done_answer(bytes: &[u8], session: &str, path: &Path) -> Result<(String, String), CliError> {
    let read = launch::read_result(bytes, session);
    if let Some(problem) = &read.problem {
        return Err(usage(format!("{}: {problem}", path.display())));
    }
    match (read.result, read.report) {
        (Some(answer), Some(report)) if report.kind == launch::ReportKind::Done => {
            Ok((answer, report.text))
        }
        (_, Some(report)) => Err(usage(format!(
            "{}: the session reported `{}`; the drive folds only a DONE",
            path.display(),
            report.text
        ))),
        _ => Err(usage(format!("{}: no DONE line", path.display()))),
    }
}

/// What a replayed answer is: the session's recorded report and text.
struct Recorded<'a> {
    session: &'a str,
    ticket: &'a str,
    report: &'a str,
    answer: &'a str,
    result_path: &'a Path,
}

/// The `Done` brief of a recorded answer, built by the drive's own builder.
fn replay_brief(repo_dir: &Path, slug: &str, recorded: &Recorded<'_>, anchored: bool) -> String {
    let event = Event {
        key: recorded.session.to_string(),
        kind: EventKind::Done,
        ticket: Some(recorded.ticket.to_string()),
        detail: recorded.report.to_string(),
    };
    drive::brief(
        &event,
        repo_dir,
        slug,
        &format!("docs/programmes/{slug}/{}.md", recorded.ticket),
        "<replay>",
        &drive::Said {
            answer: Some(recorded.answer),
            answer_path: Some(recorded.result_path),
            truncated: drive::answer_truncated(recorded.answer),
            preview_without_plan: None,
            anchored,
        },
    )
}

pub(crate) fn replay_command(args: &ReplayArgs<'_>) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let dir = args.dir.map_or_else(
        || std::path::PathBuf::from(format!("docs/programmes/{}", args.slug)),
        Path::to_path_buf,
    );
    let programme = resolve_dir(gate, &dir, Fetch::LastFetch)
        .and_then(|found| found.load(gate).map_err(programme_error))?;
    let bytes = std::fs::read(args.result)
        .map_err(|error| usage(format!("cannot read {}: {error}", args.result.display())))?;
    let session = args
        .result
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| usage(format!("{} has no usable file name", args.result.display())))?;
    let (answer, report) = done_answer(&bytes, session, args.result)?;
    let answer = answer.as_str();
    let ticket = match args.ticket {
        Some(ticket) => ticket.to_string(),
        None => ticket_beside(args.result)?.ok_or_else(|| {
            usage("name the ticket with --ticket (no launch record beside the result)".into())
        })?,
    };
    if !programme.tickets.contains_key(&ticket) {
        return Err(usage(format!(
            "the map of {} lists no ticket {ticket}",
            args.slug
        )));
    }
    let brief = replay_brief(
        &programme.repo_dir,
        args.slug,
        &Recorded {
            session,
            ticket: &ticket,
            report: &report,
            answer,
            result_path: args.result,
        },
        programme.map.goal_anchor.is_some(),
    );
    let ids = |ids: &[String]| {
        if ids.is_empty() {
            "-".to_string()
        } else {
            ids.join(", ")
        }
    };
    let left = match drive::parse_left(answer) {
        Some(Left::Clear) => "left: none".to_string(),
        Some(Left::Filed { filed, hitl }) => {
            format!("left: filed {} ; hitl {}", ids(&filed), ids(&hitl))
        }
        Some(Left::Unread) => "left: unread".to_string(),
        None => "(the recorded answer has no left: line)".to_string(),
    };
    match args.format {
        Format::Json => print_stdout(&format!(
            "{}\n",
            serde_json::json!({
                "ticket": ticket,
                "report": report,
                "truncated": drive::answer_truncated(answer),
                "recorded_left": left,
                "brief": brief,
            })
        ))?,
        Format::Text => print_stdout(&format!("{brief}\n"))?,
    }
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_programme::programme::leftovers::LEFTOVERS_RULE;

    fn result(session: &str, is_error: bool, text: &str) -> Vec<u8> {
        serde_json::json!({"type": "result", "is_error": is_error, "session_id": session, "result": text})
            .to_string()
            .into_bytes()
    }

    #[test]
    fn only_a_clean_done_result_of_the_named_session_is_replayed() {
        let path = Path::new("/x/s1.json");
        let ok = done_answer(&result("s1", false, "text\nDONE 7"), "s1", path).unwrap();
        assert_eq!(ok, ("text\nDONE 7".to_string(), "DONE 7".to_string()));
        for (bytes, why) in [
            (result("s1", true, "DONE 7"), "error result"),
            (result("s2", false, "DONE 7"), "another session"),
            (result("s1", false, "HELD no sudo"), "held"),
            (result("s1", false, "no report"), "no report"),
            (b"not json".to_vec(), "no json"),
        ] {
            assert!(done_answer(&bytes, "s1", path).is_err(), "{why}");
        }
    }

    #[test]
    fn a_leftover_before_the_cutoff_gets_the_full_source_and_the_leftovers_rule() {
        let mut answer = String::from("Still open, and yours:\n- run bootstrap on nas\n");
        answer.push_str(&"filler line\n".repeat(700));
        answer.push_str("DONE 7\n");
        let path = Path::new("/state/launches/s1.json");
        let brief = replay_brief(
            Path::new("/repo"),
            "p",
            &Recorded {
                session: "s1",
                ticket: "t1",
                report: "DONE 7",
                answer: &answer,
                result_path: path,
            },
            false,
        );
        assert!(drive::answer_truncated(&answer));
        assert!(brief.contains("/state/launches/s1.json"), "{brief}");
        assert!(
            brief.contains("Read the complete answer in `/state/launches/s1.json`"),
            "{brief}"
        );
        assert!(brief.contains(LEFTOVERS_RULE), "{brief}");
        assert!(brief.contains("Event: done."), "{brief}");
        assert!(
            !brief.contains("run bootstrap on nas"),
            "only the tail is embedded"
        );
    }
}
