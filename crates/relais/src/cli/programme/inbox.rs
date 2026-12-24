//! The repository's inbox, `<git-common-dir>/greenharness/inbox.md`: its
//! paths and its one line format, `[- ]<YYYY-MM-DD> <session8>
//! [due=YYYY-MM-DD] <text>`, written by `new-ticket` and read by
//! `file-inbox`.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;

/// The directory the inbox, its claim and its lock live in.
pub(super) fn inbox_dir(common_dir: &Path) -> PathBuf {
    common_dir.join("greenharness")
}

pub(super) fn inbox_path(common_dir: &Path) -> PathBuf {
    inbox_dir(common_dir).join("inbox.md")
}

/// The inbox a `file-inbox` run took, until every line of it is decided.
pub(super) fn claimed_path(common_dir: &Path) -> PathBuf {
    inbox_dir(common_dir).join("inbox.claimed.md")
}

pub(super) fn lock_path(common_dir: &Path) -> PathBuf {
    inbox_dir(common_dir).join("inbox.lock")
}

/// The first eight characters of a session id, as a line carries it.
pub(super) fn session8(session: &str) -> String {
    session.chars().take(8).collect()
}

/// One line that reads as the format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InboxLine {
    pub(super) date: NaiveDate,
    pub(super) session: String,
    pub(super) due: Option<String>,
    pub(super) text: String,
}

fn date_of(word: &str) -> Option<NaiveDate> {
    (word.len() == 10)
        .then(|| NaiveDate::parse_from_str(word, "%Y-%m-%d").ok())
        .flatten()
}

/// `None` when `raw` does not read as the format or holds a control character.
pub(super) fn parse_line(raw: &str) -> Option<InboxLine> {
    let line = raw.trim();
    if line.chars().any(char::is_control) {
        return None;
    }
    let line = line.strip_prefix("- ").unwrap_or(line).trim_start();
    let (date, rest) = line.split_once(' ')?;
    let (session, rest) = rest.trim_start().split_once(' ')?;
    let is_session = session.len() <= 8
        && session
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-');
    if !is_session {
        return None;
    }
    let mut text = rest.trim();
    let mut due = None;
    if let Some(tail) = text.strip_prefix("due=") {
        let (day, after) = tail.split_once(' ')?;
        date_of(day)?;
        due = Some(day.to_string());
        text = after.trim();
    }
    if text.is_empty() {
        return None;
    }
    Some(InboxLine {
        date: date_of(date)?,
        session: session.to_string(),
        due,
        text: text.to_string(),
    })
}

pub(super) fn shell_single_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The command a person pastes to queue the ticket in the repository's
/// inbox (`<git-common-dir>/greenharness/inbox.md`, one
/// `<date> <session8> <text>` line) when the forge is down.
pub(crate) fn inbox_command(
    common_dir: &Path,
    date: &str,
    session: &str,
    slug: &str,
    name: &str,
) -> String {
    let inbox = inbox_path(common_dir);
    let session8 = session8(session);
    let line = format!("{date} {session8} new-ticket {slug}: {name}");
    format!(
        "mkdir -p {} && printf '%s\\n' {} >> {}",
        shell_single_quote(&inbox_dir(common_dir).display().to_string()),
        shell_single_quote(&line),
        shell_single_quote(&inbox.display().to_string())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inbox_command_appends_one_dated_line_to_the_repository_inbox() {
        let command = inbox_command(
            Path::new("/r/relais/.git"),
            "2026-12-18",
            "0123456789abcdef",
            "follow-ups",
            "it's",
        );
        assert!(
            command.contains("'2026-12-18 01234567 new-ticket follow-ups: it'\\''s'"),
            "{command}"
        );
        // `join` writes the platform's separator, so build the path as the code does.
        let inbox = Path::new("/r/relais/.git")
            .join("greenharness")
            .join("inbox.md");
        assert!(
            command.ends_with(&format!(">> '{}'", inbox.display())),
            "{command}"
        );
    }
}
