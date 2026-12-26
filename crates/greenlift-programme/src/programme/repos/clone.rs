//! Brings a removed repository back, and repairs what a kill left behind.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_core::disk::DiskProbe;
use greenlift_core::procs::{interrupt, run_with_timeout, Ended};

use super::{beside, Absent, Entry, Held, Removed, Repos, CLONING, LEFTOVER, REMOVING};
use crate::programme::disk_floor::{human, tightest, FLOOR_ENV};
use crate::programme::load::{remote_git, telling_line};
use crate::programme::merge_driver::shell_quote;

/// How long one clone may take.
const CLONE_WALL: Duration = Duration::from_secs(300);
const LOCAL_WALL: Duration = Duration::from_secs(60);
/// How long origin may take to name its head.
const ASK_WALL: Duration = Duration::from_secs(30);
const GIB: u64 = 1024 * 1024 * 1024;

/// Why a repository did not come back.
#[derive(Debug)]
pub enum CloneError {
    /// Another clone runs on this machine: not a failure.
    Busy,
    /// The clone would cross the floor.
    NoRoom {
        free: u64,
        needed: u64,
        floor: u64,
        root: PathBuf,
    },
    /// The command was asked to stop: not a failure.
    Interrupted,
    /// Something that is not that checkout is at its path.
    Occupied(PathBuf),
    Io(io::Error),
    Git(String),
}

impl CloneError {
    /// Whether the clone had its turn and failed, which makes the next one
    /// wait. A full disk counts: each try reclaims first.
    pub fn counts(&self) -> bool {
        match self {
            Self::Busy | Self::Interrupted => false,
            Self::NoRoom { .. } | Self::Occupied(_) | Self::Io(_) | Self::Git(_) => true,
        }
    }
}

impl std::fmt::Display for CloneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => write!(f, "another clone is running"),
            Self::NoRoom {
                free,
                needed,
                floor,
                root,
            } => write!(
                f,
                "{} free, and it needs {} above the {} floor; make room: {FLOOR_ENV}={} greenlift programme reclaim --yes --root {}",
                human(*free),
                human(*needed),
                human(*floor),
                floor.saturating_add(*needed).div_ceil(GIB),
                shell_quote(&root.to_string_lossy())
            ),
            Self::Interrupted => write!(f, "interrupted"),
            Self::Occupied(path) => write!(
                f,
                "{} is in the way; move it first",
                path.display()
            ),
            Self::Io(error) => write!(f, "{error}"),
            Self::Git(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for CloneError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Busy
            | Self::NoRoom { .. }
            | Self::Interrupted
            | Self::Occupied(_)
            | Self::Git(_) => None,
        }
    }
}

impl From<io::Error> for CloneError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Bytes a clone of `removed` is taken to need: 1 GiB when it was not sized.
pub fn needed(removed: &Removed) -> u64 {
    removed.bytes.unwrap_or(GIB)
}

/// Runs git in `dir`, never prompting: the answer's stdout, or the line of
/// stderr that says why. A deferred signal ends it: git is in a process
/// group of its own, and would run on after greenlift.
pub(crate) fn quiet_git(dir: &Path, args: &[&str], wall: Duration) -> Result<String, String> {
    let mut command = remote_git(dir);
    // A server packing a large repository sends nothing for a while.
    command.env("GIT_HTTP_LOW_SPEED_TIME", "60");
    command.args(args);
    let end = run_with_timeout(command, wall, None, Some(interrupt::flag()))
        .map_err(|error| error.to_string())?;
    match end.ended {
        Ended::Exited(0) => Ok(end.stdout),
        Ended::Exited(_) => Err(telling_line(&end.stderr).unwrap_or_else(|| end.ended.describe())),
        Ended::TimedOut | Ended::Cancelled | Ended::Signalled => Err(end.ended.describe()),
    }
}

/// The commit origin's default branch is on now.
pub fn origin_head(origin: &str, dir: &Path) -> Result<String, String> {
    let printed = quiet_git(dir, &["ls-remote", "--", origin, "HEAD"], ASK_WALL)?;
    printed
        .split_whitespace()
        .next()
        .map(str::to_string)
        .ok_or_else(|| "origin names no HEAD".to_string())
}

/// Clones `absent` back to its path. `held` is its lock, which the caller
/// keeps until what needed the repository has started.
pub fn clone_back(
    repos: &Repos,
    held: &Held,
    absent: &Absent,
    disk: (&dyn DiskProbe, u64),
) -> Result<(), CloneError> {
    debug_assert_eq!(held.path(), absent.path);
    let Some(_clones) = repos.hold_clones()? else {
        return Err(CloneError::Busy);
    };
    let path = &absent.path;
    let occupied = || CloneError::Occupied(path.clone());
    if std::fs::symlink_metadata(path).is_ok() {
        return Err(occupied());
    }
    let root = path.parent().ok_or_else(occupied)?;
    // Read under the machine-wide lock: two clones never spend the same room.
    let (probe, floor) = disk;
    let needed = needed(&absent.removed);
    if let Some((_, free)) = tightest(probe, &[root.to_path_buf()]) {
        if free.saturating_sub(needed) < floor {
            return Err(CloneError::NoRoom {
                free,
                needed,
                floor,
                root: root.to_path_buf(),
            });
        }
    }
    // The list says removed, so what a killed removal left is only the rest
    // of a deletion; what a killed clone left was never a checkout.
    let cloning = beside(path, CLONING);
    let aside = beside(path, REMOVING);
    let recorded = repos
        .read()?
        .get(path)
        .is_some_and(|entry| entry.removed.is_some());
    if !recorded && std::fs::symlink_metadata(&aside).is_ok() {
        return Err(CloneError::Occupied(aside)); // it may be the only copy
    }
    if remove_tree(&aside).is_err() {
        set_aside(&aside, path, &absent.removed)?; // `recover` deletes it, or says why not
    }
    remove_tree(&cloning)?;
    let done = fill(&cloning, root, absent)
        .and_then(|()| std::fs::rename(&cloning, path).map_err(CloneError::Io));
    if let Err(error) = done {
        drop(std::fs::remove_dir_all(&cloning)); // else the next clone deletes it first
        return Err(match interrupt::pending() {
            Some(_) => CloneError::Interrupted,
            None => error,
        });
    }
    repos.update(|entries| {
        if let Some(entry) = entries.get_mut(path) {
            entry.removed = None;
            entry.failure = None;
        }
    })?;
    discard_saved(&absent.removed);
    Ok(())
}

/// Deletes the copies a checkout has back: they only take room.
fn discard_saved(removed: &Removed) {
    if let Some(bundle) = &removed.bundle {
        drop(std::fs::remove_file(bundle)); // left behind, it only takes room
    }
    if let Some(tasks) = &removed.tasks {
        drop(std::fs::remove_dir_all(tasks)); // left behind, it only takes room
    }
}

/// The clone itself, then what a plain clone lacks.
fn fill(cloning: &Path, root: &Path, absent: &Absent) -> Result<(), CloneError> {
    let to = cloning.to_string_lossy();
    quiet_git(
        root,
        &["clone", "-q", "--", &absent.origin, &to],
        CLONE_WALL,
    )
    .map_err(CloneError::Git)?;
    put_back(cloning, &absent.removed)
}

/// Gives the clone at `cloning` the config, run refs and task contracts that
/// were saved at the removal. What it already has stays.
pub(super) fn put_back(cloning: &Path, removed: &Removed) -> Result<(), CloneError> {
    // Read whole: one key alone exits 1 when it is not set, as a failure would.
    let listed = quiet_git(cloning, &["config", "--local", "--list", "-z"], LOCAL_WALL)
        .map_err(|why| CloneError::Git(format!("git config: {why}")))?;
    let has: Vec<(&str, &str)> = listed
        .split('\0')
        .filter_map(|entry| entry.split_once('\n'))
        .collect();
    let saved = |key: &str, value: &str| {
        let mut config = removed.config.iter();
        config.any(|(name, one)| name == key && one == value)
    };
    for (key, value) in &removed.config {
        // Set to this already, or to something of its own.
        let stays = |(name, one): &(&str, &str)| name == key && (one == value || !saved(name, one));
        if has.iter().any(stays) {
            continue;
        }
        quiet_git(
            cloning,
            &["config", "--local", "--add", key, value],
            LOCAL_WALL,
        )
        .map_err(|why| CloneError::Git(format!("git config {key}: {why}")))?;
    }
    if let Some(bundle) = &removed.bundle {
        quiet_git(
            cloning,
            &[
                "fetch",
                "-q",
                "--no-tags",
                &bundle.to_string_lossy(),
                "refs/greenlift/*:refs/greenlift/*",
                // A bundle saved before the rename holds relais's prefix;
                // a pattern that matches nothing fetches nothing.
                "refs/relais/*:refs/greenlift/*",
            ],
            LOCAL_WALL,
        )
        .map_err(|why| CloneError::Git(format!("{}: {why}", bundle.display())))?;
    }
    if let Some(tasks) = &removed.tasks {
        copy_tree(tasks, &cloning.join(".greenlift"), u64::MAX)?;
    }
    Ok(())
}

pub(crate) fn remove_tree(path: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(io::Error::new(
            error.kind(),
            format!("{}: {error}", path.display()),
        )),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// Copies the plain files of `from` to `to`, at most `cap` bytes; a file that
/// is already there stays. Each lands whole or not at all.
pub(crate) fn copy_tree(from: &Path, to: &Path, cap: u64) -> io::Result<()> {
    let mut left = vec![(from.to_path_buf(), to.to_path_buf())];
    let mut total = 0_u64;
    while let Some((source, target)) = left.pop() {
        let named = |error: io::Error| {
            io::Error::new(error.kind(), format!("{}: {error}", source.display()))
        };
        let meta = std::fs::symlink_metadata(&source).map_err(named)?;
        if meta.is_dir() {
            std::fs::create_dir_all(&target).map_err(named)?;
            for child in std::fs::read_dir(&source).map_err(named)? {
                let child = child.map_err(named)?;
                left.push((child.path(), target.join(child.file_name())));
            }
        } else if meta.is_file() {
            total = total.saturating_add(meta.len());
            if total > cap {
                return Err(io::Error::other(format!(
                    "{} is larger than {cap} bytes",
                    from.display()
                )));
            }
            if std::fs::symlink_metadata(&target).is_err() {
                let mut partial = target.clone().into_os_string();
                partial.push(".greenlift-partial");
                std::fs::copy(&source, &partial).map_err(named)?;
                std::fs::rename(&partial, &target).map_err(named)?;
            }
        } else {
            return Err(io::Error::other(format!(
                "{} is no plain file",
                source.display()
            )));
        }
    }
    Ok(())
}

/// Repairs what a killed removal left under `root`: the deletion is finished
/// when the list says removed, else the checkout goes back to its path. A
/// checkout that came back without greenlift gets what was saved of it. One line
/// per repair made, or that could not be.
pub fn recover(repos: &Repos, root: &Path) -> Vec<String> {
    let root = crate::programme::reap::canonical(root);
    let Ok(children) = std::fs::read_dir(&root) else {
        return Vec::new(); // the caller's own listing of the root says why
    };
    let mut lines = Vec::new();
    for child in children.flatten() {
        let file_name = child.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };
        if file_name.starts_with(LEFTOVER) {
            if let Err(error) = remove_tree(&child.path()) {
                lines.push(format!("the rest of a removal stays: {error}"));
            }
            continue;
        }
        let Some(name) = file_name.strip_prefix(REMOVING) else {
            continue;
        };
        match recover_one(repos, &root.join(name), &child.path()) {
            Ok(Some(line)) => lines.push(line),
            Ok(None) => {}
            Err(error) => lines.push(format!(
                "could not repair the interrupted removal of {name}: {error}"
            )),
        }
    }
    match repos.read() {
        Ok(entries) => {
            for (path, entry) in entries {
                if interrupt::pending().is_some() {
                    break; // the next pass does the rest
                }
                if path.parent() == Some(root.as_path()) && path.join(".git").is_dir() {
                    lines.extend(reunite(repos, &path, &entry));
                }
            }
        }
        Err(error) => lines.push(format!("what was saved was not looked for: {error}")),
    }
    lines
}

/// Puts back what was saved of the checkout at `path`, cloned again by hand,
/// and ends its record. Another repository at that path gets nothing. An
/// origin that cannot be read ends nothing: the record alone names the copies.
fn reunite(repos: &Repos, path: &Path, entry: &Entry) -> Option<String> {
    let removed = entry.removed.as_ref()?;
    let unread = |why: String| {
        format!(
            "{} is back; what was saved of it waits: {why}",
            path.display()
        )
    };
    let _held = match repos.hold(path) {
        Ok(Some(held)) => held,
        Ok(None) => return None, // in use: the next pass does it
        Err(error) => return Some(unread(error.to_string())),
    };
    if let Err(why) = cloned_whole(path) {
        return Some(unread(why));
    }
    let same = match quiet_git(path, &["remote", "get-url", "origin"], LOCAL_WALL) {
        Ok(origin) => origin.trim() == entry.origin,
        Err(why) => {
            return Some(unread(format!(
            "its origin could not be read: {why}; if it has none: git -C {} remote add origin {}",
            shell_quote(&path.to_string_lossy()),
            shell_quote(&entry.origin)
        )))
        }
    };
    if same {
        if let Err(error) = put_back(path, removed) {
            return Some(format!(
                "{} is back; what was saved of it could not be put back: {error}",
                path.display()
            ));
        }
    }
    let ended = repos.update(|entries| {
        if let Some(entry) = entries.get_mut(path) {
            entry.removed = None;
            entry.failure = None;
        }
    });
    if let Err(error) = ended {
        return Some(format!("{}: {error}", path.display()));
    }
    let saved: Vec<String> = [&removed.bundle, &removed.tasks]
        .into_iter()
        .flatten()
        .map(|copy| copy.display().to_string())
        .collect();
    if same {
        discard_saved(removed);
        return Some(format!(
            "{} is back, with what was saved of it",
            path.display()
        ));
    }
    (!saved.is_empty()).then(|| {
        format!(
            "{} is another repository now; what was saved of the removed one stays in {}",
            path.display(),
            saved.join(" and ")
        )
    })
}

/// Whether the clone at `path` is done, else why not: git deletes the
/// directory of one that fails, and what was put back into it.
fn cloned_whole(path: &Path) -> Result<(), String> {
    let git_dir = path.join(".git");
    if git_dir.join("index.lock").exists() {
        return Err("git is at work there (.git/index.lock); the next pass tries again".into());
    }
    if !git_dir.join("index").exists() {
        return Err(format!(
            "nothing is checked out there; finish it with: git -C {} checkout",
            shell_quote(&path.to_string_lossy())
        ));
    }
    quiet_git(path, &["rev-parse", "--verify", "HEAD"], LOCAL_WALL).map(drop)
}

/// Renames the rest of the deletion of `path` that could not finish, so that
/// it never passes for a checkout once the list says this one is back.
fn set_aside(rest: &Path, path: &Path, removed: &Removed) -> io::Result<()> {
    let leftover = beside(path, &format!("{LEFTOVER}{}-", removed.at));
    std::fs::rename(rest, &leftover).map_err(|error| {
        let (from, to) = (rest.display(), leftover.display());
        io::Error::new(error.kind(), format!("rename {from} to {to}: {error}"))
    })
}

fn recover_one(repos: &Repos, path: &Path, leftover: &Path) -> io::Result<Option<String>> {
    // A removal at work holds the lock: its copy is no leftover.
    let Some(_held) = repos.hold(path)? else {
        return Ok(None);
    };
    let entries = repos.read()?;
    if let Some(removed) = entries.get(path).and_then(|entry| entry.removed.as_ref()) {
        if let Err(error) = remove_tree(leftover) {
            set_aside(leftover, path, removed)?;
            return Err(error);
        }
        return Ok(Some(format!(
            "finished the interrupted removal of {}",
            path.display()
        )));
    }
    if std::fs::symlink_metadata(path).is_ok() {
        return Err(io::Error::other(format!(
            "{} exists too; compare it with {} and delete one",
            path.display(),
            leftover.display()
        )));
    }
    std::fs::rename(leftover, path)?;
    Ok(Some(format!(
        "put back {} after an interrupted removal",
        path.display()
    )))
}
