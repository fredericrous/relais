//! `--revert`: undo the recorded steps, newest first.

use super::journal::{Entry, EntryState, Journal};
use super::plan::{at_work, dirs, GREENLIFT};
use super::{
    globs, known_gone, leftovers, refuse, shell_word, steps, stray, Ended, Layout, Mode, Sink, Step,
};

/// What undoing a step does.
fn describe_revert(layout: &Layout, step: &Step) -> String {
    match step {
        Step::ConfigDir => format!(
            "{} -> {} (symlink removed)",
            layout.new_config.display(),
            layout.old_config.display()
        ),
        Step::StateDir => format!(
            "{} -> {} (symlink removed)",
            layout.new_state.display(),
            layout.old_state.display()
        ),
        Step::Socket => "nothing to put back (a stale socket holds nothing)".into(),
        Step::Refs(_) => format!("the recorded {}* -> {}*", steps::NEW_REFS, steps::OLD_REFS),
        Step::Launchd => format!(
            "{} put back and {} bootstrapped",
            layout.plist.display(),
            steps::OLD_LABEL
        ),
        Step::OwnerRecords(_) => "greenlift -> relais (symlink removed)".into(),
        Step::DenyAgents(_) => "the recorded globs put back".into(),
    }
}

/// Undo a step, returning the lines that say what it did to each value.
fn unapply(layout: &Layout, step: &Step, entry: &Entry) -> std::io::Result<Vec<String>> {
    match step {
        Step::ConfigDir => steps::unmove_dir(&layout.old_config, &layout.new_config)?,
        Step::StateDir => steps::unmove_dir(&layout.old_state, &layout.new_state)?,
        Step::Socket => {}
        Step::Refs(repo) => steps::revert_refs(repo, &entry.refs)?,
        Step::Launchd => steps::restore_launchd(layout)?,
        Step::OwnerRecords(dir) => steps::unmove_dir(&dir.join("relais"), &dir.join("greenlift"))?,
        Step::DenyAgents(file) => {
            let done = globs::revert(file, &layout.home, &entry.values)?;
            return Ok(done.iter().map(globs::undo_line).collect());
        }
    }
    Ok(Vec::new())
}

const REVERT_WARNING: [&str; 2] = [
    "greenlift migrate: a revert is safe only before greenlift's first run on",
    "  the moved state: relais 0.125.0 may not read what greenlift wrote since",
];

// holds-until: 2027-03-31 — one ordered walk of the journal; split with the other long functions
pub(super) fn revert(
    layout: &Layout,
    mut journal: Journal,
    names: &[String],
    mode: Mode,
    sink: &mut dyn Sink,
) -> Ended {
    let recorded: Vec<String> = journal
        .entries
        .iter()
        .map(|entry| entry.step.clone())
        .collect();
    let unknown: Vec<&String> = names
        .iter()
        .filter(|name| !recorded.contains(name))
        .collect();
    if !unknown.is_empty() {
        for name in unknown {
            sink.err(&format!(
                "greenlift migrate: --revert {name}: no such recorded step"
            ));
        }
        sink.err(&format!(
            "greenlift migrate: recorded steps: {}",
            if recorded.is_empty() {
                "none".to_string()
            } else {
                recorded.join(", ")
            }
        ));
        return Ended::Usage;
    }
    // Journal::load proved every recorded name parses.
    let chosen: Vec<Step> = recorded
        .iter()
        .rev()
        .filter(|name| names.is_empty() || names.contains(name))
        .filter_map(|name| Step::parse(name))
        .collect();
    if chosen.is_empty() {
        sink.out("nothing to revert");
        return Ended::Done;
    }
    let dry = (mode == Mode::DryRun).then(|| "--dry-run".to_string());
    let retry = std::iter::once("greenlift migrate --revert".to_string())
        .chain(names.iter().map(|name| shell_word(name)))
        .chain(dry)
        .collect::<Vec<_>>()
        .join(" ");
    // A stray greenlift state beside relais's real one is not greenlift at
    // work: no orchestrator to stop there (stopping one would write into it
    // and keep `migrate` from setting it aside). A held one waits for its run.
    let state_dir = journal
        .entry(&Step::StateDir.name())
        .map(|entry| entry.state);
    let stray = steps::is_real_dir(&layout.old_state)
        .then(|| stray::still_to_set_aside(&Step::StateDir, state_dir, &layout.new_state))
        .flatten();
    let mut refusals = match stray {
        Some(stray::SetAside::Scratch) => Vec::new(),
        Some(stray::SetAside::Held(lock)) => vec![leftovers::held_lock(&lock, &retry)],
        None => at_work(&layout.new_state, &GREENLIFT, &retry),
    };
    refusals.extend(leftovers::revert_refusals(layout, &journal, &chosen));
    if !refusals.is_empty() {
        return refuse(&refusals, sink);
    }
    for line in REVERT_WARNING {
        sink.err(line);
    }
    for step in &chosen {
        let name = step.name();
        if let Step::Refs(repo) = step {
            match known_gone(repo) {
                Ok(false) => {}
                Ok(true) => {
                    sink.err(&format!(
                        "greenlift migrate: skipped {name}: the checkout was not found; the step stays in the journal for when it is back"
                    ));
                    continue;
                }
                Err(error) => {
                    sink.err(&format!(
                        "greenlift migrate: --revert {name}: {}: {error}",
                        repo.display()
                    ));
                    return Ended::StepFailed;
                }
            }
        }
        // A directory step with nothing at the new path has nothing to move
        // back: it stopped before its move, or what it moved is gone.
        let what = if dirs(layout, step).is_some_and(|(_, new)| !steps::is_real_dir(&new)) {
            "nothing to move back".into()
        } else {
            describe_revert(layout, step)
        };
        // Every chosen name is a journalled one.
        let Some(entry) = journal.entry(&name).cloned() else {
            continue;
        };
        if mode == Mode::DryRun {
            sink.out(&format!("would revert {name}: {what}"));
            if let Step::DenyAgents(file) = step {
                // An unreadable file was refused above.
                let current = globs::read(file, &layout.home).unwrap_or_default();
                for undo in globs::undos(&entry.values, &current) {
                    sink.out(&globs::undo_line(&undo));
                }
            }
            continue;
        }
        journal.set(&name, EntryState::RevertIntended, None);
        let result = journal
            .save(&layout.journal)
            .and_then(|()| unapply(layout, step, &entry))
            .and_then(|lines| {
                journal.remove(&name);
                journal.save(&layout.journal)?;
                Ok(lines)
            });
        match result {
            Ok(lines) => {
                sink.out(&format!("reverted {name}: {what}"));
                for line in lines {
                    sink.out(&line);
                }
            }
            Err(error) => {
                sink.err(&format!(
                    "greenlift migrate: --revert {name} failed: {error}"
                ));
                sink.err(&format!(
                    "greenlift migrate: run `greenlift migrate --revert {}` again to finish it",
                    shell_word(&name)
                ));
                return Ended::StepFailed;
            }
        }
    }
    if mode == Mode::Apply && journal.entries.is_empty() {
        if let Err(error) = std::fs::remove_file(&layout.journal) {
            if error.kind() != std::io::ErrorKind::NotFound {
                sink.err(&format!(
                    "greenlift migrate: {}: {error}",
                    layout.journal.display()
                ));
            }
        }
    }
    Ended::Done
}
