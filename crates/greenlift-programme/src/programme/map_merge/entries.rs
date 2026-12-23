#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Decisions,
    Handoff,
}

/// What identifies an entry across versions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Key {
    /// The stem of a decision bullet's first `](<stem>.md)` link.
    Link(String),
    /// The exact text of an entry with no link.
    Text(String),
}

/// An entry's key and how many entries before it in its version share
/// that key, so repeated keys match in order of appearance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Token {
    pub(super) key: Key,
    pub(super) occurrence: usize,
}

/// A decision bullet with its continuation lines, a handoff paragraph, or
/// one stray line.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    /// What two versions of the entry share.
    pub(super) token: Token,
    /// How a reason names the entry.
    pub(super) label: String,
    /// Its lines, no blank line among them.
    pub(super) text: String,
    /// The blank lines between it and the next entry in its own version;
    /// none for the last one.
    pub(super) sep: Option<String>,
    /// The `YYYY-MM-DD` a handoff entry opens with.
    pub(super) date: Option<String>,
}

pub(super) struct Body {
    pub(super) heading: String,
    pub(super) lead: String,
    pub(super) entries: Vec<Entry>,
    pub(super) trail: String,
}

pub(super) fn leading_date(text: &str) -> Option<String> {
    let head = text.get(..10)?;
    let shaped = head.bytes().enumerate().all(|(at, byte)| match at {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    let continues = text.as_bytes().get(10).is_some_and(u8::is_ascii_digit);
    (shaped && !continues).then(|| head.to_string())
}

pub(super) fn first_words(text: &str) -> String {
    text.split_whitespace()
        .take(6)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The stem of the first `](<stem>.md)` link of a line with no `/`.
pub(super) fn link_stem(text: &str) -> Option<&str> {
    text.split("](").skip(1).find_map(|rest| {
        let target = rest.split(')').next()?;
        let stem = target.strip_suffix(".md")?;
        (!stem.is_empty() && !stem.contains('/')).then_some(stem)
    })
}

pub(super) fn handoff_entry(text: String, sep: Option<String>) -> Entry {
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
pub(super) fn decision_entry(text: String, sep: Option<String>) -> Entry {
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

pub(super) fn parse_body(text: &str, kind: Kind) -> Body {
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
pub(super) fn split_glued(base: &[Entry], side: Vec<Entry>) -> Vec<Entry> {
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
