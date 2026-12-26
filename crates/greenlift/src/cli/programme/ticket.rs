//! What the ticket verbs share and no reservation is part of: the ticket's
//! file name and text, the repository's name, the remote and the paths git
//! reports.

use std::path::{Path, PathBuf};

use greenlift_core::git::git_command;

use super::CliError;

pub(super) fn usage(detail: impl Into<String>) -> CliError {
    CliError::Usage {
        detail: detail.into(),
    }
}

/// `Some(remote)` from the flag, else `GREENLIFT_REMOTE`, else `origin`.
pub(super) fn remote_name(flag: Option<&str>, environment: Option<String>) -> String {
    flag.map(str::to_string)
        .or_else(|| environment.filter(|text| !text.trim().is_empty()))
        .unwrap_or_else(|| "origin".to_string())
}

/// The file-name part of a ticket's name: lowercase letters and digits,
/// joined by single dashes, at most 48 characters.
pub(crate) fn name_slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let cut: String = slug.chars().take(48).collect();
    cut.trim_end_matches('-').to_string()
}

fn toml_list(items: &[String]) -> String {
    let quoted: Vec<String> = items
        .iter()
        .map(|name| format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!("[{}]", quoted.join(", "))
}

/// The front matter and heading of a new ticket.
pub(super) struct Ticket<'a> {
    pub(super) name: &'a str,
    pub(super) kind: &'a str,
    pub(super) mode: &'a str,
    pub(super) due: Option<&'a str>,
    pub(super) blocked_by: &'a [String],
}

/// The section a ticket states its question under.
pub(super) const QUESTION_HEADING: &str = "## Question";

/// The text of the new ticket file.
pub(super) fn ticket_text(ticket: &Ticket<'_>, repo_name: &str) -> String {
    let due = ticket
        .due
        .map_or_else(String::new, |date| format!("due = \"{date}\"\n"));
    format!(
        "+++\ntype = \"{}\"\nmode = \"{}\"\nstatus = \"open\"\nblocked_by = {}\nrepos = [\"{}\"]\n{due}+++\n# {}\n\n{QUESTION_HEADING}\n\n",
        ticket.kind,
        ticket.mode,
        toml_list(ticket.blocked_by),
        repo_name,
        ticket.name.trim(),
    )
}

/// One path `git rev-parse` prints for `base`, absolute.
pub(super) fn rev_parse_path(base: &Path, flag: &str) -> Result<PathBuf, CliError> {
    let output = git_command(base)
        .args(["rev-parse", "--path-format=absolute", flag])
        .output()
        .map_err(|error| usage(format!("cannot run git in {}: {error}", base.display())))?;
    if !output.status.success() {
        return Err(usage(format!(
            "{} is not inside a git repository",
            base.display()
        )));
    }
    Ok(PathBuf::from(
        String::from_utf8_lossy(&output.stdout).trim(),
    ))
}

/// The repository's own name, the same from every worktree: the directory
/// holding the common `.git`, or a bare repository's name without `.git`.
pub(crate) fn repository_name(common_dir: &Path) -> String {
    let name_of = |path: &Path| {
        path.file_name()
            .map_or_else(String::new, |file| file.to_string_lossy().into_owned())
    };
    let own = name_of(common_dir);
    if own == ".git" {
        common_dir.parent().map_or_else(String::new, name_of)
    } else {
        own.strip_suffix(".git").unwrap_or(&own).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_a_lowercase_dashed_file_name() {
        assert_eq!(name_slug("  Fix the `bump` queue!! "), "fix-the-bump-queue");
        assert_eq!(name_slug("???"), "");
    }

    #[test]
    fn the_remote_is_the_flag_then_the_environment_then_origin() {
        assert_eq!(remote_name(Some("up"), Some("env".into())), "up");
        assert_eq!(remote_name(None, Some("env".into())), "env");
        assert_eq!(remote_name(None, None), "origin");
    }

    #[test]
    fn the_repository_name_is_the_same_from_every_worktree() {
        assert_eq!(repository_name(Path::new("/d/greenlift/.git")), "greenlift");
        assert_eq!(repository_name(Path::new("/d/origin.git")), "origin");
    }
}
