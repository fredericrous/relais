//! What a pull request's body and a diff's path list say, read without a
//! process: the `held:` and `merge-after:` lines, and the docs-only test.

use serde::{Deserialize, Serialize};

/// A pull request named in a `merge-after:` line: `<repo>#<n>`, or `#<n>`
/// for one of the same repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrName {
    pub repo: Option<String>,
    pub number: u64,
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
/// carry a list marker; the label is read in any case.
pub fn body_lines(body: &str) -> BodyLines {
    let mut held = Vec::new();
    let mut names: Vec<PrName> = Vec::new();
    let mut unreadable = None;
    for line in body.lines().map(without_marker) {
        if let Some(reason) = labelled(line, "held:") {
            let reason = if reason.is_empty() { "held" } else { reason };
            held.push(reason.to_string());
        } else if let Some(rest) = labelled(line, "merge-after:") {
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

fn without_marker(line: &str) -> &str {
    let line = line.trim();
    line.strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .unwrap_or(line)
        .trim_start()
}

/// What follows `label` when `line` starts with it.
fn labelled<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let prefix = line.get(..label.len())?;
    prefix
        .eq_ignore_ascii_case(label)
        .then(|| line[label.len()..].trim())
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

/// Whether every path of a diff is a documentation file outside a decision
/// record directory (greengate's `docs-skip` set). A rename is listed under
/// both its names. An empty list is not docs only.
pub fn docs_only<S: AsRef<str>>(paths: &[S]) -> bool {
    !paths.is_empty() && paths.iter().all(|path| is_doc(path.as_ref()))
}

fn is_doc(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default();
    let documentation = name.rsplit_once('.').is_some_and(|(_, extension)| {
        ["md", "mdx", "rst", "adoc"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    });
    documentation && !parts.any(|dir| matches!(dir, "adr" | ".adr"))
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
    fn docs_only_needs_every_path_to_be_a_document() {
        assert!(docs_only(&["README.md", "docs/a.MDX", "b.rst", "c.adoc"]));
        assert!(!docs_only(&["README.md", "src/lib.rs"]));
        assert!(!docs_only(&[".adr/records/0001-x.md"]));
        assert!(!docs_only(&["docs/adr/0001-x.md"]));
        assert!(!docs_only(&["Makefile"]));
        assert!(!docs_only::<&str>(&[]));
    }
}
