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

fn holder_label(holder: &claim::Holder) -> String {
    match holder {
        claim::Holder::Session { kind, .. } => format!("{} ({})", holder.short(), kind.as_str()),
        claim::Holder::Unreadable => holder.short(),
    }
}

fn short(session: &str) -> String {
    session.chars().take(8).collect()
}

/// The ticket being launched, with what every step needs.
struct Target<'a> {
    slug: &'a str,
    id: &'a str,
    repo: String,
    driver: String,
    store: claim::Store,
    state: claim::ProgrammeState,
    /// The command that retries this launch.
    retry: String,
    /// The command that claims the ticket for the driver again.
    reclaim: String,
}

impl Target<'_> {
    fn not_claimed(&self) -> CliOutcome {
        eprintln!(
            "relais: {} {} {} is not claimed; the driver {} must claim it first",
            self.repo,
            self.slug,
            self.id,
            short(&self.driver)
        );
        eprintln!("next: {}", self.reclaim);
        CliOutcome::Blocked
    }

    fn held_by(&self, holder: &str) -> CliOutcome {
        eprintln!(
            "relais: {} {} {} is held by {holder}, not the driver {}",
            self.repo,
            self.slug,
            self.id,
            short(&self.driver)
        );
        CliOutcome::Blocked
    }

    /// Deletes `session`'s claim on the ticket, best effort: whether one
    /// was released. A failure is one stderr line; the claim then ends at
    /// its hold.
    fn release(&self, session: &str, now: i64) -> bool {
        let released = self
            .store
            .lock(&self.state.key, claim::LOCK_WAIT, now)
            .and_then(|lock| lock.release(self.id, session, now));
        match released {
            Ok(claim::Released::Released) => true,
            Ok(_) => false,
            Err(error) => {
                eprintln!("relais: warning: could not release the claim of {session}: {error}");
                false
            }
        }
    }
}

pub(crate) fn launch_command(args: &LaunchArgs<'_>) -> Result<CliOutcome, CliError> {
    let driver = writing_session(args.driver).map_err(|error| match error {
        CliError::Usage { .. } => CliError::Usage {
            detail: "no driver session id: pass --driver <id>, or set RELAIS_SESSION_ID or CLAUDE_CODE_SESSION_ID".to_string(),
        },
        other => other,
    })?;
    let (slug, id, dir) = (args.slug, args.id, args.dir);
    let store = claim_store()?;
    let now = now_unix();
    let Loaded {
        state,
        dir: programme_dir,
        ..
    } = claim_target(slug, dir, &store, now)?;
    if !state.open.contains_key(id) {
        return Err(CliError::Usage {
            detail: format!(
                "{} {slug} {id}: no open ticket\nsee: relais programme show {}",
                state.repo,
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
    let target = Target {
        slug,
        id,
        repo: state.repo.clone(),
        retry: format!(
            "relais programme launch {slug} {id}{} --driver {driver}",
            dir_argument(dir)
        ),
        reclaim: format!(
            "relais programme claim {slug} {id}{} --session {driver}",
            dir_argument(dir)
        ),
        driver,
        store,
        state,
    };
    if let Some(refused) = drivers_claim(&target, now)? {
        return Ok(refused);
    }
    let session_id = match hand_over(&target, now)? {
        Ok(session_id) => session_id,
        Err(refused) => return Ok(refused),
    };
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let launch = Launch {
        session: session_id.clone(),
        driver: target.driver.clone(),
        name: format!("{slug}/{id}"),
        cwd: programme.repo_dir.clone(),
        brief: session::brief(&BriefFacts {
            repo_path: &programme.repo_dir,
            slug,
            id,
            kind,
            session: &session_id,
            driver: &target.driver,
        }),
        model: args.model.map(str::to_string),
        permission_mode: args.permission_mode.to_string(),
        result_file: state_dir
            .join("launches")
            .join(format!("{session_id}.json")),
    };
    run(&target, &launch, args.format, now)
}

/// `None` when the ticket's live claim is the driver's `work` claim; else
/// the refusal, already said on stderr.
fn drivers_claim(target: &Target<'_>, now: i64) -> Result<Option<CliOutcome>, CliError> {
    let holder = match target.store.lock(&target.state.key, claim::LOCK_WAIT, now) {
        Ok(_lock) => {
            let holds = target
                .store
                .holds(&target.state.key, now)
                .map_err(claim_io)?;
            holds.get(target.id).map(|hold| hold.holder.clone())
        }
        Err(error) => return claim_outcome(error, &target.retry).map(Some),
    };
    Ok(match holder {
        None => Some(target.not_claimed()),
        Some(claim::Holder::Session {
            id: holder,
            kind: claim::Kind::Work,
        }) if holder == target.driver => None,
        Some(other) => Some(target.held_by(&holder_label(&other))),
    })
}

/// Hands the driver's claim to a fresh session id: the id, or the refusal
/// already said on stderr.
fn hand_over(target: &Target<'_>, now: i64) -> Result<Result<String, CliOutcome>, CliError> {
    let session_id = session::new_session_id().map_err(|cause| CliError::Operational {
        operation: "programme launch: a session id",
        cause: Box::new(cause),
    })?;
    let shared = super::super::ctx::shared_state()?;
    let take = |session: &str| {
        take_ticket(
            &*shared,
            &target.store,
            &target.state,
            target.id,
            session,
            claim::Contest::Steal,
            now,
        )
    };
    let from = match take(&session_id)? {
        Err(error) => return claim_outcome(error, &target.retry).map(Err),
        Ok(claim::Taken::Claimed { from, .. }) => from,
        Ok(claim::Taken::Refused { holder, .. }) => {
            return Ok(Err(target.held_by(&holder_label(&holder))))
        }
    };
    Ok(match handover_check(from.as_ref(), &target.driver) {
        Handover::FromDriver => Ok(session_id),
        Handover::TakeBack(previous) => {
            // Another session claimed between the check and the handover:
            // the ticket goes back to it, and nothing is launched.
            if let Err(error) = take(&previous)? {
                eprintln!(
                    "relais: could not give {} {} {} back to {}: {error}",
                    target.repo,
                    target.slug,
                    target.id,
                    short(&previous)
                );
            }
            Err(target.held_by(&short(&previous)))
        }
        Handover::Vanished => {
            target.release(&session_id, now);
            Err(target.not_claimed())
        }
    })
}

/// Starts the session, waits for it, and says how it ended.
fn run(
    target: &Target<'_>,
    launch: &Launch,
    format: Format,
    now: i64,
) -> Result<CliOutcome, CliError> {
    let (slug, id, session_id) = (target.slug, target.id, &launch.session);
    let launcher = ClaudeCode::from_environment();
    eprintln!(
        "relais: launching {} {slug} {id} as session {session_id}; result in {}",
        target.repo,
        launch.result_file.display()
    );
    let mut running = match launcher.start(launch) {
        Ok(running) => running,
        Err(error) => {
            target.release(session_id, now);
            eprintln!(
                "relais: could not start {}: {error}; the claim was released",
                launcher.program.display()
            );
            eprintln!("next: {}", target.reclaim);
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
    let mut read = session::read_result(&bytes, session_id);
    if ended.exit != 0 && read.report.is_some() {
        read.report = None;
        read.problem = Some(format!("the session exited {}", ended.exit));
    }
    if target.release(session_id, now_unix()) {
        eprintln!("relais: released leftover claim {session_id}");
    }
    print_end(target, launch, format, ended.exit, read)
}

/// Prints the session's end on stdout, and on stderr what to do when it
/// left no report.
fn print_end(
    target: &Target<'_>,
    launch: &Launch,
    format: Format,
    exit: i32,
    read: session::Read,
) -> Result<CliOutcome, CliError> {
    let (slug, id, session_id) = (target.slug, target.id, &launch.session);
    match format {
        Format::Json => {
            let report = read
                .report
                .as_ref()
                .map(|report| json!({"kind": report.kind.as_str(), "text": report.text}));
            let line = json!({
                "repo": target.repo,
                "slug": slug,
                "ticket": id,
                "session": session_id,
                "driver": target.driver,
                "exit": exit,
                "report": report,
                "result": read.result,
            });
            print_stdout(&format!("{line}\n"))?;
        }
        Format::Text => {
            let tail = match &read.report {
                Some(report) => report.text.clone(),
                None => format!("ended without a report (exit {exit})"),
            };
            print_stdout(&format!("{slug} {id} {session_id}: {tail}\n"))?;
        }
    }
    if read.report.is_some() {
        return Ok(CliOutcome::Accepted);
    }
    let why = read
        .problem
        .unwrap_or_else(|| format!("the session exited {exit}"));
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
