//! The one cutter of a map's text into sections, shared by the parser
//! (`prose_lines`), `has_handoff` and the merge: a `## ` line outside a
//! fenced code block starts a section, and a fence is a run of three or
//! more `` ` `` or `~` (indented at most three columns) closed by a run of
//! the same character at least as long.

/// Tracks whether a line is prose, one line at a time.
#[derive(Debug, Default)]
struct Fence(Option<(char, usize)>);

impl Fence {
    /// Whether `line` is prose: neither a fence line nor inside a fence.
    fn is_prose(&mut self, line: &str) -> bool {
        let trimmed = line.trim_start();
        let marker = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        if let Some(marker) = marker {
            let run = trimmed.chars().take_while(|c| *c == marker).count();
            if run >= 3 && line.len() - trimmed.len() <= 3 {
                match self.0 {
                    None => self.0 = Some((marker, run)),
                    Some((open, width)) if open == marker && run >= width => self.0 = None,
                    Some(_) => {}
                }
                return false;
            }
        }
        self.0.is_none()
    }
}

/// The lines outside fenced code blocks, with their 0-based index, from
/// line index `from` on.
pub fn prose_lines<'a>(lines: &[&'a str], from: usize) -> Vec<(usize, &'a str)> {
    let mut fence = Fence::default();
    lines
        .iter()
        .enumerate()
        .skip(from)
        .filter(|(_, raw)| fence.is_prose(raw))
        .map(|(index, raw)| (index, *raw))
        .collect()
}

/// The title of the dated log section that closes a session's work.
pub const HANDOFF_SECTION: &str = "Handoff";

/// The title of a `## ` heading line, trimmed.
pub fn heading_title(line: &str) -> Option<&str> {
    line.strip_prefix("## ").map(str::trim)
}

/// What a cut section is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionId {
    /// The `+++` … `+++` block at the top, empty when there is none.
    FrontMatter,
    /// The text before the first `## ` heading, empty when there is none.
    Preamble,
    /// A `## <title>` section, its heading line first.
    Heading(String),
}

impl SectionId {
    /// How a reason names the section.
    pub fn label(&self) -> String {
        match self {
            Self::FrontMatter => "front matter".to_string(),
            Self::Preamble => "text above the first heading".to_string(),
            Self::Heading(title) => title.clone(),
        }
    }
}

/// One section: its lines, each with its line terminator.
#[derive(Debug, Clone)]
pub struct Section<'a> {
    pub id: SectionId,
    pub lines: Vec<&'a str>,
}

/// `text` cut into front matter, preamble and one section per `## `
/// heading outside a fence, in order. Joining every section's lines gives
/// `text` back.
pub fn cut(text: &str) -> Vec<Section<'_>> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let front_end = if lines.first().is_some_and(|l| l.trim_end() == "+++") {
        lines
            .iter()
            .skip(1)
            .position(|l| l.trim_end() == "+++")
            .map_or(0, |at| at + 2)
    } else {
        0
    };
    let mut sections = vec![
        Section {
            id: SectionId::FrontMatter,
            lines: lines[..front_end].to_vec(),
        },
        Section {
            id: SectionId::Preamble,
            lines: Vec::new(),
        },
    ];
    let mut fence = Fence::default();
    for line in &lines[front_end..] {
        let title = fence.is_prose(line).then(|| heading_title(line)).flatten();
        match title {
            Some(title) => sections.push(Section {
                id: SectionId::Heading(title.to_string()),
                lines: vec![line],
            }),
            None => {
                if let Some(last) = sections.last_mut() {
                    last.lines.push(line);
                }
            }
        }
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_joins_back_to_its_text() {
        let text = "+++\nstatus = \"x\"\n+++\nintro\n## A\n```\n## not\n```\nbody\n## B\n";
        let sections = cut(text);
        let joined: String = sections
            .iter()
            .flat_map(|s| s.lines.iter().copied())
            .collect();
        assert_eq!(joined, text);
        let ids: Vec<SectionId> = sections.into_iter().map(|s| s.id).collect();
        assert_eq!(
            ids,
            vec![
                SectionId::FrontMatter,
                SectionId::Preamble,
                SectionId::Heading("A".into()),
                SectionId::Heading("B".into()),
            ]
        );
    }

    #[test]
    fn a_longer_fence_is_closed_only_by_an_equal_or_longer_run() {
        let lines = ["````", "```", "## x", "````", "## y"];
        let kept: Vec<usize> = prose_lines(&lines, 0).into_iter().map(|(i, _)| i).collect();
        assert_eq!(kept, vec![4]);
    }

    /// A run indented four columns is indented code, not a fence: the old
    /// `prose_lines` toggled on it at any indent, and hid the heading.
    #[test]
    fn a_run_indented_four_columns_is_not_a_fence() {
        let lines = ["    ```", "## x", "    ```", "## y"];
        let kept: Vec<usize> = prose_lines(&lines, 0).into_iter().map(|(i, _)| i).collect();
        assert_eq!(kept, vec![0, 1, 2, 3]);
    }
}
