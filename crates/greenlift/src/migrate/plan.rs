//! What a migrate would take now, in order, and what stops it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::journal::{EntryState, Journal};
use super::{leftovers, refusal, steps, stray, Layout, Refusal, Sink, Step};

/// The checkouts whose refs move: every repository the ledger's runs name,
/// then each one given, one per git common directory, and the refusals
/// they raise. A path that no longer exists is skipped with a line.
pub(super) fn checkouts(
    ledger: &Path,
    repos: &[PathBuf],
    sink: &mut dyn Sink,
) -> (Vec<PathBuf>, Vec<Refusal>) {
    let mut refusals = Vec::new();
    let mut named: Vec<PathBuf> = Vec::new();
    if ledger.is_file() {
        match greenlift_ledger::Ledger::open_read_only(ledger).and_then(|l| l.repo_paths()) {
            Ok(paths) => named.extend(paths),
            Err(error) => refusals.push(refusal(
                format!("the ledger {} cannot be read ({error})", ledger.display()),
                "repair or restore it, then run `greenlift migrate`",
            )),
        }
    }
    named.extend(repos.iter().cloned());
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for path in named {
        if !path.exists() {
            sink.err(&format!(
                "greenlift migrate: skipped {}: it no longer exists",
                path.display()
            ));
            continue;
        }
        match steps::common_dir(&path) {
            // The common directory holds the refs every worktree of the
            // checkout shares, and outlives a task worktree's removal.
            Ok(common) => {
                if seen.insert(common.clone()) {
                    out.push(common);
                }
            }
            Err(error) => refusals.push(refusal(
                format!("{} cannot be read as a checkout ({error})", path.display()),
                "fix the checkout, or remove it",
            )),
        }
    }
    (out, refusals)
}

/// Which tool a state directory belongs to.
pub(super) struct Owner {
    tool: &'static str,
    socket: &'static str,
}

const RELAIS: Owner = Owner {
    tool: "relais",
    socket: steps::OLD_SOCKET,
};

pub(super) const GREENLIFT: Owner = Owner {
    tool: "greenlift",
    socket: "greenlift.sock",
};

/// The command that stops the orchestrator of `state`. relais's own state is
/// stopped by `greenlift` with the old directory named, because under brew the
/// `relais` copy is the greenlift binary and reads the new directory.
fn stop_command(tool: &str, state: &Path) -> String {
    tool_command(tool, state, "orchestrator stop")
}

/// `{tool} {subcommand}`, aimed at `state` when the tool is relais (see
/// `stop_command`).
fn tool_command(tool: &str, state: &Path, subcommand: &str) -> String {
    if tool == "relais" {
        format!(
            "GREENLIFT_STATE_DIR=\"{}\" greenlift {subcommand}",
            state.display()
        )
    } else {
        format!("{tool} {subcommand}")
    }
}

/// What may still be at work in a state directory: its orchestrator not
/// stopped, a run that is not over, a live claim, a socket that answers.
/// A launch holds its ticket's claim while it lives, and a host slot is
/// held only by a run that is not over, so both are covered. `retry` is
/// the command to run again once a refusal is fixed.
pub(super) fn at_work(state: &Path, owner: &Owner, retry: &str) -> Vec<Refusal> {
    let Owner { tool, socket } = owner;
    let mut refusals = Vec::new();
    if !steps::is_real_dir(state) {
        return refusals;
    }
    if greenlift_programme::programme::orchestrator::stopped(state).is_none() {
        refusals.push(refusal(
            format!(
                "the {tool} orchestrator is not stopped ({})",
                state.display()
            ),
            format!(
                "run `{}`, and wait for its sessions to end",
                stop_command(tool, state)
            ),
        ));
    }
    let ledger = state.join(greenlift_core::paths::LEDGER_FILE);
    if ledger.is_file() {
        match greenlift_ledger::Ledger::open_read_only(&ledger).and_then(|l| l.non_terminal_runs())
        {
            Ok(runs) if !runs.is_empty() => {
                let shown: Vec<String> = runs
                    .iter()
                    .take(5)
                    .map(|(id, state)| format!("{} ({state:?})", id.as_str()))
                    .collect();
                refusals.push(refusal(
                    format!(
                        "{} run(s) are not over: {}{}",
                        runs.len(),
                        shown.join(", "),
                        if runs.len() > 5 { ", …" } else { "" }
                    ),
                    format!(
                        "let each end, or settle it with `{}`, then run `{retry}`",
                        tool_command(tool, state, "resume <run>")
                    ),
                ));
            }
            Ok(_) => {}
            Err(error) => refusals.push(refusal(
                format!("the ledger {} cannot be read ({error})", ledger.display()),
                format!("repair or restore it, then run `{retry}`"),
            )),
        }
    }
    let now = greenlift_programme::programme::claim::store::now_unix();
    match greenlift_programme::programme::claim::store::Store::in_state_dir(state)
        .live_work_sessions(now)
    {
        Ok(sessions) if !sessions.is_empty() => refusals.push(refusal(
            format!(
                "{} session(s) hold a ticket claim: {}",
                sessions.len(),
                sessions.into_iter().collect::<Vec<_>>().join(", ")
            ),
            format!("let those sessions end (their claims lapse), then run `{retry}`"),
        )),
        Ok(_) => {}
        Err(error) => refusals.push(refusal(
            format!(
                "the claims under {} cannot be read ({error})",
                state.display()
            ),
            format!("repair them, then run `{retry}`"),
        )),
    }
    let socket = state.join(socket);
    if steps::socket_answers(&socket) {
        refusals.push(refusal(
            format!("a process answers on {}", socket.display()),
            if *tool == "relais" {
                // The `relais` copy is the greenlift binary, which looks for
                // greenlift's socket, not this one.
                format!(
                    "end the process holding it (`lsof {}`), then run `{retry}`",
                    socket.display()
                )
            } else {
                format!("stop it with `{tool} coordinator stop`, then run `{retry}`")
            },
        ));
    }
    refusals
}

/// The state directory to check for work, and whose processes write to it:
/// relais's own while it is real, else the greenlift one a journalled
/// `state-dir` step moved it to (relais reaches it through the symlink until
/// the step is done, greenlift runs on it after). A home that never had
/// relais state has none: what runs there is not relais's to stop.
fn running_state<'a>(layout: &'a Layout, journal: &Journal) -> Option<(&'a Path, &'static Owner)> {
    let moved = journal
        .entry(&Step::StateDir.name())
        .map(|entry| entry.state);
    // Once the state directory moved, what runs on it is greenlift.
    let owner = match moved {
        Some(EntryState::Done) => &GREENLIFT,
        Some(EntryState::Intended | EntryState::RevertIntended) | None => &RELAIS,
    };
    if steps::is_real_dir(&layout.old_state) {
        Some((&layout.old_state, owner))
    } else {
        moved.map(|_| (layout.new_state.as_path(), owner))
    }
}

/// A dead run's in-place marker under the checkout's git directories: the
/// run's lease would no longer be seen once the names change.
fn inplace_markers(common: &Path) -> Vec<PathBuf> {
    let git_dirs = std::iter::once(common.to_path_buf()).chain(
        greenlift_core::paths::list_dir(&common.join("worktrees"))
            .into_iter()
            .filter(|dir| dir.is_dir()),
    );
    git_dirs
        .flat_map(|dir| greenlift_core::paths::list_dir(&dir.join("relais-inplace")))
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect()
}

pub(super) fn done(journal: &Journal, step: &Step) -> bool {
    journal
        .entry(&step.name())
        .is_some_and(|entry| entry.state == EntryState::Done)
}

/// Every step a migrate would take now, in order, with the refusals that
/// stop it. A step the journal holds unfinished is always planned, so a
/// rerun finishes it whatever the disk now shows.
// holds-until: 2027-03-31 — the steps in the order they run, read top to bottom
pub(super) fn plan(
    layout: &Layout,
    journal: &Journal,
    repos: &[PathBuf],
    retry: &str,
    sink: &mut dyn Sink,
) -> (Vec<Step>, Vec<Refusal>) {
    let mut refusals = Vec::new();
    let mut planned = Vec::new();
    for step in [Step::ConfigDir, Step::StateDir] {
        let (step, stopped_by) = plan_dir(layout, journal, step, retry);
        planned.extend(step);
        refusals.extend(stopped_by);
    }
    if !done(journal, &Step::Socket)
        && (steps::stale_socket(layout).is_some() || journal.entry(&Step::Socket.name()).is_some())
    {
        planned.push(Step::Socket);
    }
    // relais's ledger while its directory is real, else where it was moved.
    let state = if steps::is_real_dir(&layout.old_state) {
        &layout.old_state
    } else {
        &layout.new_state
    };
    let ledger = state.join(greenlift_core::paths::LEDGER_FILE);
    let journalled_repos = journal
        .entries
        .iter()
        .filter(|entry| entry.state != EntryState::Done)
        .filter_map(|entry| match Step::parse(&entry.step) {
            Some(Step::Refs(repo)) => Some(repo),
            Some(
                Step::ConfigDir
                | Step::StateDir
                | Step::Socket
                | Step::Launchd
                | Step::OwnerRecords(_)
                | Step::DenyAgents(_),
            )
            | None => None,
        });
    let wanted: Vec<PathBuf> = repos.iter().cloned().chain(journalled_repos).collect();
    let (found, mut found_refusals) = checkouts(&ledger, &wanted, sink);
    refusals.append(&mut found_refusals);
    for repo in found {
        let step = Step::Refs(repo.clone());
        if done(journal, &step) {
            continue;
        }
        let Ok(common) = steps::common_dir(&repo) else {
            continue;
        };
        for marker in inplace_markers(&common) {
            refusals.push(refusal(
                format!("an in-place run's marker is left at {}", marker.display()),
                // Only the relais binary reads `relais-inplace/`; under brew the
                // `relais` copy is greenlift, which does not, so the marker is
                // cleared by hand once the tree is settled.
                format!(
                    "inspect the tree in {}, restore or keep its changes, delete {}, then run `{retry}`",
                    repo.display(),
                    marker.display()
                ),
            ));
        }
        let (old, new) = match (
            steps::refs_under(&repo, steps::OLD_REFS),
            steps::refs_under(&repo, steps::NEW_REFS),
        ) {
            (Ok(old), Ok(new)) => (old, new),
            (Err(error), _) | (_, Err(error)) => {
                refusals.push(refusal(
                    format!("the refs of {} cannot be read ({error})", repo.display()),
                    "fix the checkout, or remove it",
                ));
                continue;
            }
        };
        for (name, sha) in &old {
            if new.iter().any(|(other, at)| other == name && at != sha) {
                refusals.push(refusal(
                    format!(
                        "{}{name} and {}{name} differ in {}",
                        steps::OLD_REFS,
                        steps::NEW_REFS,
                        repo.display()
                    ),
                    format!(
                        "delete the one that is not wanted, with `git update-ref -d` in {}",
                        repo.display()
                    ),
                ));
            }
        }
        if !old.is_empty() || journal.entry(&step.name()).is_some() {
            planned.push(step);
        }
    }
    if !done(journal, &Step::Launchd)
        && (steps::old_plist(layout).is_some() || journal.entry(&Step::Launchd.name()).is_some())
    {
        planned.push(Step::Launchd);
    }
    for step in leftovers::owner_steps(layout, journal) {
        let (step, stopped_by) = plan_dir(layout, journal, step, retry);
        planned.extend(step);
        refusals.extend(stopped_by);
    }
    let (mut glob_steps, mut glob_refusals) = leftovers::plan_globs(layout, journal);
    planned.append(&mut glob_steps);
    refusals.append(&mut glob_refusals);
    // relais may be at work only where there is something left to move:
    // on a migrated machine, greenlift's own live state is not relais's.
    if let Some((state, owner)) = running_state(layout, journal).filter(|_| !planned.is_empty()) {
        let mut live = at_work(state, owner, retry);
        live.append(&mut refusals);
        refusals = live;
    }
    (planned, refusals)
}

/// The old and new directory of a step that moves one.
pub(super) fn dirs(layout: &Layout, step: &Step) -> Option<(PathBuf, PathBuf)> {
    match step {
        Step::ConfigDir => Some((layout.old_config.clone(), layout.new_config.clone())),
        Step::StateDir => Some((layout.old_state.clone(), layout.new_state.clone())),
        Step::OwnerRecords(dir) => Some((dir.join("relais"), dir.join("greenlift"))),
        Step::Socket | Step::Refs(_) | Step::Launchd | Step::DenyAgents(_) => None,
    }
}

/// The step that moves one directory, when there is one to take, and what
/// stops it.
fn plan_dir(
    layout: &Layout,
    journal: &Journal,
    step: Step,
    retry: &str,
) -> (Option<Step>, Option<Refusal>) {
    let Some((old, new)) = dirs(layout, &step) else {
        return (None, None);
    };
    let journalled = journal.entry(&step.name()).is_some();
    let back = steps::is_real_dir(&old);
    // A greenlift state directory made before the migration, beside relais's
    // own: scratch is set aside by the step, a held one waits for its run.
    let state = journal.entry(&step.name()).map(|entry| entry.state);
    let stray = (back && steps::is_real_dir(&new))
        .then(|| stray::still_to_set_aside(&step, state, &new))
        .flatten();
    let held = match &stray {
        Some(stray::SetAside::Held(lock)) => Some(leftovers::held_lock(lock, retry)),
        Some(stray::SetAside::Scratch) | None => None,
    };
    let stray_in_place = stray.is_some();
    let again = if journalled && back && steps::is_real_dir(&new) && !stray_in_place {
        Some(leftovers::both_directories(&old, &new))
    } else if back && done(journal, &step) {
        Some(leftovers::moved_back(&old, &step))
    } else {
        None
    };
    if done(journal, &step) || (!back && !journalled) {
        return (None, again);
    }
    let in_the_way = (!journalled && !stray_in_place && (new.exists() || steps::is_symlink(&new)))
        .then(|| leftovers::already_there(&step, &old, &new));
    // The step's name carries this directory: a lossy one would name another.
    let unnamable = matches!(&step, Step::OwnerRecords(dir) if dir.to_str().is_none()).then(|| {
        refusal(
            format!("{} is not a UTF-8 path", old.display()),
            "point `CLAUDE_CONFIG_DIR` at a UTF-8 path",
        )
    });
    (Some(step), unnamable.or(held).or(again).or(in_the_way))
}
