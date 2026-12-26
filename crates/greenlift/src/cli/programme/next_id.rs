//! `greenlift programme next-id --dir <map dir>`: the next free ticket id of a
//! map directory, counted over `origin/<default>` and over the ticket files
//! open pull requests add, so parallel filers never pick the same number.

use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_core::procs::interrupt;

use super::ci_gh::{process_interrupted, run_timed, GhCiSource};
use super::{print_stdout, CliError, CliOutcome};

/// A ticket id split into its letters, its number and its digit width.
#[derive(Debug, PartialEq, Eq)]
struct TicketId {
    prefix: String,
    number: u64,
    width: usize,
}

/// `f221-foo` as prefix `f`, number 221, width 3; `None` when the stem is not
/// `<letters><digits>` with an optional `-suffix`.
fn parse_stem(stem: &str) -> Option<TicketId> {
    let id = stem.split('-').next().unwrap_or(stem);
    let digits_at = id.find(|c: char| !c.is_ascii_alphabetic())?;
    let (prefix, digits) = id.split_at(digits_at);
    if prefix.is_empty() || digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(TicketId {
        prefix: prefix.to_string(),
        number: digits.parse().ok()?,
        width: digits.len(),
    })
}

/// The ticket id stem of `path` when it is a markdown file directly under
/// `prefix` (the directory as a repository-relative path ending in `/`).
fn stem_under(prefix: &str, path: &str) -> Option<String> {
    let name = path.strip_prefix(prefix)?;
    let stem = name.strip_suffix(".md")?;
    (!stem.contains('/')).then(|| stem.to_string())
}

/// One more than the highest id, keeping its prefix and zero-padding width;
/// `None` when no stem is a ticket id.
fn next_after(stems: &[String]) -> Option<String> {
    let highest = stems
        .iter()
        .filter_map(|stem| parse_stem(stem))
        .max_by_key(|id| id.number)?;
    Some(format!(
        "{}{:0width$}",
        highest.prefix,
        highest.number + 1,
        width = highest.width
    ))
}

fn usage(detail: impl Into<String>) -> CliError {
    CliError::Usage {
        detail: detail.into(),
    }
}

/// How long one `git` child (the fetch above all) may run before it is killed.
const GIT_TIMEOUT: Duration = Duration::from_secs(60);

fn git_output(dir: &Path, args: &[&str]) -> Result<String, String> {
    run_timed(
        Path::new("git"),
        "git",
        Some(dir),
        args,
        GIT_TIMEOUT,
        &process_interrupted,
    )
}

/// Which tool failed, and so which fix the message may suggest.
enum Blocker {
    Gh,
    Git,
}

fn cannot_answer(blocker: Blocker, reason: &str) -> Result<CliOutcome, CliError> {
    match blocker {
        Blocker::Gh => {
            eprintln!("next-id: cannot answer ({reason}); run gh auth status, then retry");
        }
        Blocker::Git => eprintln!("next-id: cannot answer ({reason})"),
    }
    Ok(CliOutcome::Blocked)
}

pub(crate) fn next_id_command(dir: &Path) -> Result<CliOutcome, CliError> {
    // Deferred, so a SIGINT or SIGTERM reaches `run_timed`'s poll, which
    // kills the `gh` or `git` child instead of leaving it behind.
    interrupt::defer().map_err(|cause| CliError::Operational {
        operation: "programme next-id: handling signals",
        cause: Box::new(cause),
    })?;
    let answer = next_id_with(dir, &GhCiSource::default());
    match interrupt::pending() {
        Some(interrupt::Interrupt::Int) => Ok(CliOutcome::Sigint),
        Some(interrupt::Interrupt::Term) => Ok(CliOutcome::Sigterm),
        None => answer,
    }
}

fn next_id_with(dir: &Path, gh: &GhCiSource) -> Result<CliOutcome, CliError> {
    if !dir.is_dir() {
        return Err(usage(format!(
            "--dir {} is not a readable directory",
            dir.display()
        )));
    }
    let prefix = git_output(dir, &["rev-parse", "--show-prefix"])
        .map_err(|cause| {
            usage(format!(
                "--dir {} is not in a repository: {cause}",
                dir.display()
            ))
        })?
        .trim()
        .to_string();
    let top = PathBuf::from(
        git_output(dir, &["rev-parse", "--show-toplevel"])
            .map_err(usage)?
            .trim(),
    );
    if let Err(reason) = git_output(&top, &["fetch", "-q", "origin"]) {
        return cannot_answer(Blocker::Git, &format!("git fetch origin failed: {reason}"));
    }
    let branch = git_output(
        &top,
        &["symbolic-ref", "-q", "--short", "refs/remotes/origin/HEAD"],
    )
    .ok()
    .and_then(|head| head.trim().strip_prefix("origin/").map(str::to_string))
    .filter(|branch| !branch.is_empty())
    .unwrap_or_else(|| "main".to_string());
    let origin = format!("origin/{branch}");
    let mut listing = vec!["ls-tree", "-r", "--name-only", origin.as_str()];
    if !prefix.is_empty() {
        listing.extend(["--", prefix.as_str()]);
    }
    let tree = match git_output(&top, &listing) {
        Ok(tree) => tree,
        Err(reason) => {
            return cannot_answer(Blocker::Git, &format!("git ls-tree failed: {reason}"))
        }
    };
    let pr_files = match gh.open_pr_files(&top) {
        Ok(files) => files,
        Err(reason) => return cannot_answer(Blocker::Gh, &reason),
    };
    let stems: Vec<String> = tree
        .lines()
        .map(str::to_string)
        .chain(pr_files)
        .filter_map(|path| stem_under(&prefix, &path))
        .collect();
    let Some(id) = next_after(&stems) else {
        return Err(usage(format!(
            "no ticket ids under {} to infer a prefix from",
            dir.display()
        )));
    };
    print_stdout(&format!("{id}\n"))?;
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stems(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn the_highest_number_plus_one_keeps_prefix_and_padding() {
        assert_eq!(
            next_after(&stems(&["f9", "f221-foo", "map", "f100"])).as_deref(),
            Some("f222")
        );
        assert_eq!(
            next_after(&stems(&["t007", "t009-x"])).as_deref(),
            Some("t010")
        );
        assert_eq!(next_after(&stems(&["t99"])).as_deref(), Some("t100"));
    }

    #[test]
    fn stems_that_are_not_ids_give_nothing() {
        assert_eq!(next_after(&stems(&["map", "readme", "9", "f-1"])), None);
        assert_eq!(parse_stem("f12x"), None);
    }

    #[test]
    fn only_markdown_files_directly_under_the_directory_count() {
        let dir = "docs/programmes/follow-ups/";
        assert_eq!(
            stem_under(dir, "docs/programmes/follow-ups/f1-a.md").as_deref(),
            Some("f1-a")
        );
        assert_eq!(
            stem_under(dir, "docs/programmes/follow-ups/sub/f1.md"),
            None
        );
        assert_eq!(stem_under(dir, "docs/programmes/other/f1.md"), None);
        assert_eq!(stem_under(dir, "docs/programmes/follow-ups/f1.txt"), None);
    }
}
