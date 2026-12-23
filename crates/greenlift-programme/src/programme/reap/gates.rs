use super::{inside, real, Out, Runner, Worktree, PROBE_WALL};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) fn git(
    runner: &dyn Runner,
    dir: &Path,
    args: &[&str],
    wall: Duration,
) -> Result<Out, String> {
    runner
        .run("git", args, dir, wall)
        .map_err(|e| format!("git {}: {e}", args.first().copied().unwrap_or("")))
}

/// How a worktree fared at the gates.
pub(super) enum Gate {
    Pass,
    Keep(String),
    Unknown(String),
}

pub(super) fn unknown(why: String) -> Gate {
    Gate::Unknown(why)
}

/// The generated agent files at the root: the only untracked dirt the plain
/// reap and give-back passes ignore, since they never delete it.
pub(super) fn generated_path(rel: &str) -> bool {
    matches!(rel, "AGENTS.md" | "CLAUDE.md")
}

/// Untracked generated files and caches are not work: the root `AGENTS.md` /
/// `CLAUDE.md`, a `.venv` or `__pycache__` directory and a watchman cookie
/// (f209). The path is a `git status --porcelain` untracked line's.
pub(crate) fn junk_path(rel: &str) -> bool {
    generated_path(rel)
        || rel.split('/').any(|part| {
            matches!(part, ".venv" | "__pycache__") || part.starts_with(".watchman-cookie-")
        })
}

/// How many `git status` lines of the worktree are not junk (f209), or why
/// the probe could not answer.
pub(crate) fn work_lines(
    runner: &dyn Runner,
    wt: &Worktree,
    leave_out: fn(&str) -> bool,
) -> Result<usize, String> {
    let out = git(
        runner,
        &wt.path,
        &["status", "--porcelain", "--untracked-files=all"],
        PROBE_WALL,
    )?;
    if out.code != 0 {
        return Err(format!("git status exit {}", out.code));
    }
    Ok(out
        .stdout
        .lines()
        .filter(|line| !line.strip_prefix("?? ").is_some_and(leave_out))
        .count())
}

/// The local gates that are re-run right before a removal.
pub(super) fn local_gates(runner: &dyn Runner, wt: &Worktree, table: &[(u32, PathBuf)]) -> Gate {
    local_gates_skipping(runner, wt, table, generated_path)
}

pub(super) fn local_gates_skipping(
    runner: &dyn Runner,
    wt: &Worktree,
    table: &[(u32, PathBuf)],
    leave_out: fn(&str) -> bool,
) -> Gate {
    let changes = match work_lines(runner, wt, leave_out) {
        Ok(changes) => changes,
        Err(why) => return unknown(why),
    };
    if changes > 0 {
        return Gate::Keep(format!("dirty: {changes} change(s)"));
    }
    if let Some(pid) = inside(table, &wt.path) {
        return Gate::Keep(format!("in use by pid {pid}"));
    }
    Gate::Pass
}

pub(super) fn content_gate(runner: &dyn Runner, wt: &Worktree, base: &str) -> Gate {
    let head = match git(runner, &wt.path, &["rev-parse", "HEAD"], PROBE_WALL) {
        Ok(out) if out.code == 0 => out.stdout.trim().to_string(),
        Ok(out) => return unknown(format!("git rev-parse exit {}", out.code)),
        Err(e) => return unknown(e),
    };
    match git(
        runner,
        &wt.path,
        &["merge-base", "--is-ancestor", "HEAD", base],
        PROBE_WALL,
    ) {
        Ok(out) if out.code == 0 => return Gate::Pass,
        Ok(out) if out.code == 1 => {}
        Ok(out) => return unknown(format!("git merge-base exit {}", out.code)),
        Err(e) => return unknown(e),
    }
    let not_on = || {
        Gate::Keep(format!(
            "HEAD {} not on {base}",
            head.chars().take(9).collect::<String>()
        ))
    };
    // A squash or rebase merge puts the content on base under another sha:
    // merging HEAD into base changes nothing.
    let merge = git(
        runner,
        &wt.path,
        &["merge-tree", "--write-tree", base, "HEAD"],
        PROBE_WALL,
    );
    let base_tree = git(
        runner,
        &wt.path,
        &["rev-parse", &format!("{base}^{{tree}}")],
        PROBE_WALL,
    );
    match (merge, base_tree) {
        (Ok(merge), Ok(tree)) if merge.code == 0 && tree.code == 0 => {
            if merge.stdout.lines().next().map(str::trim) == Some(tree.stdout.trim()) {
                Gate::Pass
            } else {
                not_on()
            }
        }
        // A conflict is an answer: not merged.
        (Ok(merge), Ok(tree)) if merge.code == 1 && tree.code == 0 => not_on(),
        (Ok(merge), _) if merge.code > 1 => unknown(format!("git merge-tree exit {}", merge.code)),
        (Err(cause), _) | (_, Err(cause)) => unknown(cause),
        _ => unknown("git merge-tree gave no answer".into()),
    }
}

pub(crate) fn owns_toplevel(runner: &dyn Runner, wt: &Worktree) -> bool {
    wt.path.join(".git").is_file()
        && git(
            runner,
            &wt.path,
            &["rev-parse", "--show-toplevel"],
            PROBE_WALL,
        )
        .ok()
        .filter(|out| out.code == 0)
        .is_some_and(|out| real(Path::new(out.stdout.trim())) == real(&wt.path))
}

pub(super) fn base_of(runner: &dyn Runner, repo: &Path) -> String {
    git(
        runner,
        repo,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        PROBE_WALL,
    )
    .ok()
    .filter(|out| out.code == 0)
    .map(|out| out.stdout.trim().to_string())
    .filter(|name| name.starts_with("origin/"))
    .unwrap_or_else(|| "origin/main".into())
}
