//! What is left of relais's names on a machine: the refusals `migrate` raises
//! for an old name that came back or a file it cannot read, and the lines
//! `doctor` prints, each with its own command.

use std::path::{Path, PathBuf};

use super::journal::{EntryState, Journal};
use super::plan::{dirs, done};
use super::{globs, refusal, shell_word, steps, stray, Layout, Refusal, Step};

/// The owner-records step of this layout, then each other one the journal
/// holds: a revert or a rerun finds its directory whatever the environment
/// says by then.
pub(super) fn owner_steps(layout: &Layout, journal: &Journal) -> Vec<Step> {
    let mine = Step::OwnerRecords(layout.owners.clone());
    let others = journal
        .entries
        .iter()
        .filter_map(|entry| Step::parse(&entry.step))
        .filter(|step| matches!(step, Step::OwnerRecords(_)) && *step != mine);
    std::iter::once(mine.clone()).chain(others).collect()
}

/// A git config file and its `denyAgents` values, or why they cannot be
/// read.
type ConfigFile = (PathBuf, std::io::Result<Vec<globs::Value>>);

/// Every git config file the walk finds, then each journalled one it no
/// longer does.
fn config_files(layout: &Layout, journal: &Journal) -> Vec<ConfigFile> {
    let read = |file: &Path| globs::read(file, &layout.home);
    let mut files: Vec<ConfigFile> = globs::walk(&layout.git_configs, &layout.home)
        .into_iter()
        .map(|walked| {
            let values = match walked.error {
                Some(error) => Err(error),
                None => read(&walked.file),
            };
            // A step is named by its file: a lossy name would be another's.
            let values = match walked.file.to_str() {
                Some(_) => values,
                None => Err(std::io::Error::other("its path is not UTF-8")),
            };
            (walked.file, values)
        })
        .collect();
    for entry in &journal.entries {
        if let Some(Step::DenyAgents(file)) = Step::parse(&entry.step) {
            if !files.iter().any(|(found, _)| found == &file) {
                let values = read(&file);
                files.push((file, values));
            }
        }
    }
    files
}

/// Where the old directory was made again beside the moved one: how to keep
/// what it holds and put the symlink back.
fn restore_link(old: &Path, new: &Path) -> String {
    let aside = aside(old);
    let [from, to, aside] = [old, new, &aside].map(|path| shell_word(&path.display().to_string()));
    format!(
        "copy what is still needed from {} into {}, then run `mv {from} {aside} && ln -s {to} {from}`",
        old.display(),
        new.display()
    )
}

/// The first `<old>.aside[-n]` nothing is at.
fn aside(old: &Path) -> PathBuf {
    let name = |suffix: String| {
        let mut name = old.as_os_str().to_os_string();
        name.push(suffix);
        PathBuf::from(name)
    };
    let mut candidate = name(".aside".into());
    let mut n = 1;
    while std::fs::symlink_metadata(&candidate).is_ok() {
        n += 1;
        candidate = name(format!(".aside-{n}"));
    }
    candidate
}

/// The fix for a greenlift records directory made before the migration.
fn merge_records(old: &Path, new: &Path) -> String {
    format!(
        "greenbelay may have written {new}: copy its records into {old}, then run `mv {} {}`",
        shell_word(&new.display().to_string()),
        shell_word(&aside(new).display().to_string()),
        new = new.display(),
        old = old.display(),
    )
}

pub(super) fn both_directories(old: &Path, new: &Path) -> Refusal {
    refusal(
        format!(
            "{} is a directory again beside {}",
            old.display(),
            new.display()
        ),
        restore_link(old, new),
    )
}

/// The command that undoes a done step whose old directory is back with
/// nothing at the new path, so the next migrate moves it again.
fn move_again(step: &Step) -> String {
    format!(
        "run `greenlift migrate --revert {}`, then `greenlift migrate`",
        shell_word(&step.name())
    )
}

pub(super) fn moved_back(old: &Path, step: &Step) -> Refusal {
    refusal(
        format!("{} is a directory again", old.display()),
        move_again(step),
    )
}

/// What to do about a new directory made before the migration moved the old
/// one there.
pub(super) fn already_there(step: &Step, old: &Path, new: &Path) -> Refusal {
    let cause = format!("{} already exists beside {}", new.display(), old.display());
    let fix = match step {
        Step::OwnerRecords(_) => merge_records(old, new),
        Step::ConfigDir
        | Step::StateDir
        | Step::Socket
        | Step::Refs(_)
        | Step::Launchd
        | Step::DenyAgents(_) => format!(
            "greenlift ran before the migration and made {}: move it aside, or remove it if it holds nothing you need",
            new.display()
        ),
    };
    refusal(cause, fix)
}

/// A greenlift state directory the step would set aside, but whose drive
/// lock a run still holds: nothing is to be moved or removed, only waited for.
pub(super) fn held_lock(lock: &Path, retry: &str) -> Refusal {
    refusal(
        format!("a greenlift run still holds {}", lock.display()),
        format!("let it end, then run `{retry}`"),
    )
}

fn unreadable(file: &Path, error: &std::io::Error) -> Refusal {
    let shown = file.display();
    let repair = if error.kind() == std::io::ErrorKind::NotFound {
        "restore"
    } else {
        "fix"
    };
    refusal(
        format!("{shown} cannot be read ({error})"),
        format!("{repair} {shown}, then run the command again"),
    )
}

/// For each relais value back in a migrated file: the value, and the command
/// that rewrites it.
fn back_commands(file: &Path, current: &[globs::Value]) -> Vec<(String, String)> {
    let word = |text: &str| shell_word(text);
    let path = word(&file.display().to_string());
    globs::records(&[], current)
        .into_iter()
        .filter_map(|glob| {
            let new = globs::renamed(&glob.old)?;
            let (key, old) = (word(&glob.key), word(&glob.old));
            let change = if glob.new_present {
                format!("--unset-all {key} {old}")
            } else {
                format!("--replace-all {key} {} {old}", word(&new))
            };
            Some((
                format!("{} = {}", glob.key, glob.old),
                format!("git config --file {path} --fixed-value {change}"),
            ))
        })
        .collect()
}

/// The `deny-agents` steps a migrate would take, and what stops it.
pub(super) fn plan_globs(layout: &Layout, journal: &Journal) -> (Vec<Step>, Vec<Refusal>) {
    let mut planned = Vec::new();
    let mut refusals = Vec::new();
    for (file, values) in config_files(layout, journal) {
        let step = Step::DenyAgents(file.clone());
        let current = match values {
            Ok(current) => current,
            Err(error) => {
                refusals.push(unreadable(&file, &error));
                continue;
            }
        };
        if done(journal, &step) {
            refusals.extend(
                back_commands(&file, &current)
                    .into_iter()
                    .map(|(value, command)| {
                        refusal(
                            format!("{} holds relais's glob again: {value}", file.display()),
                            format!("run `{command}`"),
                        )
                    }),
            );
        } else if journal.entry(&step.name()).is_some() || !globs::records(&[], &current).is_empty()
        {
            planned.push(step);
        }
    }
    (planned, refusals)
}

/// What stops a revert of the `chosen` steps before it touches any.
pub(super) fn revert_refusals(layout: &Layout, journal: &Journal, chosen: &[Step]) -> Vec<Refusal> {
    let mut refusals = Vec::new();
    for step in chosen {
        if let Some((old, new)) = dirs(layout, step) {
            if steps::is_real_dir(&old) && steps::is_real_dir(&new) {
                // A greenlift state made beside relais's while the step was
                // unfinished: relais's state is at `old`, and `new` is not
                // relais's to move back.
                let state = journal.entry(&step.name()).map(|entry| entry.state);
                let stray = stray::still_to_set_aside(step, state, &new).is_some();
                refusals.push(match state {
                    Some(EntryState::Intended) if stray => refusal(
                        format!(
                            "{} was never moved, and {} beside it holds only what a greenlift run made",
                            old.display(),
                            new.display()
                        ),
                        "run `greenlift migrate` to finish the step",
                    ),
                    Some(EntryState::RevertIntended) if stray => refusal(
                        format!(
                            "{} is back, and {} beside it holds only what a greenlift run made",
                            old.display(),
                            new.display()
                        ),
                        format!(
                            "move {} aside, then run the revert again",
                            new.display()
                        ),
                    ),
                    Some(
                        EntryState::Intended | EntryState::RevertIntended | EntryState::Done,
                    )
                    | None => both_directories(&old, &new),
                });
            }
        }
        if let Step::DenyAgents(file) = step {
            if let Err(error) = globs::read_existing(file, &layout.home) {
                refusals.push(unreadable(file, &error));
            }
        }
    }
    refusals
}

/// The old directory not migrated yet, and what is beside it: nothing to do
/// for a scratch greenlift state the step sets aside, a wait for a held one.
fn not_migrated_dir(step: &Step, old: &Path, new: &Path, stray: Option<stray::SetAside>) -> String {
    let first = match stray {
        Some(stray::SetAside::Held(lock)) => {
            format!("a greenlift run still holds {}; let it end", lock.display())
        }
        Some(stray::SetAside::Scratch) => return old.display().to_string(),
        None if !new.exists() => return old.display().to_string(),
        None if matches!(step, Step::OwnerRecords(_)) => merge_records(old, new),
        None => "move that aside first".into(),
    };
    format!(
        "{} (and {} beside it: {first})",
        old.display(),
        new.display()
    )
}

fn not_migrated(what: &str) -> String {
    format!(
        "relais state not migrated: {what}; run `greenlift migrate --dry-run`, then `greenlift migrate`, before any other greenlift command"
    )
}

/// What the migration still owes this machine, one line each: an unreadable
/// or unfinished journal, a relais directory or glob not moved yet, or an old
/// name that came back. `doctor` reports them. Nothing refuses on them: a
/// check of the person's real home refused this repository's own suite on the
/// one machine that still holds relais's state.
pub fn not_ready(layout: &Layout) -> Vec<String> {
    let journal = match Journal::load(&layout.journal) {
        Ok(journal) => journal,
        Err(error) => {
            let hint = if error.to_string().contains(": unknown ") {
                "a newer greenlift may know what it records"
            } else {
                "repair or restore it"
            };
            return vec![format!(
                "the migration journal cannot be read ({error}): {hint}; move it aside only once you know which steps ran"
            )];
        }
    };
    let mut lines = Vec::new();
    let unfinished = journal.unfinished();
    // An unfinished run's line already covers what it has not moved yet.
    let pending = unfinished.is_none();
    let directory_steps = [Step::ConfigDir, Step::StateDir]
        .into_iter()
        .chain(owner_steps(layout, &journal));
    for step in directory_steps {
        let Some((old, new)) = dirs(layout, &step) else {
            continue;
        };
        if !steps::is_real_dir(&old) {
            continue;
        }
        let entry = journal.entry(&step.name());
        let stray = stray::still_to_set_aside(&step, entry.map(|e| e.state), &new);
        if entry.is_some() && steps::is_real_dir(&new) && stray.is_none() {
            lines.push(format!(
                "an old name is back: {}: {}",
                old.display(),
                restore_link(&old, &new)
            ));
        } else if entry.is_some_and(|entry| entry.state == EntryState::Done) {
            lines.push(format!(
                "an old name is back: {}: {}",
                old.display(),
                move_again(&step)
            ));
        } else if pending {
            lines.push(not_migrated(&not_migrated_dir(&step, &old, &new, stray)));
        }
    }
    for (file, values) in config_files(layout, &journal) {
        let current = match values {
            Ok(current) => current,
            Err(error) => {
                lines.push(format!(
                    "{} cannot be read ({error}): fix the file",
                    file.display()
                ));
                continue;
            }
        };
        if done(&journal, &Step::DenyAgents(file.clone())) {
            lines.extend(
                back_commands(&file, &current)
                    .into_iter()
                    .map(|(value, command)| {
                        format!(
                            "an old name is back: {value} in {}: run `{command}`",
                            file.display()
                        )
                    }),
            );
        } else if pending && !globs::records(&[], &current).is_empty() {
            lines.push(not_migrated(&format!(
                "relais's denyAgents globs in {}",
                file.display()
            )));
        }
    }
    // Last: a leftover's own line carries the fix a plain rerun needs first.
    if let Some(entry) = unfinished {
        lines.push(format!(
            "migration unfinished at {}: run `greenlift migrate` to finish it, or `greenlift migrate --revert` to undo it",
            entry.step
        ));
    }
    lines
}
