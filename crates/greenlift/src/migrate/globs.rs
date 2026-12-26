//! The `deny-agents:<file>` step: the `greenbelay.<rule>.denyAgents` values
//! that name relais's agents, rewritten in the git config file that holds
//! them. Every file is read alone (`--no-includes`), and the include graph is
//! walked here, `includeIf` whatever its condition: greenbelay evaluates the
//! condition in a session's repository, where `migrate` does not run.

use std::collections::{BTreeSet, VecDeque};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use greenlift_core::procs::{Ended, ProcessEnd};

use super::journal::Glob;
use super::steps;

/// The keys as git lists them: section and variable lowercased, the rule's
/// name as written.
const DENY_KEYS: &str = r"^greenbelay\..+\.denyagents$";
const INCLUDE_KEYS: &str = r"^(include|includeif\..+)\.path$";

/// A key and one of its values.
pub(super) type Value = (String, String);

/// The value as greenlift spells it, when it names relais's agents.
pub(super) fn renamed(value: &str) -> Option<String> {
    let names = |text: &str| text.starts_with([':', '-', '*']);
    let rest = value.strip_prefix("relais").filter(|rest| names(rest))?;
    let agent = rest
        .strip_prefix(':')
        .and_then(|agent| agent.strip_prefix("relais"))
        .filter(|tail| names(tail));
    Some(match agent {
        Some(tail) => format!("greenlift:greenlift{tail}"),
        None => format!("greenlift{rest}"),
    })
}

fn has(values: &[Value], key: &str, value: &str) -> bool {
    values.iter().any(|(k, v)| k == key && v == value)
}

/// The records `already` journalled, followed by one for each value of
/// `current` that names relais's agents and has none. A record is never
/// rewritten.
pub(super) fn records(already: &[Glob], current: &[Value]) -> Vec<Glob> {
    let mut records = already.to_vec();
    for (key, old) in current {
        let Some(new) = renamed(old) else {
            continue;
        };
        if records.iter().any(|g| &g.key == key && &g.old == old) {
            continue;
        }
        let new_present = has(current, key, &new)
            || records
                .iter()
                .any(|g| &g.key == key && renamed(&g.old).as_ref() == Some(&new));
        records.push(Glob {
            key: key.clone(),
            old: old.clone(),
            new_present,
        });
    }
    records
}

/// What a revert does with one record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Undo {
    /// The new value becomes the old one again.
    Rename(Glob),
    /// The old value is added back beside the new one, which stays.
    Add(Glob),
    /// The person removed the value since: it stays removed.
    Left(Glob),
}

/// What a revert of `records` does to a file holding `current`. The records
/// that only removed a value come first, while the new spelling they shared
/// is still there to show the value was not removed since.
pub(super) fn undos(records: &[Glob], current: &[Value]) -> Vec<Undo> {
    let mut values = current.to_vec();
    let mut ordered: Vec<&Glob> = records.iter().collect();
    ordered.sort_by_key(|glob| !glob.new_present);
    let mut undos = Vec::new();
    for glob in ordered {
        let Some(new) = renamed(&glob.old) else {
            continue;
        };
        let old_there = has(&values, &glob.key, &glob.old);
        let new_there = has(&values, &glob.key, &new);
        let restored = (glob.key.clone(), glob.old.clone());
        if glob.new_present {
            if old_there {
                continue;
            }
            if new_there {
                values.push(restored);
                undos.push(Undo::Add(glob.clone()));
            } else {
                undos.push(Undo::Left(glob.clone()));
            }
        } else if new_there {
            values.retain(|(k, v)| !(k == &glob.key && v == &new));
            values.push(restored);
            undos.push(Undo::Rename(glob.clone()));
        } else if !old_there {
            undos.push(Undo::Left(glob.clone()));
        }
    }
    undos
}

/// The output line for a value `migrate` replaces.
pub(super) fn change_line(glob: &Glob) -> String {
    let new = renamed(&glob.old).unwrap_or_default();
    if glob.new_present {
        format!("  {}: {} removed, {new} already there", glob.key, glob.old)
    } else {
        format!("  {}: {} -> {new}", glob.key, glob.old)
    }
}

/// The output line for what a revert does with a value.
pub(super) fn undo_line(undo: &Undo) -> String {
    match undo {
        Undo::Rename(glob) => format!(
            "  {}: {} -> {}",
            glob.key,
            renamed(&glob.old).unwrap_or_default(),
            glob.old
        ),
        Undo::Add(glob) => format!("  {}: {} added back", glob.key, glob.old),
        Undo::Left(glob) => format!("  {}: {} left removed", glob.key, glob.old),
    }
}

/// `git config --file <file> <args>`, with `home` as what `~` means. The
/// global and system configs are not read: git loads them at startup, and
/// one that does not load would fail the call on every other file.
fn config(file: &Path, home: &Path, args: &[&OsStr]) -> io::Result<ProcessEnd> {
    let mut command = greenlift_core::git::git_command(file.parent().unwrap_or(Path::new("/")));
    command
        .env("HOME", home)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["config", "--file"])
        .arg(file)
        .args(args);
    steps::finished(command, &format!("git config on {}", file.display()), None)
}

fn failed(file: &Path, end: &ProcessEnd) -> io::Error {
    io::Error::other(format!(
        "git config on {}: {}: {}",
        file.display(),
        end.ended.describe(),
        end.stderr.trim()
    ))
}

/// The keys matching `pattern` in `file` alone, with their values; a key
/// written with no value is skipped.
fn matching(file: &Path, home: &Path, kind: &[&str], pattern: &str) -> io::Result<Vec<Value>> {
    let mut args = vec!["--no-includes", "-z"];
    args.extend_from_slice(kind);
    args.extend(["--get-regexp", pattern]);
    let args: Vec<&OsStr> = args.into_iter().map(OsStr::new).collect();
    let end = config(file, home, &args)?;
    match end.ended {
        Ended::Exited(0) => {
            let values: Vec<Value> = end
                .stdout
                .split('\0')
                .filter_map(|entry| entry.split_once('\n'))
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            // A lossy value matches nothing under `--fixed-value`, so a
            // rewrite of it would add the new one and leave the old.
            if values.iter().any(|(key, value)| {
                [key, value]
                    .iter()
                    .any(|text| text.contains(char::REPLACEMENT_CHARACTER))
                    && renamed(value).is_some()
            }) {
                return Err(io::Error::other("a relais glob in it is not UTF-8"));
            }
            Ok(values)
        }
        // No key matched.
        Ended::Exited(1) => Ok(Vec::new()),
        _ => Err(failed(file, &end)),
    }
}

/// Whether `file` is there to be read: `Ok(false)` when it does not exist.
fn present(file: &Path) -> io::Result<bool> {
    match std::fs::read(file) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// The `denyAgents` values of `file` alone; a missing file holds none.
pub(super) fn read(file: &Path, home: &Path) -> io::Result<Vec<Value>> {
    if !present(file)? {
        return Ok(Vec::new());
    }
    matching(file, home, &[], DENY_KEYS)
}

/// The `denyAgents` values of a `file` that must be there: a revert cannot
/// put values back into a missing one.
pub(super) fn read_existing(file: &Path, home: &Path) -> io::Result<Vec<Value>> {
    if !present(file)? {
        return Err(io::Error::new(io::ErrorKind::NotFound, "it does not exist"));
    }
    matching(file, home, &[], DENY_KEYS)
}

/// The files `file` includes. A relative path is resolved from `file`'s
/// directory; `--type=path` expands `~`.
fn includes(file: &Path, home: &Path) -> io::Result<Vec<PathBuf>> {
    let from = file.parent().unwrap_or(Path::new("/"));
    matching(file, home, &["--type=path"], INCLUDE_KEYS)?
        .into_iter()
        .map(|(_, path)| {
            // git's output is decoded lossily: the mark that leaves names
            // another file than the one included.
            if path.contains(char::REPLACEMENT_CHARACTER) {
                Err(io::Error::other(format!(
                    "it includes a path that is not UTF-8: {path}"
                )))
            } else {
                Ok(from.join(path))
            }
        })
        .collect()
}

/// One git config file the walk reached, and why its includes could not be
/// listed, when they could not.
pub(super) struct Walked {
    pub(super) file: PathBuf,
    pub(super) error: Option<io::Error>,
}

/// Every existing file among `roots` and what they include, each visited
/// once.
pub(super) fn walk(roots: &[PathBuf], home: &Path) -> Vec<Walked> {
    let mut queue: VecDeque<PathBuf> = roots.iter().cloned().collect();
    let mut seen = BTreeSet::new();
    let mut walked = Vec::new();
    while let Some(file) = queue.pop_front() {
        if matches!(present(&file), Ok(false))
            || !seen.insert(file.canonicalize().unwrap_or_else(|_| file.clone()))
        {
            continue;
        }
        let error = match includes(&file, home) {
            Ok(included) => {
                queue.extend(included);
                None
            }
            Err(error) => Some(error),
        };
        walked.push(Walked { file, error });
    }
    walked
}

fn write(file: &Path, home: &Path, args: &[&str]) -> io::Result<()> {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    let end = config(file, home, &args)?;
    match end.ended {
        Ended::Exited(0) => Ok(()),
        _ => Err(failed(file, &end)),
    }
}

/// Replace `from` with `to` under `key` in one git call, so no crash leaves
/// neither; only remove `from` when `to` is already there. Returns what the
/// file holds after.
fn replace(
    file: &Path,
    home: &Path,
    mut values: Vec<Value>,
    key: &str,
    from: &str,
    to: &str,
) -> io::Result<Vec<Value>> {
    let added = (!has(&values, key, to)).then(|| (key.to_string(), to.to_string()));
    if added.is_some() {
        write(
            file,
            home,
            &["--fixed-value", "--replace-all", key, to, from],
        )?;
    } else {
        write(file, home, &["--fixed-value", "--unset-all", key, from])?;
    }
    values.retain(|(k, v)| !(k == key && v == from));
    values.extend(added);
    Ok(values)
}

/// Rewrite each recorded value still in `file`.
pub(super) fn apply(file: &Path, home: &Path, records: &[Glob]) -> io::Result<()> {
    // A file gone since it was journalled is not one that was rewritten.
    let mut values = read_existing(file, home)?;
    for glob in records {
        let Some(new) = renamed(&glob.old) else {
            continue;
        };
        if has(&values, &glob.key, &glob.old) {
            values = replace(file, home, values, &glob.key, &glob.old, &new)?;
        }
    }
    Ok(())
}

/// Put the recorded values back. The file is read first: `--replace-all`
/// appends when nothing matches.
pub(super) fn revert(file: &Path, home: &Path, records: &[Glob]) -> io::Result<Vec<Undo>> {
    let mut values = read_existing(file, home)?;
    let undos = undos(records, &values);
    for undo in &undos {
        match undo {
            Undo::Rename(glob) => {
                if let Some(new) = renamed(&glob.old) {
                    values = replace(file, home, values, &glob.key, &new, &glob.old)?;
                }
            }
            Undo::Add(glob) => write(file, home, &["--add", &glob.key, &glob.old])?,
            Undo::Left(_) => {}
        }
    }
    Ok(undos)
}
