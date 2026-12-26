use super::{disabled, reap, sessions_from_records, text, Api, Cli, SKIP_WINDOW};
use serde_json::Value;
use std::io::Write;
use std::path::Path;

/// The slot viewer the sweep keeps open in the `orchestrator` space, as the
/// tick's binary builds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotsPane {
    /// The shell command the pane runs (`exec <greenlift> slots`).
    Keep(String),
    /// The command could not be built; why, for the watch log.
    Unavailable(String),
}

/// The tick's sweep: keeps the slot viewer open, then reaps once, unless
/// herdr is off, not installed or failed earlier this tick. Never an error:
/// a failure is one watch-log line, and a closed or failed count line when
/// anything was tried.
pub fn sweep(watch_dir: &Path, launches: &Path, now: i64, slots: &SlotsPane) {
    if disabled() || skip_stamped(watch_dir, now, SKIP_WINDOW) {
        return;
    }
    let Some(cli) = Cli::from_environment() else {
        return;
    };
    sweep_with(&cli, watch_dir, launches, now, slots);
}

pub(super) fn sweep_with(
    api: &dyn Api,
    watch_dir: &Path,
    launches: &Path,
    now: i64,
    slots: &SlotsPane,
) {
    use super::orchestrator_space::{Ensured, Failure, WAIT_TICKS};
    let tick_went_on = |cause: &str| {
        note_line(
            watch_dir,
            &format!("slots pane not kept open: {cause}"),
            "; the tick went on",
            now,
            SKIP_WINDOW,
        )
    };
    match slots {
        SlotsPane::Unavailable(why) => {
            tick_went_on(&format!("{why}; set GREENLIFT_HERDR=off to stop trying"))
        }
        SlotsPane::Keep(command) => match super::orchestrator_space::ensure(api, watch_dir, command, now)
        {
            Ensured::Created(pane) => {
                append_watch_line(watch_dir, now, &format!("slots pane created={pane}"))
            }
            Ensured::Skipped { waited } => append_watch_line(
                watch_dir,
                now,
                &format!(
                    "slots pane waiting={waited} of {WAIT_TICKS}: it exited before a tick saw it, \
                     or was closed at once; an installed greenlift without `greenlift slots` needs an upgrade"
                ),
            ),
            Ensured::Failed(Failure::Unreachable(cause)) => {
                // herdr is down: the reap's listing would fail the same way.
                stamp_skip(watch_dir, now);
                note_cause(watch_dir, &cause, now, SKIP_WINDOW);
                return;
            }
            Ensured::Failed(Failure::Herdr(cause) | Failure::State(cause)) => tick_went_on(&cause),
            Ensured::Present | Ensured::Busy => {}
        },
    }
    let known = sessions_from_records(launches, now);
    let reaped = reap(
        api,
        &|repo, slug, ticket| {
            known
                .get(&(repo.to_string(), slug.to_string(), ticket.to_string()))
                .copied()
        },
        now,
    );
    if reaped.closed + reaped.failed > 0 {
        append_watch_line(
            watch_dir,
            now,
            &format!("reaped closed={} failed={}", reaped.closed, reaped.failed),
        );
    }
    if let Some(cause) = reaped.cause {
        if reaped.listing_failed {
            stamp_skip(watch_dir, now);
        }
        note_cause(watch_dir, &cause, now, SKIP_WINDOW);
    }
}

/// One `herdr: <what>` line in the watch log. A failure to write is told on
/// stderr, never returned: a tick's exit code never depends on herdr.
pub(super) fn append_watch_line(watch_dir: &Path, now: i64, what: &str) {
    let line = format!(
        "{} - herdr: {what} tickets=-\n",
        super::super::watch::resume::utc_stamp(now)
    );
    let path = super::super::watch::resume::log_path(watch_dir);
    if let Err(error) = super::super::watch::resume::append_log(&path, &[line]) {
        // Not `eprintln!`: it panics when stderr is closed.
        let _ = writeln!(
            std::io::stderr(),
            "greenlift: could not write {}: {error}",
            path.display()
        ); // stderr closed too: nobody is left to tell
    }
}

/// One transcript line as readable lines: assistant text, each tool call's
/// name and short argument, and a failed tool result. No raw JSON.
pub fn render(entry: &Value) -> Vec<String> {
    let Some(content) = entry.get("message").and_then(|m| m.get("content")) else {
        return Vec::new();
    };
    let kind = text(entry, "type").unwrap_or_default();
    // A user turn that is plain text is the brief or a nudge, not output.
    if content.is_string() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for part in content.as_array().into_iter().flatten() {
        match (kind, text(part, "type")) {
            ("assistant", Some("text")) => {
                for line in text(part, "text").unwrap_or_default().lines() {
                    if !line.trim().is_empty() {
                        lines.push(crate::programme::launch::printable(line));
                    }
                }
            }
            ("assistant", Some("tool_use")) => lines.push(tool_line(part)),
            ("user", Some("tool_result"))
                if part.get("is_error").and_then(Value::as_bool) == Some(true) =>
            {
                let body = match part.get("content") {
                    Some(Value::String(body)) => body.clone(),
                    Some(Value::Array(items)) => items
                        .iter()
                        .filter_map(|item| text(item, "text"))
                        .collect::<Vec<_>>()
                        .join(" "),
                    _ => String::new(),
                };
                let first = body.lines().find(|line| !line.trim().is_empty());
                lines.push(format!(
                    "! error: {}",
                    cut(&crate::programme::launch::printable(
                        first.unwrap_or("tool failed")
                    ))
                ));
            }
            _ => {}
        }
    }
    lines
}

pub(super) const ARGUMENT_CHARS: usize = 100;

pub(super) fn cut(text: &str) -> String {
    if text.chars().count() <= ARGUMENT_CHARS {
        return text.to_string();
    }
    let kept: String = text.chars().take(ARGUMENT_CHARS - 1).collect();
    format!("{}…", kept.trim_end())
}

/// `> Name argument`: the argument is the call's description, command, file
/// or pattern, whichever the tool has first.
pub(super) fn tool_line(call: &Value) -> String {
    let name = text(call, "name").unwrap_or("tool");
    let input = call.get("input");
    let argument = [
        "description",
        "command",
        "file_path",
        "pattern",
        "path",
        "url",
    ]
    .iter()
    .find_map(|key| input.and_then(|input| text(input, key)))
    .map(|argument| argument.split_whitespace().collect::<Vec<_>>().join(" "))
    .filter(|argument| !argument.is_empty());
    match argument {
        Some(argument) => format!(
            "> {} {}",
            crate::programme::launch::printable(name),
            cut(&crate::programme::launch::printable(&argument))
        ),
        None => format!("> {}", crate::programme::launch::printable(name)),
    }
}

/// Writes `cause` to the watch log unless the same cause was written in the
/// last `within` seconds: herdr down is one line per tick, not one per
/// launch. A failure to write is dropped: nothing is paged for a viewer.
pub fn note_cause(watch_dir: &Path, cause: &str, now: i64, within: i64) {
    note_line(watch_dir, cause, "; the launch went ahead", now, within);
}

/// [`note_cause`] with what went on despite the cause as `went_on`.
pub(super) fn note_line(watch_dir: &Path, cause: &str, went_on: &str, now: i64, within: i64) {
    let cause = cause.replace(['\r', '\n'], " ");
    let cause = cause.as_str();
    let stamp = watch_dir.join("herdr-cause");
    if let Ok(last) = std::fs::read_to_string(&stamp) {
        if let Some((at, same)) = last.split_once(' ') {
            let recent = at.parse::<i64>().is_ok_and(|at| now - at < within);
            if recent && same.trim() == cause {
                return;
            }
        }
    }
    let when = super::super::watch::resume::utc_stamp(now);
    let line = format!("{when} - herdr: {cause}{went_on} tickets=-\n");
    if super::super::watch::resume::append_log(
        &super::super::watch::resume::log_path(watch_dir),
        &[line],
    )
    .is_ok()
    {
        let _ = std::fs::write(&stamp, format!("{now} {cause}"));
    }
}

/// Whether a herdr failure was stamped less than `within` seconds before
/// `now`: the launches that follow in the same tick skip herdr at once
/// (fleet-orchestrator t38), so a hung herdr costs the tick one wait.
pub fn skip_stamped(watch_dir: &Path, now: i64, within: i64) -> bool {
    std::fs::read_to_string(watch_dir.join("herdr-skip"))
        .ok()
        .and_then(|at| at.trim().parse::<i64>().ok())
        .is_some_and(|at| (0..within).contains(&(now - at)))
}

/// Stamps a herdr failure at `now`.
pub fn stamp_skip(watch_dir: &Path, now: i64) {
    let _ = std::fs::create_dir_all(watch_dir);
    let _ = std::fs::write(watch_dir.join("herdr-skip"), now.to_string());
}
