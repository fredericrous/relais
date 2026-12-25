//! What one inbox line asks for: the programme and the name of its ticket.
//! Pure.

use chrono::NaiveDate;

use super::super::inbox::InboxLine;
use super::super::ticket::{name_slug, QUESTION_HEADING};

/// Days after which any session may file another session's line.
const ORPHAN_DAYS: i64 = 2;

/// The longest name cut from a line's text.
const NAME_LIMIT: usize = 72;

/// Which programme a line names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SlugHint {
    /// `new-ticket <slug>: <name>`.
    Named(String),
    /// `file in <slug> …`, which counts only when that map exists.
    FileIn(String),
    Unnamed,
}

impl SlugHint {
    pub(super) fn slug(&self) -> Option<&str> {
        match self {
            Self::Named(slug) | Self::FileIn(slug) => Some(slug),
            Self::Unnamed => None,
        }
    }
}

/// What a ticket's body must hold for the line to count as filed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Proof {
    /// The line's whole text.
    Text,
    /// The name as the ticket's heading (a `new-ticket` line).
    Heading,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) hint: SlugHint,
    pub(super) name: String,
    pub(super) name_slug: String,
    pub(super) proof: Proof,
}

/// Whether the line is this run's to file without `--all`.
pub(super) fn is_ours_or_orphan(line: &InboxLine, session8: &str, today: NaiveDate) -> bool {
    line.session == session8 || (today - line.date).num_days() >= ORPHAN_DAYS
}

fn is_slug(word: &str) -> bool {
    !word.is_empty()
        && word
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn quoted(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once('"')?;
    let (inside, _) = rest.split_once('"')?;
    Some(inside.trim()).filter(|name| !name.is_empty())
}

/// `text` up to its first sentence or aside, at most [`NAME_LIMIT`]
/// characters and cut between words.
fn leading(text: &str) -> String {
    let end = [". ", "; ", " ("]
        .iter()
        .filter_map(|mark| text.find(mark))
        .min()
        .unwrap_or(text.len());
    let head = text[..end].trim();
    let Some((limit, next)) = head.char_indices().nth(NAME_LIMIT) else {
        return head.to_string();
    };
    let cut = &head[..limit];
    let cut = if next == ' ' {
        cut
    } else {
        cut.rsplit_once(' ').map_or(cut, |(words, _)| words)
    };
    cut.trim_end_matches([' ', ',', ':', '-']).to_string()
}

/// The footer a filed ticket's Question ends with.
pub(super) const FOOTER: &str = "Filed from the inbox line of ";

/// The text of a ticket's `## Question`, without the inbox footer.
pub(super) fn question_of(body: &str) -> Option<String> {
    let mut lines = body
        .lines()
        .skip_while(|line| line.trim_end() != QUESTION_HEADING)
        .skip(1)
        .skip_while(|line| line.trim().is_empty());
    let first = lines.next()?;
    let question: Vec<&str> = std::iter::once(first)
        .chain(lines.take_while(|line| !line.starts_with("## ") && !line.starts_with(FOOTER)))
        .collect();
    Some(question.join("\n").trim().to_string())
}

/// `None` when the text gives no name with a letter or digit, or a
/// `new-ticket` line names no usable programme.
pub(super) fn asked(text: &str) -> Option<Asked> {
    let (hint, name, proof) = match text.strip_prefix("new-ticket ") {
        Some(rest) => {
            let (slug, name) = rest.split_once(": ")?;
            if !is_slug(slug) {
                return None;
            }
            (
                SlugHint::Named(slug.to_string()),
                name.trim().to_string(),
                Proof::Heading,
            )
        }
        None => {
            let hint = text
                .strip_prefix("file in ")
                .and_then(|rest| rest.split_whitespace().next())
                .map(|word| word.trim_end_matches([':', ',', '.', ';']))
                .filter(|word| is_slug(word))
                .map_or(SlugHint::Unnamed, |word| SlugHint::FileIn(word.to_string()));
            // Only a `file in` line quotes its title; elsewhere a quote is
            // whatever the text talks about.
            let title = match &hint {
                SlugHint::FileIn(_) => quoted(text),
                SlugHint::Named(_) | SlugHint::Unnamed => None,
            };
            let name = title.map_or_else(|| leading(text), str::to_string);
            (hint, name, Proof::Text)
        }
    };
    let name_slug = name_slug(&name);
    (!name_slug.is_empty()).then_some(Asked {
        hint,
        name,
        name_slug,
        proof,
    })
}

#[cfg(test)]
mod tests {
    use super::super::super::inbox::parse_line;
    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("a date")
    }

    #[test]
    fn every_line_shape_reads() {
        let plain = parse_line("2026-12-20 0123abcd Fix the queue").expect("plain");
        assert_eq!(plain.session, "0123abcd");
        assert_eq!(plain.date, day("2026-12-20"));
        assert_eq!(plain.due, None);
        assert_eq!(plain.text, "Fix the queue");
        let due = parse_line("- 2026-12-20 0123abcd due=2027-01-02 Look again").expect("due");
        assert_eq!(due.due, Some(day("2027-01-02")));
        assert_eq!(due.text, "Look again");
    }

    #[test]
    fn other_shapes_are_unreadable() {
        for raw in [
            "Fix the queue",
            "2026-13-40 0123abcd x",
            "2026-12-20 HANDOFF:: merged",
            "2026-12-20 0123abcd",
            "2026-12-20 0123abcd due=soon x",
            "2026-12-20 0123abcd a\tb",
        ] {
            assert_eq!(parse_line(raw), None, "{raw}");
        }
        assert_eq!(asked("???"), None);
        assert_eq!(asked("new-ticket ../x: name"), None);
    }

    #[test]
    fn a_name_is_the_quoted_title_else_the_first_clause_cut_between_words() {
        let name = |text: &str| asked(text).expect("asked").name;
        assert_eq!(name("file in demo once: \"Drain it\" (now)"), "Drain it");
        assert_eq!(name("The \"Email\" label. Now"), "The \"Email\" label");
        assert_eq!(name("Fix the queue. It stalls"), "Fix the queue");
        assert_eq!(name("Fix the queue; then"), "Fix the queue");
        assert_eq!(name("Fix the queue (again)"), "Fix the queue");
        let long = "word ".repeat(30);
        assert_eq!(name(&long), "word ".repeat(14).trim_end());
        let comma = format!("{}word, {}", "word ".repeat(13), "word ".repeat(9));
        assert_eq!(name(&comma), "word ".repeat(14).trim_end());
    }

    #[test]
    fn the_programme_comes_from_the_line() {
        let new = asked("new-ticket demo: Fix it").expect("new-ticket");
        assert_eq!(new.hint, SlugHint::Named("demo".to_string()));
        assert_eq!(new.name, "Fix it");
        assert_eq!(new.proof, Proof::Heading);
        let filed = asked("file in demo: the queue stalls").expect("file in");
        assert_eq!(filed.hint, SlugHint::FileIn("demo".to_string()));
        assert_eq!(asked("plain").expect("plain").hint, SlugHint::Unnamed);
    }

    #[test]
    fn a_question_is_the_whole_section_without_the_footer() {
        let body = "# T\n\n## Question\n\nFix it\n\nFiled from the inbox line of x.\n";
        assert_eq!(question_of(body).as_deref(), Some("Fix it"));
        let longer = "## Question\n\nFix it\nand more\n\n## Resolution\n\ndone\n";
        assert_eq!(question_of(longer).as_deref(), Some("Fix it\nand more"));
        assert_eq!(question_of("# T\n"), None);
    }

    #[test]
    fn a_line_is_ours_or_an_orphan_after_two_days() {
        let line = parse_line("2026-12-20 aaaaaaaa x").expect("line");
        assert!(is_ours_or_orphan(&line, "aaaaaaaa", day("2026-12-20")));
        assert!(!is_ours_or_orphan(&line, "bbbbbbbb", day("2026-12-21")));
        assert!(is_ours_or_orphan(&line, "bbbbbbbb", day("2026-12-22")));
    }
}
