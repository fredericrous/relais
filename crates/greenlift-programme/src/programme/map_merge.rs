//! A three-way merge of one programme `map.md`, pure: three texts in, a
//! merged text or the reasons it refused out. It acts where git's own text
//! merge stops and decides only the cases the table of conflict shapes
//! names (docs/plans/2026-12-18-programme-map-merge-driver.md); everything
//! else is refused, never guessed.
//!
//! Sections are matched by heading. `## Decisions so far` and `## Handoff`
//! are merged entry by entry; any other section changed on both sides is
//! refused.

use super::model::MAP_SECTION_ORDER;
use super::parse::parse_map;
use super::sections::{cut, Section, SectionId, HANDOFF_SECTION};

/// The title of the section whose entries are keyed by ticket id.
const DECISIONS_SECTION: &str = "Decisions so far";

/// More entries than this in one section are refused: the entry matcher
/// keeps a table of `base × side` cells, and a merge driver runs on every
/// rebase step.
const MAX_ENTRIES: usize = 2000;

/// What a merge came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapMerge {
    /// The merged text.
    Merged(String),
    /// One reason per line the person has to resolve by hand. The reasons
    /// are text on purpose: the driver prints them and the `map_merge`
    /// journal records them as written, and nothing branches on them.
    Refused(Vec<String>),
}

/// Merge `a` and `b`, two descendants of `base`. In a rebase `a` is the
/// branch being rebased onto and `b` is the replayed commit.
pub fn merge(base: &[u8], a: &[u8], b: &[u8]) -> MapMerge {
    let (Ok(base), Ok(a), Ok(b)) = (
        std::str::from_utf8(base),
        std::str::from_utf8(a),
        std::str::from_utf8(b),
    ) else {
        return refuse("not UTF-8");
    };
    if base.is_empty() {
        return refuse("no common ancestor: the map was added on both sides");
    }
    // A file with any CRLF line counts as CRLF. Entry text is copied byte
    // for byte, so a file mixing both keeps each line's own ending; only
    // the separators the merge writes itself use `eol`.
    let crlf = |text: &str| text.contains("\r\n");
    if crlf(base) != crlf(a) || crlf(a) != crlf(b) {
        return refuse("line endings differ");
    }
    let eol = if crlf(a) { "\r\n" } else { "\n" };
    let final_eol = final_eol(base, a, b);
    let (base, a, b) = (ended(base, eol), ended(a, eol), ended(b, eol));
    let (base_cut, a_cut, b_cut) = (cut(&base), cut(&a), cut(&b));
    let mut repeated = Vec::new();
    for (name, sections) in [("base", &base_cut), ("a", &a_cut), ("b", &b_cut)] {
        for title in repeated_titles(sections) {
            repeated.push(format!("`## {title}` appears twice in {name}"));
        }
    }
    if !repeated.is_empty() {
        return refuse(&format!("sections differ: {}", repeated.join(", ")));
    }
    let ids = |sections: &[Section<'_>]| -> Vec<SectionId> {
        sections.iter().map(|s| s.id.clone()).collect()
    };
    let (base_ids, a_ids, b_ids) = (ids(&base_cut), ids(&a_cut), ids(&b_cut));
    let structure = if a_ids == b_ids || b_ids == base_ids {
        a_ids.clone()
    } else if a_ids == base_ids {
        b_ids.clone()
    } else {
        return refuse(&format!(
            "sections differ: base has {}; a has {}; b has {}",
            titles(&base_ids),
            titles(&a_ids),
            titles(&b_ids)
        ));
    };
    let text_of = |sections: &[Section<'_>], id: &SectionId| -> Option<String> {
        sections
            .iter()
            .find(|s| &s.id == id)
            .map(|s| s.lines.concat())
    };
    let mut reasons = Vec::new();
    for id in base_ids.iter().filter(|id| !structure.contains(id)) {
        let kept = text_of(&base_cut, id);
        let changed = |sections: &[Section<'_>]| {
            text_of(sections, id).is_some_and(|text| Some(&text) != kept.as_ref())
        };
        if changed(&a_cut) || changed(&b_cut) {
            reasons.push(format!(
                "sections differ: {} removed on one side and changed on the other",
                id.label()
            ));
        }
    }
    let mut merged = String::new();
    for id in &structure {
        let versions = (
            text_of(&base_cut, id),
            text_of(&a_cut, id),
            text_of(&b_cut, id),
        );
        match merge_section(id, versions, eol) {
            Ok(Some(text)) => merged.push_str(&text),
            Ok(None) => {}
            Err(found) => reasons.extend(found),
        }
    }
    if !reasons.is_empty() {
        return MapMerge::Refused(reasons);
    }
    let guard = heading_guard(&merged);
    if !guard.is_empty() {
        return MapMerge::Refused(guard);
    }
    let problems = parse_map(&merged).1.len();
    let worse = parse_map(&a).1.len().max(parse_map(&b).1.len());
    if problems > worse {
        return refuse(&format!(
            "the merge has {problems} map problems, more than either side ({worse})"
        ));
    }
    if !final_eol {
        if let Some(stripped) = merged.strip_suffix(eol) {
            merged.truncate(stripped.len());
        }
    }
    MapMerge::Merged(merged)
}

/// Why a text-merge result that git reported clean must still not be
/// written: the heading guard of step 0, or more `parse_map` problems than
/// the worse of the two sides. Empty when the text may stand.
pub fn clean_text_objections(merged: &str, a: &str, b: &str) -> Vec<String> {
    let guard = heading_guard(merged);
    if !guard.is_empty() {
        return guard;
    }
    let problems = parse_map(merged).1.len();
    let worse = parse_map(a).1.len().max(parse_map(b).1.len());
    if problems > worse {
        return vec![format!(
            "the merge has {problems} map problems, more than either side ({worse})"
        )];
    }
    Vec::new()
}

/// The heading rules of step 0: no `## ` heading twice, and the headings
/// of `MAP_SECTION_ORDER` in order. Applies whatever the inputs were.
pub(crate) fn heading_guard(text: &str) -> Vec<String> {
    let sections = cut(text);
    let mut reasons: Vec<String> = repeated_titles(&sections)
        .into_iter()
        .map(|title| format!("section `## {title}` appears twice"))
        .collect();
    let mut furthest = 0;
    for section in &sections {
        let SectionId::Heading(title) = &section.id else {
            continue;
        };
        let Some(position) = MAP_SECTION_ORDER.iter().position(|s| s == title) else {
            continue;
        };
        if position < furthest {
            reasons.push(format!("section `## {title}` is out of order"));
        }
        furthest = furthest.max(position);
    }
    reasons
}

/// Whether the result ends with a line terminator, merged three ways like
/// any other change: the side that changed it wins.
fn final_eol(base: &str, a: &str, b: &str) -> bool {
    let ends = |text: &str| text.ends_with('\n');
    if ends(a) == ends(base) {
        ends(b)
    } else {
        ends(a)
    }
}

fn refuse(reason: &str) -> MapMerge {
    MapMerge::Refused(vec![reason.to_string()])
}

fn ended(text: &str, eol: &str) -> String {
    if text.is_empty() || text.ends_with('\n') {
        text.to_string()
    } else {
        format!("{text}{eol}")
    }
}

fn repeated_titles(sections: &[Section<'_>]) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    let mut repeated: Vec<String> = Vec::new();
    for section in sections {
        if let SectionId::Heading(title) = &section.id {
            if seen.contains(&title.as_str()) && !repeated.contains(title) {
                repeated.push(title.clone());
            }
            seen.push(title);
        }
    }
    repeated
}

fn titles(ids: &[SectionId]) -> String {
    ids.iter()
        .filter_map(|id| match id {
            SectionId::Heading(title) => Some(format!("`## {title}`")),
            SectionId::FrontMatter | SectionId::Preamble => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// One section across the three versions: taken from the side that
/// changed it, or merged entry by entry when both did.
fn merge_section(
    id: &SectionId,
    (base, a, b): (Option<String>, Option<String>, Option<String>),
    eol: &str,
) -> Result<Option<String>, Vec<String>> {
    if a == b || b == base {
        return Ok(a);
    }
    if a == base {
        return Ok(b);
    }
    let kind = match id {
        SectionId::Heading(title) if title == DECISIONS_SECTION => Some(Kind::Decisions),
        SectionId::Heading(title) if title == HANDOFF_SECTION => Some(Kind::Handoff),
        SectionId::Heading(_) | SectionId::FrontMatter | SectionId::Preamble => None,
    };
    match (kind, base, a, b) {
        (Some(kind), Some(base), Some(a), Some(b)) => {
            merge_entries_of(kind, &base, &a, &b, eol).map(Some)
        }
        (None, _, _, _)
        | (Some(_), None, _, _)
        | (Some(_), Some(_), None, _)
        | (Some(_), Some(_), Some(_), None) => Err(vec![format!(
            "section {} changed on both sides",
            id.label()
        )]),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Decisions,
    Handoff,
}

/// What identifies an entry across versions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    /// The stem of a decision bullet's first `](<stem>.md)` link.
    Link(String),
    /// The exact text of an entry with no link.
    Text(String),
}

/// An entry's key and how many entries before it in its version share
/// that key, so repeated keys match in order of appearance.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    key: Key,
    occurrence: usize,
}

/// A decision bullet with its continuation lines, a handoff paragraph, or
/// one stray line.
#[derive(Debug, Clone)]
struct Entry {
    /// What two versions of the entry share.
    token: Token,
    /// How a reason names the entry.
    label: String,
    /// Its lines, no blank line among them.
    text: String,
    /// The blank lines between it and the next entry in its own version;
    /// none for the last one.
    sep: Option<String>,
    /// The `YYYY-MM-DD` a handoff entry opens with.
    date: Option<String>,
}

struct Body {
    heading: String,
    lead: String,
    entries: Vec<Entry>,
    trail: String,
}

fn leading_date(text: &str) -> Option<String> {
    let head = text.get(..10)?;
    let shaped = head.bytes().enumerate().all(|(at, byte)| match at {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    let continues = text.as_bytes().get(10).is_some_and(u8::is_ascii_digit);
    (shaped && !continues).then(|| head.to_string())
}

fn first_words(text: &str) -> String {
    text.split_whitespace()
        .take(6)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The stem of the first `](<stem>.md)` link of a line with no `/`.
fn link_stem(text: &str) -> Option<&str> {
    text.split("](").skip(1).find_map(|rest| {
        let target = rest.split(')').next()?;
        let stem = target.strip_suffix(".md")?;
        (!stem.is_empty() && !stem.contains('/')).then_some(stem)
    })
}

fn handoff_entry(text: String, sep: Option<String>) -> Entry {
    let date = leading_date(&text);
    Entry {
        token: Token {
            key: Key::Text(text.clone()),
            occurrence: 0,
        },
        label: date.clone().unwrap_or_else(|| first_words(&text)),
        text,
        sep,
        date,
    }
}

/// A decision entry; its occurrence is numbered by `parse_body`.
fn decision_entry(text: String, sep: Option<String>) -> Entry {
    let bulleted = text.starts_with("- ") || text.starts_with("* ");
    let (key, label) = match bulleted.then(|| link_stem(&text)).flatten() {
        Some(stem) => (Key::Link(stem.to_string()), stem.to_string()),
        None => (Key::Text(text.clone()), first_words(&text)),
    };
    Entry {
        token: Token { key, occurrence: 0 },
        label,
        text,
        sep,
        date: None,
    }
}

fn parse_body(text: &str, kind: Kind) -> Body {
    let mut lines = text.split_inclusive('\n');
    let heading = lines.next().unwrap_or_default().to_string();
    let mut groups: Vec<(String, Option<String>)> = Vec::new();
    let mut lead = String::new();
    let mut pending = String::new();
    let mut open = false;
    for line in lines {
        if line.trim().is_empty() {
            pending.push_str(line);
            open = false;
            continue;
        }
        let continues = open
            && match kind {
                Kind::Handoff => true,
                Kind::Decisions => line.starts_with([' ', '\t']),
            };
        if continues {
            if let Some((group, _)) = groups.last_mut() {
                group.push_str(line);
            }
            continue;
        }
        if let Some((_, sep)) = groups.last_mut() {
            *sep = Some(std::mem::take(&mut pending));
        } else {
            lead = std::mem::take(&mut pending);
        }
        groups.push((line.to_string(), None));
        open = match kind {
            Kind::Handoff => true,
            Kind::Decisions => line.starts_with("- ") || line.starts_with("* "),
        };
    }
    if groups.is_empty() {
        lead = std::mem::take(&mut pending);
    }
    let mut entries: Vec<Entry> = groups
        .into_iter()
        .map(|(text, sep)| match kind {
            Kind::Handoff => handoff_entry(text, sep),
            Kind::Decisions => decision_entry(text, sep),
        })
        .collect();
    if kind == Kind::Decisions {
        let mut seen: std::collections::HashMap<Key, usize> = std::collections::HashMap::new();
        for entry in &mut entries {
            let count = seen.entry(entry.token.key.clone()).or_insert(0);
            entry.token.occurrence = *count;
            *count += 1;
        }
    }
    Body {
        heading,
        lead,
        entries,
        trail: pending,
    }
}

/// Read as the entry `X` it adds, a base paragraph `P` that a side
/// version has as `X` followed by `P`, or `P` followed by `X`, with no
/// blank line between and `X` opening with a date.
fn split_glued(base: &[Entry], side: Vec<Entry>) -> Vec<Entry> {
    let mut out = Vec::new();
    for entry in side {
        if base.iter().any(|p| p.text == entry.text) {
            out.push(entry);
            continue;
        }
        let split = base.iter().find_map(|p| {
            let rest = entry.text.strip_suffix(p.text.as_str());
            if let Some(x) = rest.filter(|x| x.ends_with('\n') && leading_date(x).is_some()) {
                let added = handoff_entry(x.to_string(), None);
                return Some([added, handoff_entry(p.text.clone(), entry.sep.clone())]);
            }
            let rest = entry.text.strip_prefix(p.text.as_str());
            rest.filter(|x| leading_date(x).is_some()).map(|x| {
                [
                    handoff_entry(p.text.clone(), None),
                    handoff_entry(x.to_string(), entry.sep.clone()),
                ]
            })
        });
        match split {
            Some(pair) => out.extend(pair),
            None => out.push(entry),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Newest,
    Oldest,
    Unknown,
}

fn dates(entries: &[Entry]) -> Vec<&str> {
    entries.iter().filter_map(|e| e.date.as_deref()).collect()
}

fn direction_of(dated: &[&str]) -> Option<Direction> {
    if dated.len() < 2 {
        None
    } else if dated.windows(2).all(|w| w[0] >= w[1]) {
        Some(Direction::Newest)
    } else if dated.windows(2).all(|w| w[0] <= w[1]) {
        Some(Direction::Oldest)
    } else {
        Some(Direction::Unknown)
    }
}

fn direction(base: &[Entry], a: &[Entry], b: &[Entry]) -> Direction {
    let richer = if dates(b).len() > dates(a).len() {
        b
    } else {
        a
    };
    direction_of(&dates(base))
        .or_else(|| direction_of(&dates(richer)))
        .unwrap_or(Direction::Unknown)
}

/// The pairs of entries two lists share, in order, by token.
fn shared(base: &[Entry], side: &[Entry]) -> Vec<(usize, usize)> {
    let (base_len, side_len) = (base.len(), side.len());
    let mut longest = vec![vec![0u32; side_len + 1]; base_len + 1];
    for i in (0..base_len).rev() {
        for j in (0..side_len).rev() {
            longest[i][j] = if base[i].token == side[j].token {
                longest[i + 1][j + 1] + 1
            } else {
                longest[i + 1][j].max(longest[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut pairs = Vec::new();
    while i < base_len && j < side_len {
        if base[i].token == side[j].token {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if longest[i + 1][j] >= longest[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// What one side did to the base entries `start..end`: it replaced them
/// with `repl`. An addition has `start == end`.
#[derive(Debug, Clone)]
struct Hunk {
    start: usize,
    end: usize,
    repl: Vec<Entry>,
}

impl Hunk {
    fn is_insert(&self) -> bool {
        self.start == self.end
    }

    fn same_as(&self, other: &Self) -> bool {
        self.start == other.start
            && self.end == other.end
            && self.repl.len() == other.repl.len()
            && self
                .repl
                .iter()
                .zip(&other.repl)
                .all(|(x, y)| x.text == y.text)
    }
}

fn hunks(base: &[Entry], side: &[Entry]) -> Vec<Hunk> {
    let unchanged = shared(base, side)
        .into_iter()
        .filter(|&(i, j)| base[i].text == side[j].text);
    let mut out = Vec::new();
    let (mut next_base, mut next_side) = (0, 0);
    for (i, j) in unchanged.chain(std::iter::once((base.len(), side.len()))) {
        if next_base < i || next_side < j {
            out.push(Hunk {
                start: next_base,
                end: i,
                repl: side[next_side..j].to_vec(),
            });
        }
        next_base = i + 1;
        next_side = j + 1;
    }
    out
}

struct Context<'a> {
    kind: Kind,
    base: &'a [Entry],
    direction: Direction,
}

impl Context<'_> {
    fn interact(&self, a_hunk: &Hunk, b_hunk: &Hunk) -> bool {
        let overlap = a_hunk.start < b_hunk.end && b_hunk.start < a_hunk.end;
        let same_gap = a_hunk.is_insert() && b_hunk.is_insert() && a_hunk.start == b_hunk.start;
        let boundary = |ins: &Hunk, rep: &Hunk| {
            ins.is_insert() && !rep.is_insert() && (ins.start == rep.start || ins.start == rep.end)
        };
        overlap || same_gap || boundary(a_hunk, b_hunk) || boundary(b_hunk, a_hunk)
    }

    fn conflict(&self, a_hunk: &Hunk, b_hunk: &Hunk) -> String {
        let at = a_hunk
            .start
            .max(b_hunk.start)
            .min(self.base.len().saturating_sub(1));
        let label = self.base.get(at).map_or("", |e| e.label.as_str());
        match self.kind {
            Kind::Decisions => format!("entry {label} changed on both sides"),
            Kind::Handoff => {
                let all = |h: &Hunk| h.start == 0 && h.end == self.base.len();
                if self.base.len() >= 2 && all(a_hunk) && all(b_hunk) {
                    "both sides replaced the handoff".to_string()
                } else {
                    format!("handoff entry {label} changed on both sides")
                }
            }
        }
    }

    /// The hunk both sides make together, or the reason they cannot.
    fn resolve(&self, a_hunk: &Hunk, b_hunk: &Hunk) -> Result<Hunk, String> {
        if a_hunk.same_as(b_hunk) {
            return Ok(a_hunk.clone());
        }
        let overlap = a_hunk.start < b_hunk.end && b_hunk.start < a_hunk.end;
        if overlap {
            return Err(self.conflict(a_hunk, b_hunk));
        }
        let start = a_hunk.start.min(b_hunk.start);
        let end = a_hunk.end.max(b_hunk.end);
        let a_first = if a_hunk.is_insert() && b_hunk.is_insert() {
            true
        } else if a_hunk.is_insert() {
            a_hunk.start == b_hunk.start
        } else {
            b_hunk.start != a_hunk.start
        };
        // An entry both sides wrote, beside other changes (row 2 beyond
        // two identical runs, which `same_as` took above): no corpus merge
        // shows one, so it is refused rather than kept once or twice.
        let both_wrote = b_hunk
            .repl
            .iter()
            .find(|entry| a_hunk.repl.iter().any(|other| other.text == entry.text));
        if let Some(entry) = both_wrote {
            return Err(format!("entry {} added on both sides", entry.label));
        }
        let b_run: Vec<Entry> = b_hunk.repl.clone();
        let repl = match self.kind {
            Kind::Decisions if a_first => [a_hunk.repl.clone(), b_run].concat(),
            Kind::Decisions => [b_run, a_hunk.repl.clone()].concat(),
            Kind::Handoff => {
                let at = if a_hunk.is_insert() {
                    a_hunk.start
                } else {
                    b_hunk.start
                };
                // Which run is new entries, when only one is: on a date
                // tie it goes to the newer end of the log, above or below
                // the entries the other side rewrote.
                let a_new =
                    (a_hunk.is_insert() != b_hunk.is_insert()).then_some(a_hunk.is_insert());
                self.by_date(&a_hunk.repl, &b_run, at, a_new)?
            }
        };
        Ok(Hunk { start, end, repl })
    }

    fn by_date(
        &self,
        a: &[Entry],
        b: &[Entry],
        at: usize,
        a_new: Option<bool>,
    ) -> Result<Vec<Entry>, String> {
        if a.is_empty() || b.is_empty() {
            return Ok([a, b].concat());
        }
        if let Some(undated) = a.iter().chain(b).find(|e| e.date.is_none()) {
            return Err(format!(
                "handoff entry {} has no date; order unknown",
                undated.label
            ));
        }
        // Entries both sides added at one place (a_new is None) merge only
        // where the corpus shows it: a newest-first log, or a log of
        // unknown direction at its start (rows 6 and 8). An oldest-first
        // log, or the end of an unknown one (row 7, row 8's other half),
        // has no corpus merge and is refused. New entries on one side
        // beside the other side's rewrite (row 9) are placed by date in any
        // known direction, and at either end of an unknown log.
        let both_added = a_new.is_none();
        let direction = match self.direction {
            Direction::Unknown if at == 0 => Direction::Newest,
            Direction::Unknown if at == self.base.len() && !both_added => Direction::Oldest,
            Direction::Unknown => return Err("handoff order unknown".to_string()),
            Direction::Oldest if both_added => {
                return Err(
                    "handoff entries added at one place on both sides of an oldest-first log"
                        .to_string(),
                )
            }
            Direction::Newest => Direction::Newest,
            Direction::Oldest => Direction::Oldest,
        };
        let (mut i, mut j) = (0, 0);
        let mut out = Vec::new();
        while i < a.len() && j < b.len() {
            let newest = direction == Direction::Newest;
            let take_a = if a[i].date == b[j].date {
                match a_new {
                    Some(true) => newest,
                    Some(false) | None => !newest,
                }
            } else if newest {
                a[i].date > b[j].date
            } else {
                a[i].date < b[j].date
            };
            if take_a {
                out.push(a[i].clone());
                i += 1;
            } else {
                out.push(b[j].clone());
                j += 1;
            }
        }
        out.extend_from_slice(&a[i..]);
        out.extend_from_slice(&b[j..]);
        Ok(out)
    }
}

/// An id taken twice: the same ticket key added on both sides with
/// different text.
fn keys_added_twice(a: &[Hunk], b: &[Hunk]) -> Vec<String> {
    let mut reasons = Vec::new();
    for a_hunk in a.iter().filter(|h| h.is_insert()) {
        for b_hunk in b.iter().filter(|h| h.is_insert()) {
            for ex in &a_hunk.repl {
                for ey in &b_hunk.repl {
                    let linked = matches!(ex.token.key, Key::Link(_));
                    if linked && ex.token == ey.token && ex.text != ey.text {
                        reasons.push(format!(
                            "key {} added twice with different text; renumber one (programme check --with-ref)",
                            ex.label
                        ));
                    }
                }
            }
        }
    }
    reasons
}

/// A ticket key the merge left twice, because both sides added it in
/// different places.
fn repeated_keys(entries: &[Entry]) -> Vec<String> {
    let mut reasons: Vec<String> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let twice = matches!(entry.token.key, Key::Link(_))
            && entries[..at].iter().any(|e| e.token == entry.token);
        if twice {
            reasons.push(format!(
                "key {} added twice in different places; renumber one (programme check --with-ref)",
                entry.label
            ));
        }
    }
    reasons
}

fn merge_entry_lists(
    kind: Kind,
    base: &[Entry],
    a: &[Entry],
    b: &[Entry],
) -> Result<Vec<Entry>, Vec<String>> {
    let (ha, hb) = (hunks(base, a), hunks(base, b));
    if kind == Kind::Decisions {
        let twice = keys_added_twice(&ha, &hb);
        if !twice.is_empty() {
            return Err(twice);
        }
    }
    let context = Context {
        kind,
        base,
        direction: if kind == Kind::Handoff {
            direction(base, a, b)
        } else {
            Direction::Unknown
        },
    };
    let mut out: Vec<Entry> = Vec::new();
    let mut reasons = Vec::new();
    let mut position = 0;
    let (mut i, mut j) = (0, 0);
    while i < ha.len() || j < hb.len() {
        let merged = match (ha.get(i), hb.get(j)) {
            (Some(a_hunk), Some(b_hunk)) if context.interact(a_hunk, b_hunk) => {
                i += 1;
                j += 1;
                match context.resolve(a_hunk, b_hunk) {
                    Ok(hunk) => hunk,
                    Err(reason) => {
                        reasons.push(reason);
                        continue;
                    }
                }
            }
            (Some(a_hunk), Some(b_hunk))
                if (a_hunk.start, a_hunk.end) > (b_hunk.start, b_hunk.end) =>
            {
                j += 1;
                b_hunk.clone()
            }
            (Some(a_hunk), _) => {
                i += 1;
                a_hunk.clone()
            }
            (None, Some(b_hunk)) => {
                j += 1;
                b_hunk.clone()
            }
            (None, None) => break,
        };
        if merged.start < position {
            reasons.push(context.conflict(&merged, &merged));
            continue;
        }
        out.extend_from_slice(&base[position..merged.start]);
        out.extend(merged.repl);
        position = merged.end;
    }
    if reasons.is_empty() {
        out.extend_from_slice(&base[position.min(base.len())..]);
        if kind == Kind::Decisions {
            reasons = repeated_keys(&out);
        }
    }
    if reasons.is_empty() {
        Ok(out)
    } else {
        Err(reasons)
    }
}

/// A three-way pick of the blank lines before the first entry or after
/// the last: `parse_body` puts nothing else there, so taking `a` when both
/// sides changed them differently drops no text.
fn pick_blank(base: &str, a: &str, b: &str) -> String {
    let picked = if a == base { b } else { a };
    picked.to_owned()
}

fn render(entries: &[Entry], fallback: &str) -> String {
    let mut text = String::new();
    for (at, entry) in entries.iter().enumerate() {
        text.push_str(&entry.text);
        if at + 1 < entries.len() {
            text.push_str(entry.sep.as_deref().unwrap_or(fallback));
        }
    }
    text
}

fn merge_entries_of(
    kind: Kind,
    base: &str,
    a: &str,
    b: &str,
    eol: &str,
) -> Result<String, Vec<String>> {
    let (base, a, b) = (
        parse_body(base, kind),
        parse_body(a, kind),
        parse_body(b, kind),
    );
    let largest = base.entries.len().max(a.entries.len()).max(b.entries.len());
    if largest > MAX_ENTRIES {
        return Err(vec![format!(
            "section {} has {largest} entries, more than the {MAX_ENTRIES} the merge reads",
            a.heading.trim()
        )]);
    }
    let Body {
        heading,
        lead: a_lead,
        entries: a_entries,
        trail: a_trail,
    } = a;
    let Body {
        lead: b_lead,
        entries: b_entries,
        trail: b_trail,
        ..
    } = b;
    let (a_entries, b_entries) = match kind {
        Kind::Handoff => (
            split_glued(&base.entries, a_entries),
            split_glued(&base.entries, b_entries),
        ),
        Kind::Decisions => (a_entries, b_entries),
    };
    let entries = merge_entry_lists(kind, &base.entries, &a_entries, &b_entries)?;
    let fallback = match kind {
        Kind::Handoff => eol,
        Kind::Decisions => "",
    };
    Ok([
        heading,
        pick_blank(&base.lead, &a_lead, &b_lead),
        render(&entries, fallback),
        pick_blank(&base.trail, &a_trail, &b_trail),
    ]
    .concat())
}

/// The Phase 1 exit gate, run by hand: the entry grammar over a corpus of
/// maps, and the merge over historical merge triples with the table row
/// each merged section took. `MAP_MERGE_CORPUS` names a directory holding
/// `maps/*.md` and `merges/<case>/{base,a,b,result}.md`; the report is
/// written to `census.txt` there, and each merge that differs from its
/// result leaves `driver.md` beside it.
#[cfg(test)]
mod corpus {
    use super::*;
    use std::path::Path;

    fn first_line(text: &str) -> &str {
        let line = text.lines().next().unwrap_or_default();
        line.get(..line.len().min(90)).unwrap_or(line)
    }

    fn entry_flags(kind: Kind, entry: &Entry) -> Vec<&'static str> {
        let mut flags = Vec::new();
        match kind {
            Kind::Decisions => {
                let bulleted = entry.text.starts_with("- ") || entry.text.starts_with("* ");
                if !bulleted {
                    flags.push("STRAY");
                } else if matches!(entry.token.key, Key::Text(_)) {
                    flags.push("NOLINK");
                }
                if entry.text.matches(".md)").count() > 1 {
                    flags.push("MULTI");
                }
                if entry.token.occurrence > 0 {
                    flags.push("REPEAT");
                }
            }
            Kind::Handoff => {
                if entry.date.is_none() && first_line(&entry.text).contains("202") {
                    flags.push("UNDATED-HAS-DATE");
                }
                if entry
                    .text
                    .lines()
                    .skip(1)
                    .any(|l| leading_date(l).is_some())
                {
                    flags.push("INNER-DATE");
                }
            }
        }
        flags
    }

    fn kind_of(id: &SectionId) -> Option<Kind> {
        match id {
            SectionId::Heading(title) if title == DECISIONS_SECTION => Some(Kind::Decisions),
            SectionId::Heading(title) if title == HANDOFF_SECTION => Some(Kind::Handoff),
            SectionId::Heading(_) | SectionId::FrontMatter | SectionId::Preamble => None,
        }
    }

    fn census_of(text: &str) -> String {
        let sections = cut(text);
        let mut out = String::new();
        for title in repeated_titles(&sections) {
            out.push_str(&format!("  REPEATED ## {title}\n"));
        }
        for section in &sections {
            let Some(kind) = kind_of(&section.id) else {
                continue;
            };
            let body = parse_body(&section.lines.concat(), kind);
            if kind == Kind::Handoff {
                let direction = direction_of(&dates(&body.entries));
                out.push_str(&format!("  HANDOFF direction {direction:?}\n"));
            }
            for entry in &body.entries {
                let (tag, what) = match kind {
                    Kind::Decisions => ("D", entry.label.clone()),
                    Kind::Handoff => ("H", entry.date.clone().unwrap_or_else(|| "-".into())),
                };
                out.push_str(&format!(
                    "  {tag} {what:<24} {:<20} | {}\n",
                    entry_flags(kind, entry).join(","),
                    first_line(&entry.text)
                ));
            }
        }
        out
    }

    fn shares_text(a_hunk: &Hunk, b_hunk: &Hunk) -> bool {
        a_hunk
            .repl
            .iter()
            .any(|entry| b_hunk.repl.iter().any(|other| other.text == entry.text))
    }

    /// The table rows a section changed on both sides took.
    fn rows_of(kind: Kind, base: &str, a: &str, b: &str) -> Vec<&'static str> {
        let (base, a, b) = (
            parse_body(base, kind),
            parse_body(a, kind),
            parse_body(b, kind),
        );
        let (a_entries, b_entries) = match kind {
            Kind::Handoff => (
                split_glued(&base.entries, a.entries),
                split_glued(&base.entries, b.entries),
            ),
            Kind::Decisions => (a.entries, b.entries),
        };
        let (a_hunks, b_hunks) = (
            hunks(&base.entries, &a_entries),
            hunks(&base.entries, &b_entries),
        );
        let context = Context {
            kind,
            base: &base.entries,
            direction: direction(&base.entries, &a_entries, &b_entries),
        };
        let edits = |side: &[Hunk]| side.iter().any(|h| !h.is_insert());
        let adds = |side: &[Hunk]| side.iter().any(Hunk::is_insert);
        let mut rows = Vec::new();
        for a_hunk in &a_hunks {
            for b_hunk in b_hunks
                .iter()
                .filter(|b_hunk| context.interact(a_hunk, b_hunk))
            {
                let both_add = a_hunk.is_insert() && b_hunk.is_insert();
                let row = match (kind, both_add) {
                    (Kind::Decisions, true)
                        if a_hunk.same_as(b_hunk) || shares_text(a_hunk, b_hunk) =>
                    {
                        "row2"
                    }
                    (Kind::Decisions, true) => "row1",
                    (Kind::Decisions, false) => "row4/5-boundary",
                    (Kind::Handoff, true) if shares_text(a_hunk, b_hunk) => "row2",
                    (Kind::Handoff, true) => match context.direction {
                        Direction::Newest => "row6",
                        Direction::Oldest => "row7",
                        Direction::Unknown => "row8",
                    },
                    (Kind::Handoff, false) => "row9",
                };
                rows.push(row);
            }
        }
        if kind == Kind::Decisions
            && ((edits(&a_hunks) && adds(&b_hunks)) || (edits(&b_hunks) && adds(&a_hunks)))
        {
            rows.push("row4");
        }
        if rows.is_empty() {
            rows.push(match kind {
                Kind::Decisions => "decisions-apart",
                Kind::Handoff => "handoff-apart",
            });
        }
        rows
    }

    fn rows_of_case(base: &str, a: &str, b: &str) -> Vec<&'static str> {
        let (base_cut, a_cut, b_cut) = (cut(base), cut(a), cut(b));
        let text_of = |sections: &[Section<'_>], id: &SectionId| {
            sections
                .iter()
                .find(|s| &s.id == id)
                .map(|s| s.lines.concat())
        };
        let mut rows = Vec::new();
        for section in &base_cut {
            let Some(kind) = kind_of(&section.id) else {
                continue;
            };
            let versions = (
                text_of(&base_cut, &section.id),
                text_of(&a_cut, &section.id),
                text_of(&b_cut, &section.id),
            );
            if let (Some(base), Some(a), Some(b)) = versions {
                if a != base && b != base && a != b {
                    rows.extend(rows_of(kind, &base, &a, &b));
                }
            }
        }
        rows
    }

    fn sorted_paths(dir: &Path) -> Vec<std::path::PathBuf> {
        let mut paths: Vec<_> = std::fs::read_dir(dir)
            .expect("corpus directory")
            .flatten()
            .map(|e| e.path())
            .collect();
        paths.sort();
        paths
    }

    #[test]
    #[ignore = "reads MAP_MERGE_CORPUS"]
    fn census() {
        let root = std::env::var("MAP_MERGE_CORPUS").expect("MAP_MERGE_CORPUS");
        let root = Path::new(&root);
        let mut out = String::new();
        for path in sorted_paths(&root.join("maps")) {
            let text = std::fs::read_to_string(&path).expect("map");
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            out.push_str(&format!("MAP {name}\n{}", census_of(&text)));
        }
        for case in sorted_paths(&root.join("merges")) {
            let read = |name: &str| std::fs::read(case.join(name)).expect("merge input");
            let (base, a, b, result) = (
                read("base.md"),
                read("a.md"),
                read("b.md"),
                read("result.md"),
            );
            let verdict = match merge(&base, &a, &b) {
                MapMerge::Merged(text) => {
                    let rows = rows_of_case(
                        &String::from_utf8_lossy(&base),
                        &String::from_utf8_lossy(&a),
                        &String::from_utf8_lossy(&b),
                    )
                    .join(",");
                    if text.as_bytes() == result.as_slice() {
                        format!("AGREE {rows}")
                    } else {
                        std::fs::write(case.join("driver.md"), text).expect("driver.md");
                        format!("DIFF {rows}")
                    }
                }
                MapMerge::Refused(reasons) => format!("REFUSED {}", reasons.join(" / ")),
            };
            let name = case.file_name().unwrap_or_default().to_string_lossy();
            out.push_str(&format!("MERGE {name} {verdict}\n"));
        }
        std::fs::write(root.join("census.txt"), out).expect("census.txt");
    }
}
