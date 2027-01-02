//! The ref locks a `git fetch` that was stopped by SIGKILL can leave behind.
//!
//! Git removes its own lock files on SIGTERM and SIGINT, never on SIGKILL
//! (though one of the first two during its ref writes can leave a 0-byte lock):
//! a guarded fetch killed past its grace, at a second signal or at its wall
//! leaves `refs/remotes/origin/<branch>.lock`, which fails the next fetch
//! ("cannot lock ref"). Once the fetch's group is dead, [`clear`] removes the
//! ref locks modified since the fetch started.
//!
//! holds-until: the board fetch's sibling ticket lands (limber-cork) — `stranded`'s board fetch keeps its own copy of this sweep in `crates/greenlift/src/cli/programme/stranded/repository.rs` (`clear_fetch_locks`) while that ticket edits it; a fix here belongs there too until that copy moves onto this module. That copy also clears `reftable/**/*.lock` and `shallow.lock`, which this one does not yet, and removes `packed-refs.lock` and `packed-refs.new` only when its fetch pruned (`Effects::Write`), while [`clear`] always removes them: carry all three over when it moves here.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// How far file timestamps may trail `SystemTime::now()`; a concurrent git's
/// lock taken this recently before the start is cleared too.
const CLOCK_SLACK: Duration = Duration::from_secs(2);

/// How long each of the search for a stopped fetch's locks and their removal
/// may take; the limit is checked between filesystem calls and does not cut
/// short one that blocks.
const SWEEP_WALL: Duration = Duration::from_secs(5);

/// The start of the window whose locks a sweep removes: `CLOCK_SLACK` before
/// now.
pub(crate) fn since_now() -> SystemTime {
    SystemTime::now()
        .checked_sub(CLOCK_SLACK)
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Removes the `*.lock` files a fetch takes (under `refs/remotes/origin` and
/// `refs/tags`, and `packed-refs.lock` and `packed-refs.new`) of the common
/// git directory `git_dir` that were modified since `since`: how many went,
/// and why each that stays does. Symlinks are not followed.
pub(crate) fn clear(git_dir: &Path, since: SystemTime) -> (usize, Vec<String>) {
    let (files, mut failures) = search(git_dir);
    let deadline = Instant::now() + SWEEP_WALL;
    let mut removed = 0;
    for file in files {
        if Instant::now() >= deadline {
            failures.push("the removal of ref locks ran out of time".to_string());
            break;
        }
        let fresh = match std::fs::symlink_metadata(&file).and_then(|meta| meta.modified()) {
            Ok(modified) => modified >= since,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                failures.push(format!("{}: {error}", file.display()));
                continue;
            }
        };
        if !fresh {
            continue;
        }
        match std::fs::remove_file(&file) {
            Ok(()) => removed += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => failures.push(format!("{}: {error}", file.display())),
        }
    }
    (removed, failures)
}

/// The directories a fetch writes its ref locks under, each as the path of
/// its components below the git directory.
const ROOTS: [&[&str]; 2] = [&["refs", "remotes", "origin"], &["refs", "tags"]];

/// Whether a component of `parts` below `git_dir` is a symlink: such a root
/// is not searched, so nothing outside the git directory is removed.
fn symlinked(git_dir: &Path, parts: &[&str]) -> Option<PathBuf> {
    let mut path = git_dir.to_path_buf();
    for part in parts {
        path.push(part);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => return Some(path),
            Ok(_) => {}
            Err(_) => return None, // a missing root has nothing to search
        }
    }
    None
}

/// The candidate lock files under `git_dir`, and what could not be searched.
fn search(git_dir: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let mut failures = Vec::new();
    let mut pending = Vec::new();
    for parts in ROOTS {
        match symlinked(git_dir, parts) {
            Some(link) => failures.push(format!(
                "{}: a symlink; not searched for ref locks",
                link.display()
            )),
            None => pending.push(parts.iter().fold(git_dir.to_path_buf(), |p, c| p.join(c))),
        }
    }
    let mut files = vec![
        git_dir.join("packed-refs.lock"),
        git_dir.join("packed-refs.new"),
    ];
    let deadline = Instant::now() + SWEEP_WALL;
    let mut searched_out = false;
    'search: while let Some(directory) = pending.pop() {
        // Checked before each directory too: empty or unreadable ones never
        // reach the entry loop's check.
        if Instant::now() >= deadline {
            searched_out = true;
            break;
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                failures.push(format!("{}: {error}", directory.display()));
                continue;
            }
        };
        for entry in entries {
            if Instant::now() >= deadline {
                searched_out = true;
                break 'search;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    failures.push(format!("{}: {error}", directory.display()));
                    continue;
                }
            };
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(path),
                Ok(_) => {
                    if path.extension().is_some_and(|e| e == "lock") {
                        files.push(path);
                    }
                }
                Err(error) => failures.push(format!("{}: {error}", path.display())),
            }
        }
    }
    if searched_out {
        failures.push("the search for ref locks ran out of time".to_string());
    }
    (files, failures)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path, age: Duration) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        let file = std::fs::File::create(path).expect("file");
        file.set_modified(SystemTime::now() - age).expect("mtime");
    }

    #[test]
    fn fresh_fetch_locks_go_and_stale_ones_stay() {
        let dir = greenlift_core::test_support::short_temp_dir("fetch-locks");
        let fresh_tag = dir.join("refs/tags/v1.lock");
        let fresh_ref = dir.join("refs/remotes/origin/chore/green.lock");
        let packed = dir.join("packed-refs.lock");
        let stale = dir.join("refs/remotes/origin/old.lock");
        let not_a_lock = dir.join("refs/remotes/origin/main");
        let elsewhere = dir.join("refs/heads/main.lock");
        for path in [&fresh_tag, &fresh_ref, &packed, &not_a_lock, &elsewhere] {
            touch(path, Duration::ZERO);
        }
        touch(&stale, Duration::from_secs(3600));
        let (removed, failures) = clear(&dir, since_now());
        assert_eq!((removed, failures), (3, Vec::<String>::new()));
        assert!(!fresh_tag.exists() && !fresh_ref.exists() && !packed.exists());
        assert!(
            stale.exists(),
            "a lock from before the fetch is not its own"
        );
        assert!(not_a_lock.exists() && elsewhere.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_root_is_not_searched() {
        let dir = greenlift_core::test_support::short_temp_dir("fetch-locks-link");
        let outside = dir.join("outside");
        let kept = outside.join("fresh.lock");
        touch(&kept, Duration::ZERO);
        let git_dir = dir.join("git");
        std::fs::create_dir_all(git_dir.join("refs/remotes")).expect("refs");
        std::os::unix::fs::symlink(&outside, git_dir.join("refs/remotes/origin")).expect("link");
        let (removed, failures) = clear(&git_dir, since_now());
        assert_eq!(removed, 0);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].ends_with("a symlink; not searched for ref locks"));
        assert!(kept.exists(), "a lock outside the git directory stays");
    }

    #[test]
    fn missing_roots_are_no_failure() {
        let dir = greenlift_core::test_support::short_temp_dir("fetch-locks-none");
        assert_eq!(clear(&dir, since_now()), (0, Vec::<String>::new()));
    }
}
