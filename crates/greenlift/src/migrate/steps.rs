//! What each step of `greenlift migrate` does and undoes. Every action is
//! written to be run again: after a crash the journal says a step was
//! intended, and running it once more finishes it from wherever the disk
//! stands.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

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
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Step> {
        match name {
            "config-dir" => Some(Step::ConfigDir),
            "state-dir" => Some(Step::StateDir),
            "socket" => Some(Step::Socket),
            "launchd" => Some(Step::Launchd),
            _ => name
                .strip_prefix("refs:")
                .filter(|path| !path.is_empty())
                .map(|path| Step::Refs(PathBuf::from(path))),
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
/// or not moved yet.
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
    Ok(())
}

/// Undo [`move_dir`] from any point: the symlink goes, then the directory
/// moves back.
pub(crate) fn unmove_dir(old: &Path, new: &Path) -> io::Result<()> {
    if is_symlink(old) {
        std::fs::remove_file(old)?;
    }
    if !old.exists() && is_real_dir(new) {
        std::fs::rename(new, old)?;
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

fn git(repo: &Path, args: &[&str], stdin: Option<&str>) -> io::Result<String> {
    use std::io::Write;
    let mut command = greenlift_core::git::git_command(repo);
    command.args(args);
    command.stdin(if stdin.is_some() {
        std::process::Stdio::piped()
    } else {
        std::process::Stdio::null()
    });
    command.stdout(std::process::Stdio::piped());
    command.stderr(std::process::Stdio::piped());
    let mut child = command.spawn()?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(text.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(io::Error::other(format!(
            "git {} in {}: {}",
            args.join(" "),
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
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

/// Move every ref under `from` to the same name under `to`, in one
/// transaction: either all move or none does. `only`, when given, limits
/// the move to those names. Returns the names moved.
fn move_refs(
    repo: &Path,
    from: &str,
    to: &str,
    only: Option<&[String]>,
) -> io::Result<Vec<String>> {
    let refs: Vec<(String, String)> = refs_under(repo, from)?
        .into_iter()
        .filter(|(name, _)| only.is_none_or(|names| names.contains(name)))
        .collect();
    if refs.is_empty() {
        return Ok(Vec::new());
    }
    let mut script = String::from("start\n");
    for (name, sha) in &refs {
        script.push_str(&format!(
            "create {to}{name} {sha}\ndelete {from}{name} {sha}\n"
        ));
    }
    script.push_str("commit\n");
    git(repo, &["update-ref", "--stdin"], Some(&script))?;
    Ok(refs.into_iter().map(|(name, _)| name).collect())
}

/// The forward refs step. `already` holds the names an interrupted run
/// recorded; the transaction is atomic, so whatever is still under
/// `refs/relais/` is what remains to move.
pub(crate) fn migrate_refs(repo: &Path, already: &[String]) -> io::Result<Vec<String>> {
    let mut moved = already.to_vec();
    for name in move_refs(repo, OLD_REFS, NEW_REFS, None)? {
        if !moved.contains(&name) {
            moved.push(name);
        }
    }
    moved.sort();
    Ok(moved)
}

/// The revert of the refs step: the recorded names move back.
pub(crate) fn revert_refs(repo: &Path, names: &[String]) -> io::Result<Vec<String>> {
    move_refs(repo, NEW_REFS, OLD_REFS, Some(names))
}

/// relais's launchd plist, when present.
pub(crate) fn old_plist(layout: &Layout) -> Option<PathBuf> {
    Some(layout.plist.clone()).filter(|path| path.is_file())
}

fn launchctl(layout: &Layout, args: &[String]) -> io::Result<std::process::ExitStatus> {
    Command::new(&layout.launchctl)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
}

/// Boot relais's job out and set its plist aside. The plist is copied
/// before anything is removed, so a revert can always put it back. A job
/// launchd does not know is fine: the plist alone is removed.
pub(crate) fn remove_launchd(layout: &Layout) -> io::Result<()> {
    if layout.plist.is_file() && !layout.saved_plist.is_file() {
        std::fs::copy(&layout.plist, &layout.saved_plist)?;
    }
    if layout.plist.is_file() {
        launchctl(
            layout,
            &["bootout".into(), format!("{}/{OLD_LABEL}", layout.domain)],
        )?;
        std::fs::remove_file(&layout.plist)?;
    }
    Ok(())
}

/// Put relais's plist back and bootstrap its job.
pub(crate) fn restore_launchd(layout: &Layout) -> io::Result<()> {
    if layout.saved_plist.is_file() {
        if let Some(parent) = layout.plist.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&layout.saved_plist, &layout.plist)?;
        let status = launchctl(
            layout,
            &[
                "bootstrap".into(),
                layout.domain.clone(),
                layout.plist.display().to_string(),
            ],
        )?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "launchctl bootstrap {} {} ended {status}",
                layout.domain,
                layout.plist.display()
            )));
        }
        std::fs::remove_file(&layout.saved_plist)?;
    }
    Ok(())
}
