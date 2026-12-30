//! A greenlift state directory made before the migration by a greenlift
//! binary run on a machine that still runs relais: a build from the tree
//! resolves `~/.local/state/greenlift` by default, so a worktree's
//! `target/debug/greenlift programme drive --dry-run` leaves empty drive
//! locks there, its `doctor` a ledger holding only its schema, and a refused
//! tick under launchd the job's `watch/launchd.err`. Such a directory holds
//! nothing to keep, so the state-dir step sets it aside instead of refusing;
//! anything more in it still refuses.

use std::path::{Path, PathBuf};

use super::steps;

/// What a greenlift state directory found before the migration holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Found {
    /// Only what a greenlift run leaves on a machine with no greenlift
    /// history: it can be set aside.
    Scratch,
    /// Scratch, but a run still holds this drive lock.
    Held(PathBuf),
    /// Anything else, or something that cannot be read.
    Kept,
}

/// Judge `dir`: scratch when it is a real directory holding only a `drive/`
/// of empty `*.lock` files nobody holds, a `watch/` holding at most launchd's
/// log, and a ledger (with its SQLite sidecars) whose tables hold no row
/// beyond its schema.
pub(super) fn judge(dir: &Path) -> Found {
    if !steps::is_real_dir(dir) {
        return Found::Kept;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Found::Kept;
    };
    // The rollback journal too: a ledger opened outside WAL mode leaves one.
    let journal_name = format!("{}-journal", greenlift_core::paths::LEDGER_FILE);
    let ledger_names = greenlift_core::paths::ledger_file_names();
    let mut held = None;
    for entry in entries {
        let Ok(entry) = entry else {
            return Found::Kept;
        };
        let name = entry.file_name();
        let path = entry.path();
        match name.to_str() {
            Some("drive") => match drive_locks(&path) {
                Found::Scratch => {}
                Found::Held(lock) => held = Some(lock),
                Found::Kept => return Found::Kept,
            },
            Some(greenlift_core::paths::WATCH_DIR) if holds_at_most_the_launchd_log(&path) => {}
            Some(name)
                if name == journal_name || ledger_names.iter().any(|known| known == name) =>
            {
                if !std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
                    return Found::Kept;
                }
            }
            _ => return Found::Kept,
        }
    }
    let ledger = dir.join(greenlift_core::paths::LEDGER_FILE);
    if ledger.exists() && !matches!(greenlift_ledger::Ledger::rows_beyond_schema(&ledger), Ok(0)) {
        return Found::Kept;
    }
    held.map_or(Found::Scratch, Found::Held)
}

/// Whether `watch` is a real directory that is empty or holds only a regular
/// file `launchd.err`; no symlink is followed.
fn holds_at_most_the_launchd_log(watch: &Path) -> bool {
    if !steps::is_real_dir(watch) {
        return false;
    }
    let Ok(mut entries) = std::fs::read_dir(watch) else {
        return false;
    };
    entries.all(|entry| {
        entry.is_ok_and(|entry| {
            entry.file_name() == greenlift_core::paths::LAUNCHD_ERR_FILE
                && entry.file_type().is_ok_and(|kind| kind.is_file())
        })
    })
}

/// Whether `dir` can be set aside now.
pub(super) fn is_scratch(dir: &Path) -> bool {
    judge(dir) == Found::Scratch
}

/// `drive/`: scratch when it holds only empty `*.lock` files, held when a
/// run holds one of them.
fn drive_locks(drive: &Path) -> Found {
    if !steps::is_real_dir(drive) {
        return Found::Kept;
    }
    let Ok(entries) = std::fs::read_dir(drive) else {
        return Found::Kept;
    };
    let mut held = None;
    for entry in entries {
        let Ok(entry) = entry else {
            return Found::Kept;
        };
        let path = entry.path();
        let empty_lock = path.extension().is_some_and(|ext| ext == "lock")
            && std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() == 0);
        if !empty_lock {
            return Found::Kept;
        }
        // The lock opens without truncating, so it stays empty; it is let go
        // when `_free` drops.
        match greenlift_core::procs::LockFile::try_acquire(&path) {
            Ok(Some(_free)) => {}
            Ok(None) => held = Some(path),
            Err(_) => return Found::Kept,
        }
    }
    held.map_or(Found::Scratch, Found::Held)
}

/// Where a scratch state directory is set aside: the first free
/// `<new>.before-migrate[-n]`, by `symlink_metadata` (`rename` would
/// replace an empty directory, and `exists` misses a dangling symlink).
pub(super) fn aside(new: &Path) -> PathBuf {
    let name = |suffix: String| {
        let mut name = new.as_os_str().to_os_string();
        name.push(suffix);
        PathBuf::from(name)
    };
    let mut candidate = name(".before-migrate".into());
    let mut suffix_number = 1;
    while std::fs::symlink_metadata(&candidate).is_ok() {
        suffix_number += 1;
        candidate = name(format!(".before-migrate-{suffix_number}"));
    }
    candidate
}

/// The line that says it, before (`would set aside`) or after (`set aside`).
pub(super) fn line(verb: &str, new: &Path, aside: &Path) -> String {
    format!(
        "{verb} {} to {} (only what a greenlift run made before the migration)",
        new.display(),
        aside.display()
    )
}

/// Whether the state-dir step sets the greenlift state directory aside
/// before it moves relais's: relais's is still real and greenlift's scratch.
pub(super) fn sets_aside(layout: &super::Layout) -> bool {
    steps::is_real_dir(&layout.old_state) && is_scratch(&layout.new_state)
}

/// A greenlift state directory the state-dir step still has to set aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SetAside {
    /// Ready to be renamed aside.
    Scratch,
    /// Scratch, but a run still holds this drive lock: wait for it.
    Held(PathBuf),
}

/// What the state-dir step (`step`, journalled as `state`) still has to set
/// aside at `new`, if anything.
pub(super) fn still_to_set_aside(
    step: &super::Step,
    state: Option<super::journal::EntryState>,
    new: &Path,
) -> Option<SetAside> {
    if *step != super::Step::StateDir || state == Some(super::journal::EntryState::Done) {
        return None;
    }
    match judge(new) {
        Found::Scratch => Some(SetAside::Scratch),
        Found::Held(lock) => Some(SetAside::Held(lock)),
        Found::Kept => None,
    }
}
