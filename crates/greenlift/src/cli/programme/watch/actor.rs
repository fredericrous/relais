//! The actor the watch resumes sessions through.

use super::super::super::ctx::shared_state;
use super::super::{now_unix, CliError};
use super::{
    observe, skip_reason, watched_now, Dead, Host, Programme, Row, Scope, RESUME_PERMISSION_MODE,
};
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::launch::{Resume, Resumer};
use greenlift_programme::programme::load;
use greenlift_programme::programme::watch;
use greenlift_programme::programme::watch::resume::{self as rules, Action, Decision};
use std::path::{Path, PathBuf};

/// What a tick acts with.
pub(super) struct Actor<'a> {
    /// The bound on the git processes this tick runs.
    pub(super) gate: &'a greenlift_programme::programme::gitgate::Gate,
    pub(super) store: &'a claim::Store,
    pub(super) host: &'a Host,
    pub(super) resumer: &'a dyn Resumer,
    pub(super) scope: Scope,
    pub(super) programmes: &'a [Programme],
    pub(super) watch: &'a Path,
    pub(super) end_dead: bool,
    pub(super) resume: bool,
    /// The kill switch is in place (t23): a dead driver is freed, not resumed.
    pub(super) stopped: bool,
    /// The day's budget step (t28): from 95% a driver resumes on sonnet.
    pub(super) budget_step: greenlift_programme::programme::budget::Step,
    /// The paused programmes among those a dead session holds claims in,
    /// resolved once per tick, the first time a resume needs them.
    pub(super) paused: std::cell::OnceCell<std::collections::BTreeSet<(String, String)>>,
}

/// The `(repo_key, slug)` of each of `wanted` whose map's pause holds today.
/// A claim names its map's repository, so only that repository is read. A
/// programme that cannot be read is held, as an unreadable `until` is, and
/// the cause goes to stderr; a claim that names no repository is not.
fn paused_among(
    gate: &greenlift_programme::programme::gitgate::Gate,
    store: &claim::Store,
    wanted: &[&claim::ClaimKey],
) -> std::collections::BTreeSet<(String, String)> {
    use greenlift_programme::programme::claim::ClaimRecord;
    let today = chrono::Local::now().date_naive();
    let mut paused = std::collections::BTreeSet::new();
    for key in wanted {
        let held = || {
            let records = store.records(key).map_err(|e| e.to_string())?;
            let repo = records.values().find_map(|record| match record {
                ClaimRecord::Parsed(claim) if !claim.repo.is_empty() => {
                    Some(PathBuf::from(&claim.repo))
                }
                ClaimRecord::Parsed(_) | ClaimRecord::Unparsed { .. } => None,
            });
            let Some(repo) = repo else {
                return Ok(false);
            };
            let listed = load::programmes_of(gate, &repo).map_err(|e| e.to_string())?;
            let Some(found) = listed.found.iter().find(|found| found.slug == key.slug) else {
                return Err(format!("{} has no {}", repo.display(), key.slug));
            };
            let programme = found.load(gate).map_err(|e| e.to_string())?;
            Ok::<bool, String>(programme.paused(gate, today).is_some())
        };
        match held() {
            Ok(false) => {}
            Ok(true) => {
                paused.insert((key.repo_key.clone(), key.slug.clone()));
            }
            Err(why) => {
                // A read a signal stopped says nothing: the watch acts on none.
                if greenlift_core::procs::interrupt::pending().is_none() {
                    crate::cli::ctx::say(format_args!(
                        "greenlift: {}: cannot tell whether it is paused ({why}); held",
                        key.slug
                    ));
                }
                paused.insert((key.repo_key.clone(), key.slug.clone()));
            }
        }
    }
    paused
}

/// The model a dead driver resumes on: its own below 95% of the budget,
/// else the cheaper one. A driver holds claims across programmes, so no
/// one map's override applies to it; the overrides hold its tickets and
/// their event runs back.
pub(super) fn driver_model(step: greenlift_programme::programme::budget::Step) -> Option<String> {
    use greenlift_programme::programme::budget;
    step.moves_all()
        .then(|| budget::moved_model(step, budget::DEFAULT_MODEL, &budget::Resolved::default()).0)
}

impl Actor<'_> {
    /// Whether the dead session holds claims in a paused programme.
    fn in_paused_programme(&self, dead: &Dead) -> bool {
        let paused = self.paused.get_or_init(|| {
            let wanted: Vec<&claim::ClaimKey> =
                self.programmes.iter().map(|one| &one.key).collect();
            paused_among(self.gate, self.store, &wanted)
        });
        dead.seen.iter().any(|(at, _)| {
            let key = &self.programmes[*at].key;
            paused.contains(&(key.repo_key.clone(), key.slug.clone()))
        })
    }

    /// The actions taken on one dead session: a resume for a driver under
    /// `--resume`, a free under `--end-dead` otherwise, or after the
    /// watcher gave up on the driver, found nowhere to resume it, or was
    /// told not to.
    pub(super) fn act(&self, dead: &Dead) -> Result<Vec<Action>, CliError> {
        let mut actions = Vec::new();
        let paused = self.resume && self.in_paused_programme(dead);
        // A signal stops the pause reads' git (t60), so "paused" may be a
        // read that never ran: act on nothing, the next tick sees the claims.
        if greenlift_core::procs::interrupt::pending().is_some() {
            return Ok(actions);
        }
        if paused {
            // Nothing is resumed; a dead session's claims are still freed.
            actions.push(Action::Paused {
                session: dead.session.clone(),
            });
        }
        let free = if !paused
            && self.resume
            && dead.driver
            && watch::is_uuid(&dead.session)
            && !self.stopped
        {
            let (taken, free) = self.resume_driver(dead)?;
            actions.extend(taken);
            free
        } else {
            true
        };
        if free && self.end_dead {
            actions.extend(self.free(dead)?);
        }
        Ok(actions)
    }

    /// The command that runs this tick again, with the flags it was given.
    pub(super) fn retry(&self) -> String {
        let mut command = match (self.scope, self.programmes) {
            (Scope::One, [one]) => format!("retry: greenlift programme watch {}", one.slug),
            (Scope::One, _) | (Scope::All, _) => {
                "retry: greenlift programme watch --all".to_string()
            }
        };
        if self.end_dead {
            command.push_str(" --end-dead");
        }
        if self.resume {
            command.push_str(" --resume");
        }
        command
    }

    /// The session's row in the first programme it was listed in, read
    /// again now.
    fn again(&self, dead: &Dead) -> Result<Option<Row>, CliError> {
        let now = now_unix();
        let programme = &self.programmes[dead.seen[0].0];
        Ok(watched_now(self.store, &programme.key, now)?
            .into_iter()
            .find(|watched| watched.session == dead.session)
            .map(|watched| observe(self.host, self.store, watched, now)))
    }

    /// Frees a dead session's claims, as the SessionEnd hook frees: in
    /// every programme it holds, within the hook's deadline, one line per
    /// outcome as `watch --end-dead` has always printed them. The evidence
    /// is read again just before: a session resumed since the listing is
    /// not freed. One resumed between this read and the free's lock still
    /// loses its claims; the window is this one session's read, and its
    /// next claim takes them back.
    fn free(&self, dead: &Dead) -> Result<Vec<Action>, CliError> {
        let session = dead.session.clone();
        if let Some(why) = skip_reason(self.again(dead)?.as_ref()) {
            return Ok(vec![Action::Skipped { session, why }]);
        }
        let shared = shared_state()?;
        let pass = greenlift::shared_state::node::end_session(
            &shared,
            self.store,
            &session,
            now_unix(),
            Some(greenlift::hook::respond::SHARED_CLAIM_DEADLINE),
        );
        let failed = |why: String| Action::Failed {
            session: session.clone(),
            why,
            next: self.retry(),
        };
        let mut actions = Vec::new();
        if let Err(error) = &pass.shared {
            actions.push(failed(format!("shared claims: {error}")));
        }
        match pass.local {
            Ok(local) if !local.failures.is_empty() => {
                actions.extend(local.failure_lines().into_iter().map(failed));
            }
            Ok(local) if local.skipped > 0 => actions.push(Action::LockBusy {
                session: session.clone(),
            }),
            Ok(local) => actions.push(Action::Freed {
                session: session.clone(),
                claims: local.done,
            }),
            Err(error) => actions.push(failed(error.to_string())),
        }
        Ok(actions)
    }

    /// Resumes a dead driver when its stamp allows, under the stamp's lock.
    /// Returns the actions and whether its claims are to be freed now (the
    /// person opted it out, the watcher gave up, or there is nothing to
    /// resume it from or in).
    fn resume_driver(&self, dead: &Dead) -> Result<(Vec<Action>, bool), CliError> {
        let session = dead.session.clone();
        let operational = |cause: std::io::Error| CliError::Operational {
            operation: "programme watch: the resume stamp",
            cause: Box::new(cause),
        };
        let lock_file = rules::lock_path(self.watch, &session);
        if let Some(dir) = lock_file.parent() {
            std::fs::create_dir_all(dir).map_err(operational)?;
        }
        let Some(_lock) = LockFile::try_acquire_private(&lock_file).map_err(operational)? else {
            return Ok((vec![Action::Busy { session }], false));
        };
        // Read again under the lock: a driver another run resumed a moment
        // ago runs again, and is not resumed twice.
        if let Some(why) = skip_reason(self.again(dead)?.as_ref()) {
            return Ok((vec![Action::Skipped { session, why }], false));
        }
        if rules::opt_out_path(self.watch, &session).exists() {
            // Not resumed; a dead driver's claims are freed as any dead
            // session's, so the opt-out is said once.
            // Said (and logged) only when it frees: under `--resume` alone it
            // would repeat every tick.
            let said = if self.end_dead {
                vec![Action::OptedOut { session }]
            } else {
                Vec::new()
            };
            return Ok((said, self.end_dead));
        }
        let stamp_file = rules::stamp_path(self.watch, &session);
        let stamp = rules::read_stamp(&stamp_file);
        let now = now_unix();
        match rules::decide(stamp.as_ref(), now) {
            Decision::Waiting { minutes } => {
                Ok((vec![Action::Waiting { session, minutes }], false))
            }
            Decision::GaveUp { stamp } if stamp.gave_up_at.is_some() => {
                // Said already; free again while it still holds tickets (a
                // free that failed on the first tick is retried).
                Ok((Vec::new(), dead.holds_tickets()))
            }
            Decision::GaveUp { mut stamp } => {
                // The pager's line before the stamp: a failed append leaves
                // `gave_up_at` unset, and the next tick tries again.
                self.append_given_up(dead).map_err(operational)?;
                stamp.gave_up_at = Some(now);
                rules::write_stamp(&stamp_file, &stamp).map_err(operational)?;
                Ok((vec![Action::GaveUp { session }], true))
            }
            Decision::Resume => {
                // Written before the spawn: a crash after it cannot resume
                // twice, and an attempt that then fails keeps its count.
                rules::write_stamp(&stamp_file, &rules::resumed(stamp.as_ref(), now))
                    .map_err(operational)?;
                Ok(self.spawn(dead, now))
            }
        }
    }

    /// Appends the `session_given_up` line `programme notify` pages.
    fn append_given_up(&self, dead: &Dead) -> std::io::Result<()> {
        let slugs: Vec<&str> = dead
            .seen
            .iter()
            .map(|(programme, _)| self.programmes[*programme].slug.as_str())
            .collect();
        let line = serde_json::json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "session_given_up",
            "source": "watch",
            "session": dead.session,
            "programmes": slugs,
            "reason": format!("resumed {} times in 24 h", rules::MAX_RESUMES),
        });
        // `<state>/watch` is the watcher's directory: its parent is the state.
        let Some(state_dir) = self.watch.parent() else {
            return Err(std::io::Error::other(format!(
                "{} has no parent state directory",
                self.watch.display()
            )));
        };
        greenlift_programme::programme::orchestrator::append_json(state_dir, &line)
    }

    /// Starts the resume of a dead driver whose stamp allowed it.
    fn spawn(&self, dead: &Dead, now: i64) -> (Vec<Action>, bool) {
        let session = dead.session.clone();
        let next = format!("resume it with: claude --resume {session}");
        let Some(transcript) = self.host.transcript(&session) else {
            // Killed before Claude Code wrote its transcript: there is no
            // conversation to resume (measured 2026-12-03: `claude
            // --resume` answers "No conversation found" and exits 1).
            let failed = Action::Failed {
                session,
                why: "no transcript to resume".into(),
                next: "its claims are freed with --end-dead".into(),
            };
            return (vec![failed], true);
        };
        let Some(cwd) = self.host.cwd(&session, &transcript) else {
            let failed = Action::Failed {
                session,
                why: "no working directory".into(),
                next,
            };
            return (vec![failed], true);
        };
        let slugs: Vec<String> = dead
            .seen
            .iter()
            .map(|(programme, _)| self.programmes[*programme].slug.clone())
            .collect();
        let resume = Resume {
            session: session.clone(),
            cwd: cwd.clone(),
            prompt: rules::prompt(&slugs, now),
            permission_mode: RESUME_PERMISSION_MODE.into(),
            output_stem: rules::resumes_dir(self.watch).join(format!("{session}-{now}")),
            model: driver_model(self.budget_step),
        };
        if let Err(error) = std::fs::create_dir_all(rules::resumes_dir(self.watch)) {
            let failed = Action::Failed {
                session,
                why: error.to_string(),
                next,
            };
            return (vec![failed], false);
        }
        let action = match self.resumer.resume(&resume) {
            Ok(pid) => {
                // A viewer for the person; the action is already decided.
                super::super::launch::open_resumed_viewer(
                    &super::super::launch::ResumedView {
                        role: super::super::launch::ResumedRole::Driver,
                        session: &session,
                        cwd: &cwd,
                        exit_file: &resume.files()[2],
                        pid,
                    },
                    self.watch,
                );
                Action::Resumed {
                    session,
                    slugs,
                    pid,
                    cwd,
                }
            }
            Err(error) => Action::Failed {
                session,
                why: error.to_string(),
                next,
            },
        };
        (vec![action], false)
    }
}
