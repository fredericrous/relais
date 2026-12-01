//! `relais programme launch`: hand a driver's claim on a ticket to a fresh
//! session id and run the ticket there as an independent session
//! (drive-only t05). The session's start, its brief and how its result is
//! read live in [`relais::programme::launch`]; this file holds the claim
//! steps and what the command prints.

use std::path::Path;

use relais::programme::claim;
use relais::programme::launch::{
    self as session, BriefFacts, ClaudeCode, Launch, Launcher, HEARTBEAT,
};
use serde_json::json;

use super::{
    claim_io, claim_outcome, claim_store, claim_target, dir_argument, now_unix, print_stdout,
    programme_error, resolve_dir, take_ticket, writing_session, CliError, CliOutcome, Fetch,
    Format, Loaded,
};

/// What `launch` was asked for.
pub(crate) struct LaunchArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) id: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) driver: Option<&'a str>,
    pub(crate) model: Option<&'a str>,
    pub(crate) permission_mode: &'a str,
    pub(crate) format: Format,
}

/// Whether the ticket's live claim is the driver's `work` claim, and if not
/// what holds it.
enum Standing {
    Drivers,
    Unclaimed,
    Other(claim::Holder),
}

fn holder_label(holder: &claim::Holder) -> String {
    match holder {
        claim::Holder::Session { kind, .. } => format!("{} ({})", holder.short(), kind.as_str()),
        claim::Holder::Unreadable => holder.short(),
    }
}

fn short(session: &str) -> String {
    session.chars().take(8).collect()
}

pub(crate) fn launch_command(args: &LaunchArgs<'_>) -> Result<CliOutcome, CliError> {
    let LaunchArgs {
        slug,
        id,
        dir,
        driver,
        ..
    } = *args;
    let driver = writing_session(driver).map_err(|error| match error {
        CliError::Usage { .. } => CliError::Usage {
            detail: "no driver session id: pass --driver <id>, or set RELAIS_SESSION_ID or CLAUDE_CODE_SESSION_ID".to_string(),
        },
        other => other,
    })?;
    let store = claim_store()?;
    let now = now_unix();
    let Loaded {
        state,
        dir: programme_dir,
        ..
    } = claim_target(slug, dir, &store, now)?;
    let repo = state.repo.clone();
    if !state.open.contains_key(id) {
        return Err(CliError::Usage {
            detail: format!(
                "{repo} {slug} {id}: no open ticket\nsee: relais programme show {}",
                super::shell_quote(&programme_dir.to_string_lossy())
            ),
        });
    }
    let programme = resolve_dir(&programme_dir, Fetch::LastFetch)?
        .load()
        .map_err(programme_error)?;
    let kind = programme
        .tickets
        .get(id)
        .map_or("task", |ticket| ticket.kind.as_str());
    let retry = format!(
        "relais programme launch {slug} {id}{} --driver {driver}",
        dir_argument(dir)
    );
    let reclaim = format!(
        "relais programme claim {slug} {id}{} --session {driver}",
        dir_argument(dir)
    );

    // The claim must be the driver's.
    let standing = match store.lock(&state.key, claim::LOCK_WAIT, now) {
        Ok(_lock) => {
            let holds = store.holds(&state.key, now).map_err(claim_io)?;
            match holds.get(id).map(|hold| &hold.holder) {
                None => Standing::Unclaimed,
                Some(claim::Holder::Session {
                    id: holder,
                    kind: claim::Kind::Work,
                }) if *holder == driver => Standing::Drivers,
                Some(other) => Standing::Other(other.clone()),
            }
        }
        Err(error) => return claim_outcome(error, &retry),
    };
    match standing {
        Standing::Drivers => {}
        Standing::Unclaimed => {
            eprintln!(
                "relais: {repo} {slug} {id} is not claimed; the driver {} must claim it first",
                short(&driver)
            );
            eprintln!("next: {reclaim}");
            return Ok(CliOutcome::Blocked);
        }
        Standing::Other(holder) => {
            eprintln!(
                "relais: {repo} {slug} {id} is held by {}, not the driver {}",
                holder_label(&holder),
                short(&driver)
            );
            return Ok(CliOutcome::Blocked);
        }
    }

    // Hand it to a fresh session id.
    let session_id = session::new_session_id().map_err(|cause| CliError::Operational {
        operation: "programme launch: a session id",
        cause: Box::new(cause),
    })?;
    let shared = super::super::ctx::shared_state()?;
    let taken = take_ticket(
        &*shared,
        &store,
        &state,
        id,
        &session_id,
        claim::Contest::Steal,
        now,
    )?;
    let from = match taken {
        Err(error) => return claim_outcome(error, &retry),
        Ok(claim::Taken::Claimed { from, .. }) => from,
        Ok(claim::Taken::Refused { holder, .. }) => {
            eprintln!(
                "relais: {repo} {slug} {id} is held by {}, not the driver {}",
                holder_label(&holder),
                short(&driver)
            );
            return Ok(CliOutcome::Blocked);
        }
    };
    match handover_check(from.as_ref(), &driver) {
        Handover::FromDriver => {}
        Handover::TakeBack(previous) => {
            // Another session claimed between the check and the handover:
            // the ticket goes back to it, and nothing is launched.
            let back = take_ticket(
                &*shared,
                &store,
                &state,
                id,
                &previous,
                claim::Contest::Steal,
                now,
            )?;
            if let Err(error) = back {
                eprintln!(
                    "relais: could not give {repo} {slug} {id} back to {}: {error}",
                    short(&previous)
                );
            }
            eprintln!(
                "relais: {repo} {slug} {id} is held by {}, not the driver {}",
                short(&previous),
                short(&driver)
            );
            return Ok(CliOutcome::Blocked);
        }
        Handover::Vanished => {
            release(&store, &state, id, &session_id, now);
            eprintln!(
                "relais: {repo} {slug} {id} is not claimed; the driver {} must claim it first",
                short(&driver)
            );
            eprintln!("next: {reclaim}");
            return Ok(CliOutcome::Blocked);
        }
    }

    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let launch = Launch {
        session: session_id.clone(),
        driver: driver.clone(),
        name: format!("{slug}/{id}"),
        cwd: programme.repo_dir.clone(),
        brief: session::brief(&BriefFacts {
            repo_path: &programme.repo_dir,
            slug,
            id,
            kind,
            session: &session_id,
            driver: &driver,
        }),
        model: args.model.map(str::to_string),
        permission_mode: args.permission_mode.to_string(),
        result_file: state_dir
            .join("launches")
            .join(format!("{session_id}.json")),
    };
    let launcher = ClaudeCode::from_environment();
    eprintln!(
        "relais: launching {repo} {slug} {id} as session {session_id}; result in {}",
        launch.result_file.display()
    );
    let mut running = match launcher.start(&launch) {
        Ok(running) => running,
        Err(error) => {
            release(&store, &state, id, &session_id, now);
            eprintln!(
                "relais: could not start {}: {error}; the claim was released",
                launcher.program.display()
            );
            eprintln!("next: {reclaim}");
            return Ok(CliOutcome::OperationalFailure);
        }
    };
    let ended = session::wait(&mut *running, HEARTBEAT, &mut |waited| {
        eprintln!(
            "relais: still running {slug}/{id} ({} min)",
            waited.as_secs() / 60
        );
    })
    .map_err(|cause| CliError::Operational {
        operation: "programme launch: waiting for the session",
        cause: Box::new(cause),
    })?;

    let bytes = std::fs::read(&launch.result_file).unwrap_or_default();
    let mut read = session::read_result(&bytes, &session_id);
    if ended.exit != 0 && read.report.is_some() {
        read.report = None;
        read.problem = Some(format!("the session exited {}", ended.exit));
    }
    if release(&store, &state, id, &session_id, now_unix()) {
        eprintln!("relais: released leftover claim {session_id}");
    }

    let report_json = read
        .report
        .as_ref()
        .map(|report| json!({"kind": report.kind.as_str(), "text": report.text}));
    match args.format {
        Format::Json => {
            let line = json!({
                "repo": repo,
                "slug": slug,
                "ticket": id,
                "session": session_id,
                "driver": driver,
                "exit": ended.exit,
                "report": report_json,
                "result": read.result,
            });
            print_stdout(&format!("{line}\n"))?;
        }
        Format::Text => {
            let tail = match &read.report {
                Some(report) => report.text.clone(),
                None => format!("ended without a report (exit {})", ended.exit),
            };
            print_stdout(&format!("{slug} {id} {session_id}: {tail}\n"))?;
        }
    }
    match &read.report {
        Some(_) => Ok(CliOutcome::Accepted),
        None => {
            let why = read
                .problem
                .unwrap_or_else(|| format!("the session exited {}", ended.exit));
            eprintln!("relais: {slug}/{id} session {session_id} ended without a report: {why}");
            for line in session::tail_lines(read.result.as_deref().unwrap_or(""), 5) {
                eprintln!("  {line}");
            }
            eprintln!("next: claude --resume {session_id}");
            eprintln!(
                "next: check the branch prog/{slug}/{id} and its PR before the ticket is claimed again"
            );
            Ok(CliOutcome::Failed)
        }
    }
}

/// What the handover's previous holder says.
#[derive(Debug, PartialEq, Eq)]
enum Handover {
    /// The driver's claim moved: launch.
    FromDriver,
    /// Another session's claim was taken: give it back to that session.
    TakeBack(String),
    /// No claim was there any more.
    Vanished,
}

fn handover_check(from: Option<&claim::Holder>, driver: &str) -> Handover {
    match from {
        Some(claim::Holder::Session { id, .. }) if id == driver => Handover::FromDriver,
        Some(claim::Holder::Session { id, .. }) => Handover::TakeBack(id.clone()),
        Some(claim::Holder::Unreadable) | None => Handover::Vanished,
    }
}

/// Deletes `session`'s claim on `id`, best effort: whether one was
/// released. A failure is one stderr line; the claim then ends at its
/// hold.
fn release(
    store: &claim::Store,
    state: &claim::ProgrammeState,
    id: &str,
    session: &str,
    now: i64,
) -> bool {
    let released = store
        .lock(&state.key, claim::LOCK_WAIT, now)
        .and_then(|lock| lock.release(id, session, now));
    match released {
        Ok(claim::Released::Released) => true,
        Ok(_) => false,
        Err(error) => {
            eprintln!("relais: warning: could not release the claim of {session}: {error}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str) -> claim::Holder {
        claim::Holder::Session {
            id: id.to_string(),
            kind: claim::Kind::Work,
        }
    }

    #[test]
    fn a_handover_launches_only_from_the_driver() {
        assert_eq!(
            handover_check(Some(&session("d")), "d"),
            Handover::FromDriver
        );
        assert_eq!(
            handover_check(Some(&session("x")), "d"),
            Handover::TakeBack("x".to_string())
        );
        assert_eq!(handover_check(None, "d"), Handover::Vanished);
        assert_eq!(
            handover_check(Some(&claim::Holder::Unreadable), "d"),
            Handover::Vanished
        );
    }
}
