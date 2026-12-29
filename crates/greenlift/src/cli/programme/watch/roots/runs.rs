//! Starting the runs a tick owes.

use super::resume::{candidates, given_up_hint, resolve_wait_model, Candidate, Purpose};
use super::{pass_failed, say_once, signalled, Judged, Relay, RootTick};
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::drive::{self, Entry, RunState, Store};
use greenlift_programme::programme::launch::{self as session, record, Launch};
use greenlift_programme::programme::watch::resume::Action;
use std::path::Path;

/// The relay starts and wait runs, under the root store's lock and caps.
pub(super) fn start_runs(pass: &RootTick<'_>, judged: &[Judged], relays: &[Relay]) -> Vec<Action> {
    let (mut candidates, mut actions) = candidates(pass, judged, relays);
    // A bad model setting is said once and holds back only the wait runs.
    // (A run id that cannot be drawn fails per candidate, deliberately: it
    // is retried like a spawn.)
    let wait_model = resolve_wait_model(pass, &candidates).unwrap_or_else(|error| {
        actions.push(pass_failed(format!("no model for the wait runs: {error}")));
        candidates.retain(|candidate| matches!(candidate.purpose, Purpose::Relay));
        None
    });
    if candidates.is_empty() {
        // Nothing capped this pass: a cap that comes back is said again.
        say_once(pass.state_dir, "capped.txt", &[], "");
        return actions;
    }
    let store_dir = drive::roots_dir(pass.state_dir);
    let lock = std::fs::create_dir_all(&store_dir)
        .and_then(|()| LockFile::try_acquire_private(&store_dir.join("store.lock")));
    let _lock = match lock {
        Ok(Some(lock)) => lock,
        Ok(None) => return actions, // another tick holds the store: it acts
        Err(error) => {
            actions.push(pass_failed(format!("the root store lock: {error}")));
            return actions;
        }
    };
    let store_path = store_dir.join("events.json");
    let mut store = match Store::read(&store_path) {
        Ok(store) => store,
        Err(error) => {
            actions.push(pass_failed(format!("{}: {error}", store_path.display())));
            return actions;
        }
    };
    let mut started = 0usize;
    let mut capped = Vec::new();
    for candidate in candidates {
        if signalled() {
            // `capped.txt` keeps the last whole pass's lines.
            return actions;
        }
        let attempts = match store.events.get_mut(&candidate.key) {
            None => 1,
            // A spawn that failed left its key pending with no pid.
            Some(entry) if entry.state == RunState::Pending && entry.pid.is_none() => {
                if entry.attempts < drive::MAX_ATTEMPTS {
                    entry.attempts + 1
                } else {
                    if !entry.failed_said {
                        entry.failed_said = true;
                        actions.push(Action::Failed {
                            session: candidate.session.clone(),
                            why: format!(
                                "its {} run failed to start {} times; nothing starts it again",
                                candidate.event_kind().word(),
                                entry.attempts
                            ),
                            next: given_up_hint(&candidate),
                        });
                        if let Err(error) = store.write(&store_path) {
                            actions.push(pass_failed(format!("{}: {error}", store_path.display())));
                        }
                    }
                    continue;
                }
            }
            Some(_) => continue,
        };
        if started >= candidate.event_kind().runs_per_pass()
            || drive::runs_in_day(&store.events, pass.now, candidate.event_kind())
                >= candidate.event_kind().runs_per_day()
        {
            capped.push(format!(
                "held back {} run for {}: over the run cap",
                candidate.event_kind().word(),
                candidate.session
            ));
            continue;
        }
        let model = match candidate.purpose {
            // Claude's default, unless the budget moves every model.
            Purpose::Relay => super::super::actor::driver_model(pass.budget_step),
            Purpose::Wait { .. } => wait_model.clone(),
        };
        let (action, spawned) =
            start_one(pass, &mut store, &store_path, &candidate, attempts, model);
        if spawned {
            started += 1;
        }
        actions.push(action);
    }
    say_once(pass.state_dir, "capped.txt", &capped, "");
    actions
}

/// Writes the candidate's key `pending` (counting this attempt), then
/// spawns its run. Returns the action, and whether a run was spawned.
fn start_one(
    pass: &RootTick<'_>,
    store: &mut Store,
    store_path: &Path,
    candidate: &Candidate,
    attempts: u32,
    model: Option<String>,
) -> (Action, bool) {
    let failed = |why: String| {
        let action = Action::Failed {
            session: candidate.session.clone(),
            why,
            next: "retried next tick".into(),
        };
        (action, false)
    };
    let run = match session::new_session_id() {
        Ok(run) => run,
        Err(error) => return failed(error.to_string()),
    };
    let earlier = store
        .events
        .get(&candidate.key)
        .map(|entry| entry.earlier.clone())
        .unwrap_or_default();
    store.events.insert(
        candidate.key.clone(),
        Entry {
            attempts,
            earlier,
            ..Entry::pending(run.clone(), candidate.event_kind(), None, pass.now)
        },
    );
    if let Err(error) = store.write(store_path) {
        return failed(error.to_string());
    }
    let runs = drive::roots_dir(pass.state_dir).join("runs");
    if let Err(error) = std::fs::create_dir_all(&runs) {
        return failed(error.to_string());
    }
    let launch = Launch {
        session: run.clone(),
        driver: run.clone(),
        name: format!("root/{}", candidate.event_kind().word()),
        cwd: candidate.cwd.clone(),
        brief: candidate.brief.clone(),
        model,
        // No greenlift tier cap, as for t27's event runs.
        budget_cap: None,
        permission_mode: "bypassPermissions".into(),
        result_file: record::result_path(&runs, &run),
        grant: None,
    };
    let running = match pass.launcher.start(&launch) {
        Ok(running) => running,
        // The key stays pending with no pid: the next tick tries again
        // while attempts are left.
        Err(error) => return failed(error.to_string()),
    };
    if let Some(entry) = store.events.get_mut(&candidate.key) {
        entry.state = RunState::Started;
        entry.pid = running.pid();
        entry.process_start = entry.pid.and_then(greenlift_core::procs::start_time);
    }
    // Written twice at most: a run that started but reads pending would be
    // started again by the next tick.
    if let Err(error) = store.write(store_path).or_else(|_| store.write(store_path)) {
        let action = Action::Failed {
            session: candidate.session.clone(),
            why: format!("run {run} started but was not recorded: {error}"),
            next: format!(
                "the next tick may start a second run; set {:?} to \"started\" in {}",
                candidate.key,
                store_path.display()
            ),
        };
        return (action, true);
    }
    let action = match &candidate.purpose {
        Purpose::Wait { kind } => Action::Handed {
            session: candidate.session.clone(),
            kind: kind.clone(),
            run,
        },
        Purpose::Relay => Action::Relayed {
            session: candidate.session.clone(),
            run,
            cwd: candidate.cwd.clone(),
        },
    };
    (action, true)
}
