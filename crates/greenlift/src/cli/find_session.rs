//! `greenlift find-session`: the sessions whose state file names a given name
//! (fleet-orchestrator t54).

use super::ctx::out_line;
use super::outcome::CliError;
use super::outcome::CliOutcome;
use super::programme::Format;
use greenlift_core::paths;
use greenlift_programme::programme::session_state;

/// Tab, newline and carriage return in a name, written as their escapes, so
/// one match stays one line.
fn escaped_name(name: &str) -> String {
    name.replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

/// `greenlift find-session`: the sessions whose state file names `name`.
pub(crate) fn find_session_command(name: &str, format: Format) -> Result<CliOutcome, CliError> {
    let state_dir = paths::state_dir().map_err(CliError::Home)?;
    let found = session_state::find_by_name(&state_dir, name);
    if found.is_empty() {
        eprintln!(
            "greenlift find-session: no session named {name:?} in {}",
            session_state::dir(&state_dir).display()
        );
        return Ok(CliOutcome::UnknownRun);
    }
    if found.len() > 1 {
        eprintln!(
            "greenlift find-session: {} sessions are named {name:?}; a session not ended comes first, then the newest",
            found.len()
        );
    }
    for named in &found {
        let ended_at = Some(&named.record)
            .filter(|record| record.is_ended())
            .and_then(|record| chrono::DateTime::from_timestamp(record.at, 0))
            .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
        if format == Format::Json {
            out_line!(
                "{}",
                serde_json::json!({
                    "name": named.record.name,
                    "id": named.session,
                    "state": named.record.state,
                    "ended_at": ended_at,
                })
            );
        } else {
            out_line!(
                "{}\t{}\t{}\t{}",
                escaped_name(named.record.name.as_deref().unwrap_or(name)),
                named.session,
                named.record.state,
                ended_at.unwrap_or_default()
            );
        }
    }
    Ok(CliOutcome::Accepted)
}
