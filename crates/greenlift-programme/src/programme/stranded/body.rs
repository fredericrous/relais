//! What a pull request's body and a diff's change list say, read without a
//! process: the `held:` and `merge-after:` lines, the docs-only test, and the
//! cleaning of text that comes from outside.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::board::nullable;
use crate::programme::reap::Out;

/// A pull request named in a `merge-after:` line: `<repo>#<n>`, or `#<n>`
/// for one of the same repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrName {
    #[serde(deserialize_with = "nullable")]
    pub repo: Option<String>,
    pub number: u64,
}

impl fmt::Display for PrName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let repo = self.repo.as_deref().unwrap_or_default();
        write!(f, "{repo}#{}", self.number)
    }
}

/// What the `merge-after:` lines of a body ask for, all lines together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeAfter {
    None,
    One(PrName),
    /// More than one pull request is named.
    Several(Vec<PrName>),
    /// A line that holds something else than pull request names, or nothing:
    /// what it waits for cannot be told.
    Unreadable(String),
}

/// The lines of a body the pass honours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyLines {
    /// The reason of each `held:` line.
    pub held: Vec<String>,
    pub merge_after: MergeAfter,
}

/// The `held:` and `merge-after:` lines of a pull request body. A line may
/// carry quote, list and task markers, and its label emphasis or code marks;
/// the label is read in any case.
pub fn body_lines(body: &str) -> BodyLines {
    let mut held = Vec::new();
    let mut names: Vec<PrName> = Vec::new();
    let mut unreadable = None;
    for line in body.lines().map(plain) {
        let line = without_markers(&line);
        if let Some(reason) = labelled(line, "held") {
            let reason = if reason.is_empty() { "held" } else { reason };
            held.push(reason.to_string());
        } else if let Some(rest) = labelled(line, "merge-after") {
            let words = rest
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|word| !matches!(*word, "" | "and" | "&"));
            let mut read = 0;
            for word in words {
                read += 1;
                match pr_name(word) {
                    Some(name) if !names.contains(&name) => names.push(name),
                    Some(_) => {}
                    None => unreadable = Some(rest.to_string()),
                }
            }
            if read == 0 {
                unreadable = Some(rest.to_string());
            }
        }
    }
    let merge_after = match (names.as_slice(), unreadable) {
        ([_, _, ..], _) => MergeAfter::Several(names),
        (_, Some(text)) => MergeAfter::Unreadable(text),
        ([one], None) => MergeAfter::One(one.clone()),
        ([], None) => MergeAfter::None,
    };
    BodyLines { held, merge_after }
}

/// `text` without control characters, whole terminal escape sequences
/// included; a tab becomes a space.
pub(super) fn plain(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let after = &rest[first.len_utf8()..];
        rest = match first {
            '\u{1b}' => after_escape(after),
            '\u{9b}' => after_control_sequence(after),
            '\t' => {
                kept.push(' ');
                after
            }
            _ => {
                if !first.is_control() {
                    kept.push(first);
                }
                after
            }
        };
    }
    kept
}

/// What follows the escape sequence whose ESC was just read. An unterminated
/// one loses only its introducer, so it hides no text.
fn after_escape(text: &str) -> &str {
    if let Some(sequence) = text.strip_prefix('[') {
        return after_control_sequence(sequence);
    }
    if let Some(command) = text.strip_prefix(']') {
        // An operating system command ends at BEL or at ESC backslash.
        return match command.find(['\u{7}', '\u{1b}']) {
            Some(end) if command[end..].starts_with('\u{7}') => &command[end + 1..],
            Some(end) => command[end..].strip_prefix("\u{1b}\\").unwrap_or(command),
            None => command,
        };
    }
    let last = text.trim_start_matches(|c| matches!(c, ' '..='/'));
    last.strip_prefix(|c| matches!(c, '0'..='~'))
        .unwrap_or(last)
}

/// What follows a control sequence: parameters, intermediates, a final byte.
fn after_control_sequence(text: &str) -> &str {
    text.trim_start_matches(|c| matches!(c, ' '..='?'))
        .strip_prefix(|c| matches!(c, '@'..='~'))
        .unwrap_or(text)
}

/// The last line a tool said that is not empty: stderr's, or stdout's when
/// stderr is empty.
pub(super) fn last_line(out: &Out) -> String {
    let said = if out.stderr.trim().is_empty() {
        &out.stdout
    } else {
        &out.stderr
    };
    said.lines()
        .rev()
        .map(|line| plain(line).trim().to_string())
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

/// `line` past every quote, list and task marker it opens with, in any order.
fn without_markers(line: &str) -> &str {
    let mut line = line.trim();
    while let Some(rest) = after_marker(line) {
        line = rest.trim_start();
    }
    line
}

/// What follows the one block marker `line` opens with.
fn after_marker(line: &str) -> Option<&str> {
    let quoted_or_task = [">", "[ ]", "[x]", "[X]"]
        .iter()
        .find_map(|mark| line.strip_prefix(mark));
    if quoted_or_task.is_some() {
        return quoted_or_task;
    }
    let numbered = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let rest = if numbered.len() < line.len() {
        numbered.strip_prefix(['.', ')'])
    } else {
        line.strip_prefix(['-', '*', '+'])
    }?;
    rest.starts_with(char::is_whitespace).then_some(rest)
}

/// Emphasis and code marks around a label.
const MARKS: [char; 3] = ['*', '_', '`'];

/// What follows `label:` when `line` starts with it, bare or inside emphasis
/// or code marks: `**held:** x`, `**held**: x`, `**held: x**`.
fn labelled<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let bare = line.trim_start_matches(MARKS);
    let opened = &line[..line.len() - bare.len()];
    if !bare.get(..label.len())?.eq_ignore_ascii_case(label) {
        return None;
    }
    let mut unclosed = opened.len();
    let rest = close_marks(&bare[label.len()..], &mut unclosed);
    let rest = close_marks(rest.strip_prefix(':')?, &mut unclosed);
    if unclosed < opened.len() {
        return Some(rest.trim());
    }
    // Nothing closed around the label: the marks may wrap the whole line.
    let closing: String = opened.chars().rev().collect();
    let rest = rest.trim();
    Some(rest.strip_suffix(&closing).unwrap_or(rest).trim())
}

/// `text` past at most `unclosed` closing marks, which it counts down.
fn close_marks<'a>(mut text: &'a str, unclosed: &mut usize) -> &'a str {
    while *unclosed > 0 {
        let Some(after) = text.strip_prefix(MARKS) else {
            break;
        };
        text = after;
        *unclosed -= 1;
    }
    text
}

fn pr_name(word: &str) -> Option<PrName> {
    let word = word
        .trim_start_matches(['(', '`', '*'])
        .trim_end_matches([')', '.', ';', '`', '*']);
    let (repo, number) = word.split_once('#')?;
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/');
    if !repo.chars().all(plain) || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(PrName {
        repo: (!repo.is_empty()).then(|| repo.to_string()),
        number: number.parse().ok()?,
    })
}

/// What a diff did to one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Other,
}

/// One file of a diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub path: String,
}

/// Files an agent reads as instructions, in any directory and case.
const INSTRUCTION_FILES: [&str; 5] = [
    "SKILL.md",
    "CLAUDE.md",
    "CLAUDE.local.md",
    "AGENTS.md",
    "GEMINI.md",
];

/// Whether every change modifies a documentation file outside a decision
/// record directory that no agent reads as instructions (greengate's
/// `docs-skip` takes modifications only). An empty list is not docs only.
pub fn docs_only(changes: &[Change]) -> bool {
    !changes.is_empty()
        && changes
            .iter()
            .all(|change| change.kind == ChangeKind::Modified && is_doc(&change.path))
}

fn is_doc(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default();
    let documentation = name.rsplit_once('.').is_some_and(|(_, extension)| {
        ["md", "mdx", "rst", "adoc"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    });
    let instructions = INSTRUCTION_FILES
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known));
    documentation
        && !instructions
        && !parts.any(|dir| {
            matches!(dir, "adr" | ".adr")
                || dir.eq_ignore_ascii_case(".claude")
                || dir.eq_ignore_ascii_case("claude-plugin")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(repo: Option<&str>, number: u64) -> PrName {
        PrName {
            repo: repo.map(str::to_string),
            number,
        }
    }

    #[test]
    fn held_lines_are_read_with_and_without_a_marker() {
        let lines = body_lines("intro\n  Held: needs a preview\n- held:\nnot held: no\n");
        assert_eq!(lines.held, ["needs a preview", "held"]);
        assert_eq!(lines.merge_after, MergeAfter::None);
    }

    #[test]
    fn merge_after_names_one_or_several_pull_requests() {
        let one = body_lines("merge-after: greenbelay#12.\nmerge-after: greenbelay#12");
        assert_eq!(
            one.merge_after,
            MergeAfter::One(name(Some("greenbelay"), 12))
        );
        let same = body_lines("Merge-After: #7");
        assert_eq!(same.merge_after, MergeAfter::One(name(None, 7)));
        let two = vec![name(Some("a"), 1), name(Some("o/b"), 2)];
        assert_eq!(
            body_lines("merge-after: a#1 and o/b#2").merge_after,
            MergeAfter::Several(two.clone())
        );
        assert_eq!(
            body_lines("merge-after: a#1\nmerge-after: o/b#2").merge_after,
            MergeAfter::Several(two)
        );
    }

    #[test]
    fn a_merge_after_line_that_cannot_be_read_is_not_no_line() {
        for body in [
            "merge-after:",
            "merge-after: the release",
            "merge-after: a#1 release",
        ] {
            assert!(
                matches!(body_lines(body).merge_after, MergeAfter::Unreadable(_)),
                "{body}"
            );
        }
    }

    #[test]
    fn a_marked_held_line_is_read() {
        for line in [
            "**held:** x",
            "**held**: x",
            "*held:* x",
            "__Held__: x",
            "`held:` x",
            "**`held`**: x",
            "**held: x**",
            "> held: x",
            ">held: x",
            "> > held: x",
            "1. held: x",
            "12) held: x",
            "- held: x",
            "* held: x",
            "+ held: x",
            "- [ ] held: x",
            "- [x] held: x",
            "1. [X] **held:** x",
            "> - [ ] **held**: x",
            "- > 1) held: x",
        ] {
            assert_eq!(body_lines(line).held, ["x"], "{line}");
        }
        assert_eq!(body_lines("**held:**").held, ["held"]);
        assert_eq!(body_lines("held: `a` fails").held, ["`a` fails"]);
        for line in ["1.5 held: x", "beheld: x", "**held** back: x"] {
            assert!(body_lines(line).held.is_empty(), "{line}");
        }
    }

    #[test]
    fn a_marked_merge_after_line_is_read() {
        for line in [
            "**merge-after:** a#1",
            "**merge-after**: a#1",
            "`merge-after:` `a#1`",
            "> merge-after: a#1",
            "1. merge-after: a#1",
            "1) merge-after: a#1",
            "+ merge-after: a#1",
            "> - [ ] _merge-after_: a#1",
            "**merge-after: a#1**",
        ] {
            assert_eq!(
                body_lines(line).merge_after,
                MergeAfter::One(name(Some("a"), 1)),
                "{line}"
            );
        }
        assert_eq!(
            body_lines("**merge-after:**").merge_after,
            MergeAfter::Unreadable(String::new())
        );
    }

    #[test]
    fn control_characters_and_escape_sequences_are_stripped() {
        let dirty = "a\u{1b}[31;1mb\u{1b}[0m\u{7}c\td\u{1b}]0;title\u{7}e\
                     \u{1b}]8;;u\u{1b}\\f\u{1b}(Bg\u{9b}2Jh\r";
        assert_eq!(plain(dirty), "abc defgh");
        let lines = body_lines("\u{1b}[1mheld:\u{1b}[0m look\u{8} here");
        assert_eq!(lines.held, ["look here"]);
        assert_eq!(
            body_lines("merge-after: so\u{1b}[2Jon").merge_after,
            MergeAfter::Unreadable("soon".into())
        );
    }

    fn change(kind: ChangeKind, path: &str) -> Change {
        Change {
            kind,
            path: path.into(),
        }
    }

    fn modified(path: &str) -> Change {
        change(ChangeKind::Modified, path)
    }

    #[test]
    fn docs_only_needs_every_change_to_be_a_document() {
        let docs = ["README.md", "docs/a.MDX", "b.rst", "c.adoc"].map(modified);
        assert!(docs_only(&docs));
        for path in [
            "src/lib.rs",
            ".adr/records/0001-x.md",
            "docs/adr/0001-x.md",
            "Makefile",
        ] {
            let changes = [modified("README.md"), modified(path)];
            assert!(!docs_only(&changes), "{path}");
        }
        assert!(!docs_only(&[]));
    }

    #[test]
    fn docs_only_takes_modifications_only() {
        for kind in [
            ChangeKind::Added,
            ChangeKind::Deleted,
            ChangeKind::Renamed,
            ChangeKind::Other,
        ] {
            assert!(!docs_only(&[change(kind, "README.md")]), "{kind:?}");
        }
    }

    #[test]
    fn agent_instructions_are_not_documentation() {
        for path in [
            "SKILL.md",
            "a/b/skill.md",
            "CLAUDE.md",
            "sub/Claude.Local.md",
            "AGENTS.md",
            "x/gemini.MD",
            ".claude/commands/go.md",
            "pkg/.claude/notes.md",
            "claude-plugin/README.md",
        ] {
            assert!(!docs_only(&[modified(path)]), "{path}");
        }
    }
}
