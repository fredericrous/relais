//! Resuming a dead session, and the candidates a tick starts.

use super::{resume_hint, roots_watch_dir, say_once, Judged, Relay, RootTick};
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::drive::{self, EventKind};
use greenlift_programme::programme::launch::Resume;
use greenlift_programme::programme::watch::resume::{self as rules, Action, Decision};
use greenlift_programme::programme::watch::roots::{self, Plan};
use std::path::{Path, PathBuf};

/// Resumes one dead detached root session on [`rules::ROOT_LADDER`], under
/// its stamp's lock.
pub(super) fn resume(pass: &RootTick<'_>, one: &Judged) -> Vec<Action> {
    let dir = roots_watch_dir(pass.state_dir).join("resumed");
    let session = one.session.clone();
    let cwd = one
        .record
        .cwd
        .as_deref()
        .map(PathBuf::from)
        .filter(|cwd| cwd.is_dir());
    let failed = |why: String| {
        vec![Action::Failed {
            session: session.clone(),
            why,
            next: resume_hint(&session, cwd.as_deref()),
        }]
    };
    if let Err(error) = std::fs::create_dir_all(&dir) {
        return failed(error.to_string());
    }
    let _lock = match LockFile::try_acquire_private(&dir.join(format!("{session}.lock"))) {
        Ok(Some(lock)) => lock,
        Ok(None) => return vec![Action::Busy { session }],
        Err(error) => return failed(error.to_string()),
    };
    let stamp_file = dir.join(&session);
    let stamp = rules::read_stamp(&stamp_file);
    match rules::decide_on(stamp.as_ref(), pass.now, &rules::ROOT_LADDER) {
        // A ladder step that waits says nothing: a line a minute would fill
        // the job's stderr.
        Decision::Waiting { .. } => Vec::new(),
        Decision::GaveUp { stamp } if stamp.gave_up_at.is_some() => Vec::new(),
        Decision::GaveUp { mut stamp } => {
            // The stamp first, so the give-up is never said twice; an
            // append that fails takes it back, so the next tick pages.
            let before = stamp;
            stamp.gave_up_at = Some(pass.now);
            if let Err(error) = rules::write_stamp(&stamp_file, &stamp) {
                return failed(error.to_string());
            }
            let mut actions = vec![Action::RootGaveUp {
                session: session.clone(),
                cwd: cwd.clone(),
            }];
            let reason = format!("resumed {} times", rules::ROOT_LADDER.len());
            if let Err(error) =
                greenlift_programme::programme::orchestrator::append_session_given_up(
                    pass.state_dir,
                    greenlift_programme::programme::orchestrator::GiveUpSource::Root,
                    &session,
                    &reason,
                )
            {
                let restored = rules::write_stamp(&stamp_file, &before);
                actions.extend(failed(match restored {
                    Ok(()) => format!("not paged, retried next tick: {error}"),
                    Err(again) => format!("not paged, and not retried: {error}; {again}"),
                }));
            }
            actions
        }
        Decision::Resume => {
            if let Err(error) =
                rules::write_stamp(&stamp_file, &rules::resumed(stamp.as_ref(), pass.now))
            {
                return failed(error.to_string());
            }
            spawn_resume(pass, &session, cwd)
        }
    }
}

fn spawn_resume(pass: &RootTick<'_>, session: &str, cwd: Option<PathBuf>) -> Vec<Action> {
    let failed = |why: &str, cwd: Option<&Path>| {
        vec![Action::Failed {
            session: session.to_string(),
            why: why.to_string(),
            next: resume_hint(session, cwd),
        }]
    };
    let Some(transcript) = pass.host.transcript(session) else {
        return failed("no transcript to resume", cwd.as_deref());
    };
    let Some(cwd) = cwd.or_else(|| pass.host.cwd(session, &transcript)) else {
        return failed("no working directory", None);
    };
    let outputs = rules::root_resumes_dir(&rules::watch_dir(pass.state_dir));
    if let Err(error) = std::fs::create_dir_all(&outputs) {
        return failed(&error.to_string(), Some(&cwd));
    }
    let resume = Resume {
        session: session.to_string(),
        cwd: cwd.clone(),
        prompt: roots::resume_prompt(pass.now),
        // The session's own model, unless the budget moves every model.
        model: super::super::actor::driver_model(pass.budget_step),
        permission_mode: "bypassPermissions".into(),
        output_stem: outputs.join(format!("{session}-{}", pass.now)),
    };
    match pass.resumer.resume(&resume) {
        Ok(pid) => {
            show_resume(pass, &resume, pid);
            vec![Action::RootResumed {
                session: session.to_string(),
                pid,
                cwd,
            }]
        }
        Err(error) => failed(&error.to_string(), Some(&cwd)),
    }
}

/// The viewer pane of a resumed root session, for the person; the action is
/// already decided, so a failure here changes nothing.
fn show_resume(pass: &RootTick<'_>, resume: &Resume, pid: u32) {
    crate::cli::programme::launch::open_resumed_viewer(
        &crate::cli::programme::launch::ResumedView {
            role: crate::cli::programme::launch::ResumedRole::Root,
            session: &resume.session,
            cwd: &resume.cwd,
            exit_file: &resume.files()[2],
            pid,
        },
        &rules::watch_dir(pass.state_dir),
    );
}

/// What a person does once a run is given up: a relay's line is run by
/// hand; a waiting session, still running, is answered where it runs.
pub(super) fn given_up_hint(candidate: &Candidate) -> String {
    let cwd = roots::shell_quote(&candidate.cwd.to_string_lossy());
    match candidate.purpose {
        Purpose::Relay => format!(
            "run the line by hand: cd {cwd} && claude -p {}",
            roots::shell_quote(&candidate.brief)
        ),
        Purpose::Wait { .. } => format!(
            "answer it by hand: it still waits in {cwd} (claude --resume {} once it ends)",
            candidate.session
        ),
    }
}

/// What a run is for.
pub(super) enum Purpose {
    /// A stuck relay's line, run as the prompt itself.
    Relay,
    /// A waiting session, handed to a model run.
    Wait { kind: String },
}

/// One run the root store may start.
pub(super) struct Candidate {
    pub(super) key: String,
    pub(super) purpose: Purpose,
    pub(super) session: String,
    pub(super) cwd: PathBuf,
    pub(super) brief: String,
}

impl Candidate {
    pub(super) fn event_kind(&self) -> EventKind {
        match self.purpose {
            Purpose::Relay => EventKind::Relay,
            Purpose::Wait { .. } => EventKind::Waiting,
        }
    }
}

/// The runs this tick may start (each stuck relay that is not a drive line,
/// then each wait), and the skips said once.
pub(super) fn candidates(
    pass: &RootTick<'_>,
    judged: &[Judged],
    relays: &[Relay],
) -> (Vec<Candidate>, Vec<Action>) {
    let mut found = Vec::new();
    let mut said = Vec::new();
    let mut unrunnable = Vec::new();
    for relay in relays {
        let key = roots::relay_key(&relay.session, relay.stuck.time_ms);
        if roots::is_drive_line(&relay.stuck.prompt) {
            if skip_once(pass.state_dir, &key) {
                said.push(Action::RelaySkipped {
                    session: relay.session.clone(),
                });
            }
            continue;
        }
        let Some(cwd) = relay
            .stuck
            .cwd
            .as_deref()
            .map(PathBuf::from)
            .filter(|cwd| cwd.is_dir())
        else {
            unrunnable.push(format!(
                "skipped relay {}: its directory is gone",
                relay.session
            ));
            continue;
        };
        found.push(Candidate {
            key,
            purpose: Purpose::Relay,
            session: relay.session.clone(),
            cwd,
            brief: relay.stuck.prompt.clone(),
        });
    }
    say_once(pass.state_dir, "unrunnable.txt", &unrunnable, "");
    for one in judged {
        let Plan::Hand { kind } = &one.plan else {
            continue;
        };
        let (Some(pid), Some(cwd)) = (
            one.record.pid,
            one.record
                .cwd
                .as_deref()
                .map(PathBuf::from)
                .filter(|cwd| cwd.is_dir()),
        ) else {
            continue;
        };
        let transcript = pass.host.transcript(&one.session);
        found.push(Candidate {
            key: roots::wait_key(&one.session, one.record.at),
            purpose: Purpose::Wait { kind: kind.clone() },
            session: one.session.clone(),
            brief: roots::wait_brief(
                &one.session,
                &cwd.to_string_lossy(),
                pid,
                one.record.proc_start.as_deref(),
                kind,
                transcript.as_deref(),
            ),
            cwd,
        });
    }
    (found, said)
}

/// Marks a drive line's relay key as said, outside the store so a skip
/// counts toward no cap and no spend. True when this call marked it.
fn skip_once(state_dir: &Path, key: &str) -> bool {
    let skipped = roots_watch_dir(state_dir).join("skipped");
    let marker = skipped.join(key.replace(':', "-"));
    if marker.exists() {
        return false;
    }
    match std::fs::create_dir_all(&skipped).and_then(|()| std::fs::write(&marker, "")) {
        Ok(()) => true,
        // Said again next tick, deliberately: a failure that lasts stays
        // in sight.
        Err(error) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: could not write {}: {error}",
                marker.display()
            ));
            true
        }
    }
}

/// The wait runs' model, resolved once (`None` with no wait run among the
/// candidates), or the bad setting's error.
pub(super) fn resolve_wait_model(
    pass: &RootTick<'_>,
    candidates: &[Candidate],
) -> Result<Option<String>, String> {
    let waits = candidates
        .iter()
        .any(|candidate| matches!(candidate.purpose, Purpose::Wait { .. }));
    if !waits {
        return Ok(None);
    }
    let env = |name: &str| std::env::var(name).ok();
    let model = drive::model_for(EventKind::Waiting, &env).map_err(|error| error.to_string())?;
    Ok(Some(
        budget::moved_model(pass.budget_step, &model, &budget::Resolved::default()).0,
    ))
}
