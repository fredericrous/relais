//! The gates that read files alone, and the rules they share.

use std::path::{Component, Path};

use super::{listing, Checkouts, Stay};
use crate::programme::repos::origin_of;

/// A path with one of these components is put back by an install, a build or
/// the tool that made it.
const REBUILDABLE: [&str; 14] = [
    "node_modules",
    "target",
    ".venv",
    "dist",
    "build",
    ".next",
    "__pycache__",
    ".turbo",
    ".react-router",
    "coverage",
    ".pytest_cache",
    ".ruff_cache",
    ".mypy_cache",
    ".DS_Store",
];
/// The rebuildable ones a person may have put an `.env` file in.
const MAY_HOLD_ENV: [&str; 4] = ["dist", "build", ".next", "coverage"];
const NODE_LOCKS: [&str; 5] = [
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
];
const PYTHON_LOCKS: [&str; 4] = ["uv.lock", "poetry.lock", "pdm.lock", "Pipfile.lock"];
/// What `.git` holds while a merge, a rebase or a bisect is under way.
const UNDER_WAY: [&str; 7] = [
    "MERGE_HEAD",
    "rebase-merge",
    "rebase-apply",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
    "sequencer",
];
/// The `core` keys `git init` and `git clone` write themselves.
const CLONE_CORE: [&str; 9] = [
    "core.repositoryformatversion",
    "core.filemode",
    "core.bare",
    "core.logallrefupdates",
    "core.ignorecase",
    "core.precomposeunicode",
    "core.symlinks",
    "core.fsmonitor",
    "core.untrackedcache",
];
const PLAIN_FETCH: &str = "+refs/heads/*:refs/remotes/origin/*";
/// The second line of the hooks the machine's git templates install.
const SHIM: &str = "# git-templates hook shim";

fn kept(why: impl Into<String>) -> Result<(), Stay> {
    Err(Stay::Kept(why.into()))
}

fn children(dir: &Path) -> Result<Vec<std::path::PathBuf>, Stay> {
    listing(dir).map_err(Stay::Unknown)
}

fn read(path: &Path) -> Result<Vec<u8>, Stay> {
    std::fs::read(path).map_err(|error| Stay::Unknown(format!("{}: {error}", path.display())))
}

impl Checkouts<'_> {
    /// The origin a clone can be made from again.
    pub(super) fn origin(&self, path: &Path) -> Result<String, Stay> {
        let Some(origin) = origin_of(self.runner, path) else {
            return Err(Stay::Kept("it has no origin".into()));
        };
        let local = Path::new(origin.strip_prefix("file://").unwrap_or(&origin));
        if local.is_absolute() {
            if local.starts_with(&self.root) {
                return Err(Stay::Kept("its origin is under the same root".into()));
            }
        } else if !origin.contains(':') {
            return Err(Stay::Kept("its origin is a relative path".into()));
        }
        Ok(origin)
    }
}

/// `.no-sweep` absent, and no linked worktree, a stale one included.
pub(super) fn no_marker(path: &Path) -> Result<(), Stay> {
    if std::fs::symlink_metadata(path.join(".no-sweep")).is_ok() {
        return kept(".no-sweep is there");
    }
    match children(&path.join(".git/worktrees"))?.len() {
        0 => Ok(()),
        count => kept(format!("{count} linked worktree(s)")),
    }
}

pub(super) fn nothing_under_way(path: &Path) -> Result<(), Stay> {
    let git_dir = path.join(".git");
    if let Some(name) = UNDER_WAY
        .iter()
        .find(|name| std::fs::symlink_metadata(git_dir.join(name)).is_ok())
    {
        return kept(format!(".git/{name}: an operation is under way"));
    }
    if !children(&git_dir.join("modules"))?.is_empty() {
        return kept("it has a submodule");
    }
    // Which of them origin has is known to its LFS server alone.
    if !children(&git_dir.join("lfs/objects"))?.is_empty() {
        return kept("it holds git-lfs objects");
    }
    Ok(())
}

/// Whether the ignored directory `dir` of the checkout at `root` is output
/// that a lockfile or a build brings back.
pub(super) fn is_output(root: &Path, dir: &Path) -> bool {
    let Some(name) = dir.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let beside = |names: &[&str]| {
        dir.parent()
            .is_some_and(|parent| names.iter().any(|name| parent.join(name).is_file()))
    };
    match name {
        "node_modules" => dir
            .ancestors()
            .skip(1)
            .take_while(|above| above.starts_with(root))
            .any(|above| NODE_LOCKS.iter().any(|lock| above.join(lock).is_file())),
        "target" => beside(&["Cargo.toml"]),
        ".venv" => beside(&PYTHON_LOCKS),
        ".next" | ".turbo" => true,
        _ => false,
    }
}

fn has_component(rel: &Path, names: &[&str]) -> bool {
    rel.components().any(|part| match part {
        Component::Normal(name) => names.iter().any(|known| name == *known),
        _ => false,
    })
}

pub(super) fn is_rebuildable(rel: &Path) -> bool {
    has_component(rel, &REBUILDABLE)
}

/// An `.env` file or a repository under `rel`, where a person may have put one.
pub(super) fn own_file_in(root: &Path, rel: &str) -> Result<Option<String>, Stay> {
    if !has_component(Path::new(rel), &MAY_HOLD_ENV)
        || has_component(Path::new(rel), &["node_modules", "target", ".venv"])
    {
        return Ok(None);
    }
    let mut left = vec![root.join(rel)];
    while let Some(path) = left.pop() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name == "node_modules" {
            continue;
        }
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|error| Stay::Unknown(format!("{}: {error}", path.display())))?;
        if meta.is_dir() && name != ".git" {
            left.extend(children(&path)?);
        } else if name.starts_with(".env") || name == ".git" {
            let shown = path.strip_prefix(root).unwrap_or(&path);
            return Ok(Some(shown.display().to_string()));
        }
    }
    Ok(None)
}

/// No follow-up waits in the repository's inbox, and no other note was left
/// beside it.
pub(super) fn inbox_empty(path: &Path) -> Result<(), Stay> {
    for file in children(&path.join(".git/greenharness"))? {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let note = name.starts_with("inbox") || name.ends_with(".md");
        if note && !read(&file)?.iter().all(u8::is_ascii_whitespace) {
            return kept(format!(".git/greenharness/{name} holds notes"));
        }
    }
    Ok(())
}

/// `.git/info` holds nothing a person wrote.
pub(super) fn exclude_is_plain(path: &Path) -> Result<(), Stay> {
    for file in children(&path.join(".git/info"))? {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if name == "refs" {
            continue; // git's own index of the refs for a dumb server
        }
        let text = String::from_utf8_lossy(&read(&file)?).into_owned();
        let own = text
            .lines()
            .map(str::trim)
            .any(|line| !line.is_empty() && !line.starts_with('#') && line != ".greenlift/");
        if own {
            return kept(format!(".git/info/{name} was edited"));
        }
    }
    Ok(())
}

/// Reads `git config --list -z`: what to put back after a clone, or the key
/// a clone would lose.
pub(super) fn saved_config(listed: &str) -> Result<Vec<(String, String)>, Stay> {
    let mut saved = Vec::new();
    for entry in listed.split('\0').filter(|entry| !entry.is_empty()) {
        // A key with no value (`[a] b`) reads as true.
        let (key, value) = entry.split_once('\n').unwrap_or((entry, "true"));
        // A clone writes the first two of a branch; a person, the others.
        let of_a_branch = key.starts_with("branch.");
        let tracks = of_a_branch && (key.ends_with(".remote") || key.ends_with(".merge"));
        if key.starts_with("greengate.") || key.starts_with("amont.") || (of_a_branch && !tracks) {
            saved.push((key.to_string(), value.to_string()));
            continue;
        }
        let from_a_clone = match key {
            "core.bare" => value == "false",
            "remote.origin.url" => true,
            "remote.origin.fetch" => value == PLAIN_FETCH,
            _ => {
                CLONE_CORE.contains(&key)
                    || tracks
                    // `claim` writes these again wherever they are missing.
                    || key.starts_with("merge.programme-map.")
            }
        };
        if !from_a_clone {
            return Err(Stay::Kept(format!("its git config sets {key}")));
        }
    }
    Ok(saved)
}

pub(super) fn hooks_are_known(hooks: &Path, template: Option<&Path>) -> Result<(), Stay> {
    for hook in children(hooks)? {
        let name = hook.file_name().unwrap_or_default();
        if name.to_string_lossy().ends_with(".sample") {
            continue;
        }
        let text = read(&hook)?;
        let shim = text
            .split(|byte| *byte == b'\n')
            .nth(1)
            .is_some_and(|line| line.starts_with(SHIM.as_bytes()));
        let same = template
            .and_then(|dir| std::fs::read(dir.join(name)).ok())
            .is_some_and(|known| known == text);
        if !shim && !same {
            return kept(format!("its {} hook is its own", name.to_string_lossy()));
        }
    }
    Ok(())
}
