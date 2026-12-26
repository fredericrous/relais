//! What each step of `greenlift migrate` does and undoes. Every action is
//! written to be run again: after a crash the journal says a step was
//! intended, and running it once more finishes it from wherever the disk
//! stands.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use greenlift_core::procs::{Captured, Ended};

use super::Layout;

/// One step, by what it moves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// `~/.config/relais` to `~/.config/greenlift`, a symlink left behind.
    ConfigDir,
    /// `~/.local/state/relais` to `~/.local/state/greenlift`, the same way.
    StateDir,
    /// A stale `relais.sock` in the moved state directory: removed, one-way.
    Socket,
    /// Every `refs/relais/*` of one checkout, to `refs/greenlift/*`.
    Refs(PathBuf),
    /// relais's launchd job, booted out and its plist set aside.
    Launchd,
    /// greenbelay's ticket-owner records in one directory, `relais` to
    /// `greenlift`, a symlink left behind.
    OwnerRecords(PathBuf),
    /// relais's `denyAgents` globs in one git config file.
    DenyAgents(PathBuf),
}

pub(crate) const OLD_SOCKET: &str = "relais.sock";
pub(crate) const OLD_LABEL: &str = "relais.programme-watch";
pub(crate) const OLD_REFS: &str = "refs/relais/";
pub(crate) const NEW_REFS: &str = "refs/greenlift/";

impl Step {
    pub(crate) fn name(&self) -> String {
        match self {
            Step::ConfigDir => "config-dir".into(),
            Step::StateDir => "state-dir".into(),
            Step::Socket => "socket".into(),
            Step::Refs(repo) => format!("refs:{}", repo.display()),
            Step::Launchd => "launchd".into(),
            Step::OwnerRecords(dir) => format!("owner-records:{}", dir.display()),
            Step::DenyAgents(file) => format!("deny-agents:{}", file.display()),
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Step> {
        match name {
            "config-dir" => Some(Step::ConfigDir),
            "state-dir" => Some(Step::StateDir),
            "socket" => Some(Step::Socket),
            "launchd" => Some(Step::Launchd),
            _ => {
                let (kind, path) = name.split_once(':')?;
                let step: fn(PathBuf) -> Step = match kind {
                    "refs" => Step::Refs,
                    "owner-records" => Step::OwnerRecords,
                    "deny-agents" => Step::DenyAgents,
                    _ => return None,
                };
                (!path.is_empty()).then(|| step(PathBuf::from(path)))
            }
        }
    }
}

pub(crate) fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

pub(crate) fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Move `old` to `new` and leave a symlink at `old`, from any point a
/// crash could have left: already moved and linked, moved but not linked,
/// or not moved yet. It fails unless it ends with the symlink: another
/// program may make `old` again while the directory moves.
pub(crate) fn move_dir(old: &Path, new: &Path) -> io::Result<()> {
    if is_symlink(old) && is_real_dir(new) {
        return Ok(());
    }
    if is_real_dir(old) {
        if new.exists() || is_symlink(new) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} already exists", new.display()),
            ));
        }
        if let Some(parent) = new.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(old, new)?;
    }
    if !old.exists() && !is_symlink(old) && is_real_dir(new) {
        symlink_dir(new, old)?;
    }
    if is_symlink(old) && is_real_dir(new) {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{} did not end as a symlink to {}",
        old.display(),
        new.display()
    )))
}

/// Undo [`move_dir`] from any point: the symlink goes, then the directory
/// moves back. It fails when both directories are left.
pub(crate) fn unmove_dir(old: &Path, new: &Path) -> io::Result<()> {
    if is_symlink(old) {
        std::fs::remove_file(old)?;
    }
    if !old.exists() && is_real_dir(new) {
        std::fs::rename(new, old)?;
    }
    if is_real_dir(old) && is_real_dir(new) {
        return Err(io::Error::other(format!(
            "{} and {} are both directories",
            old.display(),
            new.display()
        )));
    }
    Ok(())
}

#[cfg(unix)]
fn symlink_dir(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn symlink_dir(target: &Path, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

/// The stale socket relais left, wherever the state directory is now.
pub(crate) fn stale_socket(layout: &Layout) -> Option<PathBuf> {
    [&layout.new_state, &layout.old_state]
        .into_iter()
        .map(|dir| dir.join(OLD_SOCKET))
        .find(|path| std::fs::symlink_metadata(path).is_ok())
}

/// Whether a process answers on the socket at `path`.
#[cfg(unix)]
pub(crate) fn socket_answers(path: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(path).is_ok()
}

#[cfg(not(unix))]
pub(crate) fn socket_answers(_path: &Path) -> bool {
    false
}

/// The longest a `git` or `launchctl` call may take: a ref transaction over
/// a few thousand refs takes about a second.
const WALL: Duration = Duration::from_secs(120);

/// Run `command` within [`WALL`], with everything it wrote. A pipe that
/// was not read to its end is an error: a short ref list taken for the
/// whole would leave refs out of the journal.
pub(super) fn finished(
    mut command: Command,
    what: &str,
    stdin: Option<&str>,
) -> io::Result<greenlift_core::procs::ProcessEnd> {
    command.stdin(if stdin.is_some() {
        std::process::Stdio::piped()
    } else {
        std::process::Stdio::null()
    });
    let end = greenlift_core::procs::run_with_timeout(
        command,
        WALL,
        stdin.map(|text| text.as_bytes().to_vec()),
        None,
    )
    .map_err(|error| io::Error::other(format!("{what}: {error}")))?;
    match &end.captured {
        Captured::Complete => Ok(end),
        Captured::Partial { detail } => Err(io::Error::other(format!(
            "{what}: its output was not read whole ({detail})"
        ))),
    }
}

/// [`finished`], and its stdout only when it exited 0.
fn bounded(command: Command, what: &str, stdin: Option<&str>) -> io::Result<String> {
    let end = finished(command, what, stdin)?;
    match end.ended {
        Ended::Exited(0) => Ok(end.stdout),
        ended => Err(io::Error::other(format!(
            "{what}: {}: {}",
            ended.describe(),
            end.stderr.trim()
        ))),
    }
}

fn git(repo: &Path, args: &[&str], stdin: Option<&str>) -> io::Result<String> {
    let mut command = greenlift_core::git::git_command(repo);
    command.args(args);
    bounded(
        command,
        &format!("git {} in {}", args.join(" "), repo.display()),
        stdin,
    )
}

/// The refs under `prefix`, as `(name below the prefix, sha)`.
pub(crate) fn refs_under(repo: &Path, prefix: &str) -> io::Result<Vec<(String, String)>> {
    let listed = git(
        repo,
        &["for-each-ref", "--format=%(objectname) %(refname)", prefix],
        None,
    )?;
    Ok(listed
        .lines()
        .filter_map(|line| {
            let (sha, name) = line.split_once(' ')?;
            Some((name.strip_prefix(prefix)?.to_string(), sha.to_string()))
        })
        .collect())
}

/// The checkout's git common directory, which its linked worktrees share.
pub(crate) fn common_dir(repo: &Path) -> io::Result<PathBuf> {
    let text = git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        None,
    )?;
    Ok(PathBuf::from(text.trim()))
}

/// Move the refs named `names` from under `from` to the same names under
/// `to`, in one transaction: either all move or none does. A name already
/// under `to` at the same commit only loses its old ref; one under `to` at
/// another commit is a refusal the plan made before (it is an error here).
/// A name no longer under `from` is skipped. Returns the names moved.
fn move_refs(repo: &Path, from: &str, to: &str, names: &[String]) -> io::Result<Vec<String>> {
    let sources = refs_under(repo, from)?;
    let targets = refs_under(repo, to)?;
    let mut script = String::from("start\n");
    let mut moved = Vec::new();
    for (name, sha) in sources.iter().filter(|(name, _)| names.contains(name)) {
        match targets.iter().find(|(other, _)| other == name) {
            Some((_, at)) if at == sha => {}
            Some((_, at)) => {
                return Err(io::Error::other(format!(
                    "{to}{name} is at {at}, {from}{name} at {sha}, in {}",
                    repo.display()
                )))
            }
            None => script.push_str(&format!("create {to}{name} {sha}\n")),
        }
        script.push_str(&format!("delete {from}{name} {sha}\n"));
        moved.push(name.clone());
    }
    if moved.is_empty() {
        return Ok(moved);
    }
    script.push_str("commit\n");
    git(repo, &["update-ref", "--stdin"], Some(&script))?;
    Ok(moved)
}

/// The names under `refs/relais/` now: what the refs step records in its
/// intent, before it moves anything, so a revert after a crash at any point
/// knows every name the step may have moved.
pub(crate) fn old_ref_names(repo: &Path) -> io::Result<Vec<String>> {
    Ok(refs_under(repo, OLD_REFS)?
        .into_iter()
        .map(|(name, _)| name)
        .collect())
}

/// The forward refs step: the recorded names move.
pub(crate) fn migrate_refs(repo: &Path, names: &[String]) -> io::Result<()> {
    move_refs(repo, OLD_REFS, NEW_REFS, names).map(|_| ())
}

/// The revert of the refs step: the recorded names move back.
pub(crate) fn revert_refs(repo: &Path, names: &[String]) -> io::Result<()> {
    move_refs(repo, NEW_REFS, OLD_REFS, names).map(|_| ())
}

/// relais's launchd plist, when present.
pub(crate) fn old_plist(layout: &Layout) -> Option<PathBuf> {
    Some(layout.plist.clone()).filter(|path| path.is_file())
}

fn launchctl(layout: &Layout, args: &[String]) -> io::Result<String> {
    let mut command = Command::new(&layout.launchctl);
    command.args(args);
    bounded(command, &format!("launchctl {}", args.join(" ")), None)
}

/// Whether launchd knows relais's job: `launchctl print` exits 0 for a job
/// it knows and non-zero for one it does not. A `launchctl` that cannot be
/// run, runs out of time or dies is an error, never a "no".
fn job_loaded(layout: &Layout) -> io::Result<bool> {
    let args = [
        "print".to_string(),
        format!("{}/{OLD_LABEL}", layout.domain),
    ];
    let mut command = Command::new(&layout.launchctl);
    command.args(&args);
    let end = finished(command, &format!("launchctl {}", args.join(" ")), None)?;
    match end.ended {
        Ended::Exited(0) => Ok(true),
        Ended::Exited(_) => Ok(false),
        ended => Err(io::Error::other(format!(
            "launchctl {}: {}",
            args.join(" "),
            ended.describe()
        ))),
    }
}

/// Copy `from` to `to` through a temporary file beside it, so a crash never
/// leaves half a plist that a rerun would trust.
fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    let staging = to.with_extension(format!("plist.{}.tmp", std::process::id()));
    std::fs::copy(from, &staging)?;
    std::fs::rename(&staging, to)
}

/// Boot relais's job out and set its plist aside. The plist is copied
/// before anything is removed, so a revert can always put it back; it is
/// removed only once launchd no longer knows the job.
pub(crate) fn remove_launchd(layout: &Layout) -> io::Result<()> {
    if layout.plist.is_file() && !layout.saved_plist.is_file() {
        copy_whole(&layout.plist, &layout.saved_plist)?;
    }
    if job_loaded(layout)? {
        let booted = launchctl(
            layout,
            &["bootout".into(), format!("{}/{OLD_LABEL}", layout.domain)],
        );
        if job_loaded(layout)? {
            return Err(booted.err().unwrap_or_else(|| {
                io::Error::other(format!("{OLD_LABEL} is still loaded after bootout"))
            }));
        }
    }
    if layout.plist.is_file() {
        std::fs::remove_file(&layout.plist)?;
    }
    Ok(())
}

/// Put relais's plist back and bootstrap its job, unless launchd already
/// knows it (a revert stopped after the bootstrap).
pub(crate) fn restore_launchd(layout: &Layout) -> io::Result<()> {
    if layout.saved_plist.is_file() {
        if let Some(parent) = layout.plist.parent() {
            std::fs::create_dir_all(parent)?;
        }
        copy_whole(&layout.saved_plist, &layout.plist)?;
        if !job_loaded(layout)? {
            launchctl(
                layout,
                &[
                    "bootstrap".into(),
                    layout.domain.clone(),
                    layout.plist.display().to_string(),
                ],
            )?;
        }
        std::fs::remove_file(&layout.saved_plist)?;
    }
    Ok(())
}
