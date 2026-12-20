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

/// What a merge came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapMerge {
    /// The merged text.
    Merged(String),
    /// One reason per line the person has to resolve by hand.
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
    let crlf = |text: &str| text.contains("\r\n");
    if crlf(base) != crlf(a) || crlf(a) != crlf(b) {
        return refuse("line endings differ");
    }
    let eol = if crlf(a) { "\r\n" } else { "\n" };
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
    MapMerge::Merged(merged)
}

/// The heading rules of step 0: no `## ` heading twice, and the headings
/// of `MAP_SECTION_ORDER` in order. Applies whatever the inputs were.
pub fn heading_guard(text: &str) -> Vec<String> {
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
        _ => None,
    };
    match (kind, base, a, b) {
        (Some(kind), Some(base), Some(a), Some(b)) => {
            merge_entries_of(kind, &base, &a, &b, eol).map(Some)
        }
        _ => Err(vec![format!(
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

/// A decision bullet with its continuation lines, a handoff paragraph, or
/// one stray line.
#[derive(Debug, Clone)]
struct Entry {
    /// What two versions of the entry share: its key and occurrence, or
    /// its exact text.
    token: String,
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
        token: format!("text:{text}"),
        label: date.clone().unwrap_or_else(|| first_words(&text)),
        text,
        sep,
        date,
    }
}

fn decision_entry(text: String, sep: Option<String>, occurrences: &mut Vec<String>) -> Entry {
    let bulleted = text.starts_with("- ") || text.starts_with("* ");
    let (key, label) = match bulleted.then(|| link_stem(&text)).flatten() {
        Some(stem) => (format!("link:{stem}"), stem.to_string()),
        None => (format!("text:{text}"), first_words(&text)),
    };
    let seen = occurrences.iter().filter(|k| **k == key).count();
    occurrences.push(key.clone());
    Entry {
        token: format!("{key}#{seen}"),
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
    let mut occurrences = Vec::new();
    let entries = groups
        .into_iter()
        .map(|(text, sep)| match kind {
            Kind::Handoff => handoff_entry(text, sep),
            Kind::Decisions => decision_entry(text, sep, &mut occurrences),
        })
        .collect();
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
    let (n, m) = (base.len(), side.len());
    let mut longest = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            longest[i][j] = if base[i].token == side[j].token {
                longest[i + 1][j + 1] + 1
            } else {
                longest[i + 1][j].max(longest[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut pairs = Vec::new();
    while i < n && j < m {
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
    fn interact(&self, x: &Hunk, y: &Hunk) -> bool {
        let overlap = x.start < y.end && y.start < x.end;
        let same_gap = x.is_insert() && y.is_insert() && x.start == y.start;
        let boundary = |ins: &Hunk, rep: &Hunk| {
            ins.is_insert() && !rep.is_insert() && (ins.start == rep.start || ins.start == rep.end)
        };
        overlap || same_gap || boundary(x, y) || boundary(y, x)
    }

    fn conflict(&self, x: &Hunk, y: &Hunk) -> String {
        let at = x.start.max(y.start).min(self.base.len().saturating_sub(1));
        let label = self.base.get(at).map_or("", |e| e.label.as_str());
        match self.kind {
            Kind::Decisions => format!("entry {label} changed on both sides"),
            Kind::Handoff => {
                let all = |h: &Hunk| h.start == 0 && h.end == self.base.len();
                if self.base.len() >= 2 && all(x) && all(y) {
                    "both sides replaced the handoff".to_string()
                } else {
                    format!("handoff entry {label} changed on both sides")
                }
            }
        }
    }

    /// The hunk both sides make together, or the reason they cannot.
    fn resolve(&self, x: &Hunk, y: &Hunk) -> Result<Hunk, String> {
        if x.same_as(y) {
            return Ok(x.clone());
        }
        let overlap = x.start < y.end && y.start < x.end;
        if overlap {
            return Err(self.conflict(x, y));
        }
        let start = x.start.min(y.start);
        let end = x.end.max(y.end);
        let a_first = if x.is_insert() && y.is_insert() {
            true
        } else if x.is_insert() {
            x.start == y.start
        } else {
            y.start != x.start
        };
        let both_inserts = x.is_insert() && y.is_insert();
        let mut b_run: Vec<Entry> = y.repl.clone();
        if both_inserts {
            b_run.retain(|e| !x.repl.iter().any(|a| a.text == e.text));
        }
        let repl = match self.kind {
            Kind::Decisions if a_first => [x.repl.clone(), b_run].concat(),
            Kind::Decisions => [b_run, x.repl.clone()].concat(),
            Kind::Handoff => {
                let at = if x.is_insert() { x.start } else { y.start };
                // Which run is new entries, when only one is: on a date
                // tie it goes to the newer end of the log, above or below
                // the entries the other side rewrote.
                let a_new = (x.is_insert() != y.is_insert()).then_some(x.is_insert());
                self.by_date(&x.repl, &b_run, at, a_new)?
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
        let direction = match self.direction {
            Direction::Unknown if at == 0 => Direction::Newest,
            Direction::Unknown if at == self.base.len() => Direction::Oldest,
            Direction::Unknown => return Err("handoff order unknown".to_string()),
            known => known,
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
    for x in a.iter().filter(|h| h.is_insert()) {
        for y in b.iter().filter(|h| h.is_insert()) {
            for ex in &x.repl {
                for ey in &y.repl {
                    if ex.token.starts_with("link:") && ex.token == ey.token && ex.text != ey.text {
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
        let twice = entry.token.starts_with("link:")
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
            (Some(x), Some(y)) if context.interact(x, y) => {
                i += 1;
                j += 1;
                match context.resolve(x, y) {
                    Ok(hunk) => hunk,
                    Err(reason) => {
                        reasons.push(reason);
                        continue;
                    }
                }
            }
            (Some(x), Some(y)) if (x.start, x.end) > (y.start, y.end) => {
                j += 1;
                y.clone()
            }
            (Some(x), _) => {
                i += 1;
                x.clone()
            }
            (None, Some(y)) => {
                j += 1;
                y.clone()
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

/// A three-way pick for text that is not an entry: what changed, else `a`.
fn pick(base: &str, a: &str, b: &str) -> String {
    if a == base { b } else { a }.to_string()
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
    let (a_entries, b_entries) = match kind {
        Kind::Handoff => (
            split_glued(&base.entries, a.entries.clone()),
            split_glued(&base.entries, b.entries.clone()),
        ),
        Kind::Decisions => (a.entries.clone(), b.entries.clone()),
    };
    let entries = merge_entry_lists(kind, &base.entries, &a_entries, &b_entries)?;
    let fallback = match kind {
        Kind::Handoff => eol,
        Kind::Decisions => "",
    };
    Ok([
        a.heading.clone(),
        pick(&base.lead, &a.lead, &b.lead),
        render(&entries, fallback),
        pick(&base.trail, &a.trail, &b.trail),
    ]
    .concat())
}

/// The Phase 1 exit gate, run by hand: the entry grammar over a corpus of
/// maps and the merge over historical merge triples. `MAP_MERGE_CORPUS`
/// names a directory with `maps/*.md` and `merges/<case>/{base,a,b,result}.md`.
#[cfg(test)]
mod corpus {
    use super::*;
    use std::fmt::Write as _;
    use std::path::Path;

    fn first_line(text: &str) -> &str {
        let line = text.lines().next().unwrap_or_default();
        line.get(..line.len().min(90)).unwrap_or(line)
    }

    fn census_of(text: &str, out: &mut String) {
        let sections = cut(text);
        for title in repeated_titles(&sections) {
            let _ = writeln!(out, "  REPEATED ## {title}");
        }
        for section in &sections {
            let kind = match &section.id {
                SectionId::Heading(t) if t == DECISIONS_SECTION => Kind::Decisions,
                SectionId::Heading(t) if t == HANDOFF_SECTION => Kind::Handoff,
                _ => continue,
            };
            let body = parse_body(&section.lines.concat(), kind);
            if kind == Kind::Handoff {
                let direction = direction_of(&dates(&body.entries));
                let _ = writeln!(out, "  HANDOFF direction {direction:?}");
            }
            for entry in &body.entries {
                let mut flags = Vec::new();
                match kind {
                    Kind::Decisions => {
                        let bulleted = entry.text.starts_with("- ") || entry.text.starts_with("* ");
                        if !bulleted {
                            flags.push("STRAY");
                        } else if entry.token.starts_with("text:") {
                            flags.push("NOLINK");
                        }
                        if entry.text.matches(".md)").count() > 1 {
                            flags.push("MULTI");
                        }
                        if entry.token.ends_with("#1") || entry.token.contains("#2") {
                            flags.push("REPEAT");
                        }
                    }
                    Kind::Handoff => {
                        if entry.date.is_none() && first_line(&entry.text).contains("202") {
                            flags.push("UNDATED-HAS-DATE");
                        }
                        let inner = entry
                            .text
                            .lines()
                            .skip(1)
                            .filter(|l| leading_date(l).is_some())
                            .count();
                        if inner > 0 {
                            flags.push("INNER-DATE");
                        }
                    }
                }
                let what = match kind {
                    Kind::Decisions => entry.label.clone(),
                    Kind::Handoff => entry.date.clone().unwrap_or_else(|| "-".into()),
                };
                let _ = writeln!(
                    out,
                    "  {} {:<24} {:<20} | {}",
                    if kind == Kind::Decisions { "D" } else { "H" },
                    what,
                    flags.join(","),
                    first_line(&entry.text)
                );
            }
        }
    }

    #[test]
    #[ignore = "reads MAP_MERGE_CORPUS"]
    fn census() {
        let root = std::env::var("MAP_MERGE_CORPUS").expect("MAP_MERGE_CORPUS");
        let root = Path::new(&root);
        let mut out = String::new();
        let mut maps: Vec<_> = std::fs::read_dir(root.join("maps"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        maps.sort();
        for path in maps {
            let text = std::fs::read_to_string(&path).unwrap();
            let _ = writeln!(out, "MAP {}", path.file_name().unwrap().to_string_lossy());
            census_of(&text, &mut out);
        }
        let mut cases: Vec<_> = std::fs::read_dir(root.join("merges"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        cases.sort();
        for case in cases {
            let read = |n: &str| std::fs::read(case.join(n)).unwrap();
            let result = read("result.md");
            let verdict = match merge(&read("base.md"), &read("a.md"), &read("b.md")) {
                MapMerge::Merged(text) if text.as_bytes() == result.as_slice() => {
                    "AGREE".to_string()
                }
                MapMerge::Merged(text) => {
                    std::fs::write(case.join("driver.md"), text).unwrap();
                    "DIFF".to_string()
                }
                MapMerge::Refused(reasons) => format!("REFUSED {}", reasons.join(" / ")),
            };
            let _ = writeln!(
                out,
                "MERGE {} {verdict}",
                case.file_name().unwrap().to_string_lossy()
            );
        }
        std::fs::write(root.join("census.txt"), out).unwrap();
    }
}
