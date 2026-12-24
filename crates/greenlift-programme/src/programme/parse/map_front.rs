use super::super::model::{
    AnchorItem, AnchorKind, MapDoc, MapMetadata, MapStatus, Pause, Problem, Until, GOAL_ANCHOR,
    MAP_FILE, MAP_SECTIONS, MAP_SECTION_ORDER,
};
use super::super::sections::{heading_title, prose_lines, HANDOFF_SECTION};
use super::{
    key_line_in, parse_due, parse_lane, parse_overrides, problem, FrontMatter, FENCE_OF_FRONTMATTER,
};

// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
/// The optional leading `+++` block of `map.md`: its status and approval
/// date, or that the block is absent (legacy) or present but invalid.
pub(super) fn parse_map_front_matter(lines: &[&str]) -> FrontMatter {
    if lines.first().map(|l| l.trim_end()) != Some(FENCE_OF_FRONTMATTER) {
        return FrontMatter::default();
    }
    let mut problems = Vec::new();
    let invalid = |problems: Vec<Problem>| FrontMatter {
        metadata: MapMetadata::Invalid,
        problems,
        ..FrontMatter::default()
    };
    let Some(close) = lines
        .iter()
        .skip(1)
        .position(|l| l.trim_end() == FENCE_OF_FRONTMATTER)
        .map(|offset| offset + 1)
    else {
        return invalid(vec![problem(
            MAP_FILE,
            1,
            "the frontmatter has no closing `+++` line",
        )]);
    };
    let frontmatter_lines = &lines[1..close];
    let frontmatter = frontmatter_lines.join("\n");
    let table: toml::Table = match toml::from_str(&frontmatter) {
        Ok(table) => table,
        Err(error) => {
            let line = error.span().map_or(0, |span| {
                frontmatter[..span.start.min(frontmatter.len())]
                    .matches('\n')
                    .count()
            }) + 2;
            return invalid(vec![problem(
                MAP_FILE,
                line,
                format!("invalid frontmatter: {}", error.message()),
            )]);
        }
    };
    let key_line = |key: &str| key_line_in(frontmatter_lines, key);
    for key in table.keys() {
        if ![
            "status",
            "approved",
            "pause",
            "charter_tickets",
            "model_floor",
            "budget_downshift",
            "lane",
        ]
        .contains(&key.as_str())
        {
            problems.push(problem(
                MAP_FILE,
                key_line(key),
                format!("unknown frontmatter key `{key}`"),
            ));
        }
    }
    let status = match table.get("status") {
        None => {
            let first_key = frontmatter_lines
                .iter()
                .position(|l| {
                    let bare = l.trim_start();
                    !bare.is_empty() && !bare.starts_with('#')
                })
                .map_or(2, |index| index + 2);
            problems.push(problem(MAP_FILE, first_key, "frontmatter has no `status`"));
            None
        }
        Some(toml::Value::String(text)) => {
            let parsed = MapStatus::parse(text);
            if parsed.is_none() {
                problems.push(problem(
                    MAP_FILE,
                    key_line("status"),
                    format!(
                        "unknown status `{text}`: use one of {} (a map with no front matter is legacy)",
                        MapStatus::names()
                    ),
                ));
            }
            parsed
        }
        Some(_) => {
            problems.push(problem(
                MAP_FILE,
                key_line("status"),
                "`status` must be a string",
            ));
            None
        }
    };
    let approved = table.get("approved").and_then(|raw| {
        parse_due(raw)
            .map_err(|_| {
                problems.push(problem(
                    MAP_FILE,
                    key_line("approved"),
                    "approved must be a quoted date as \"YYYY-MM-DD\"",
                ));
            })
            .ok()
    });
    if matches!(status, Some(MapStatus::Approved | MapStatus::Done))
        && !table.contains_key("approved")
    {
        problems.push(problem(
            MAP_FILE,
            key_line("status"),
            "an approved or done map needs `approved = \"YYYY-MM-DD\"`",
        ));
    }
    let pause = table.get("pause").and_then(|raw| {
        parse_pause(raw)
            .map_err(|why| problems.push(problem(MAP_FILE, key_line("pause"), why)))
            .ok()
    });
    let metadata = match status {
        Some(status) if problems.is_empty() => MapMetadata::Set { status, approved },
        Some(_) | None => MapMetadata::Invalid,
    };
    // After the approval is judged: a bad value is reported without
    // voiding it, and the key then reads as unset.
    let charter_tickets = table.get("charter_tickets").and_then(|raw| {
        parse_charter(raw)
            .map_err(|why| problems.push(problem(MAP_FILE, key_line("charter_tickets"), why)))
            .ok()
    });
    // Like a bad `charter_tickets`: reported, unset, the approval kept.
    let lane = table.get("lane").and_then(|raw| {
        parse_lane(raw)
            .map_err(|why| problems.push(problem(MAP_FILE, key_line("lane"), why)))
            .ok()
    });
    // Like a bad `pause`, a bad override is reported without voiding the
    // map's approval: it only reads as unset.
    let (overrides, override_problems) = parse_overrides(&table, MAP_FILE, &key_line);
    problems.extend(override_problems);
    FrontMatter {
        metadata,
        pause,
        charter_tickets,
        overrides,
        lane,
        problems,
    }
}

/// The `charter_tickets` value: a positive integer that fits `u32`.
pub(super) fn parse_charter(raw: &toml::Value) -> Result<u32, String> {
    match raw.as_integer().and_then(|n| u32::try_from(n).ok()) {
        Some(n) if n > 0 => Ok(n),
        _ => {
            let shown = match raw {
                toml::Value::String(text) => format!("\"{text}\""),
                other => other.to_string(),
            };
            Err(format!(
                "charter_tickets must be a positive integer, got {shown} (e.g. charter_tickets = 4)"
            ))
        }
    }
}

pub(super) const PAUSE_SHAPE: &str = "`pause` must be `{ reason = \"why\", until = \"YYYY-MM-DD\" }`, where `until` is a day or a ticket as `<repo>:<slug>/<id>`";

/// The `pause` key's table: a non-empty `reason` and an `until`, nothing else.
pub(super) fn parse_pause(raw: &toml::Value) -> Result<Pause, String> {
    let toml::Value::Table(table) = raw else {
        return Err(PAUSE_SHAPE.to_string());
    };
    if let Some(key) = table
        .keys()
        .find(|k| !["reason", "until"].contains(&k.as_str()))
    {
        return Err(format!("unknown `pause` key `{key}`: {PAUSE_SHAPE}"));
    }
    let reason = match table.get("reason") {
        Some(toml::Value::String(text))
            if !text.trim().is_empty() && !text.chars().any(char::is_control) =>
        {
            text.trim().to_string()
        }
        _ => {
            return Err(format!(
                "`pause` needs a non-empty one-line `reason`: {PAUSE_SHAPE}"
            ))
        }
    };
    let until = match table.get("until") {
        Some(toml::Value::String(text)) => Until::parse(text).ok_or_else(|| {
            format!(
                "`pause` `until` `{text}` is neither a day nor `<repo>:<slug>/<id>`: {PAUSE_SHAPE}"
            )
        })?,
        _ => return Err(format!("`pause` needs an `until` string: {PAUSE_SHAPE}")),
    };
    Ok(Pause { reason, until })
}

/// `map.md` read from `text`: the text of the sections the commands use,
/// and a problem for each section missing, repeated or out of order.
pub fn parse_map(text: &str) -> (MapDoc, Vec<Problem>) {
    let lines: Vec<&str> = text.lines().collect();
    let FrontMatter {
        metadata,
        pause,
        charter_tickets,
        overrides,
        lane,
        mut problems,
    } = parse_map_front_matter(&lines);
    let headings: Vec<(usize, String)> = prose_lines(&lines, 0)
        .into_iter()
        .filter_map(|(index, l)| heading_title(l).map(|title| (index, title.to_string())))
        .collect();
    let section_text = |title: &str| -> String {
        headings
            .iter()
            .position(|(_, found)| found == title)
            .map(|at| {
                let end = headings.get(at + 1).map_or(lines.len(), |(next, _)| *next);
                lines[headings[at].0 + 1..end].join("\n").trim().to_string()
            })
            .unwrap_or_default()
    };
    // A map without the optional anchor is told the order it always was.
    let order: &[&str] = if headings.iter().any(|(_, title)| title == GOAL_ANCHOR) {
        &MAP_SECTION_ORDER
    } else {
        &MAP_SECTIONS
    };
    let mut furthest: Option<usize> = None;
    for (index, title) in &headings {
        let Some(position) = MAP_SECTION_ORDER.iter().position(|s| s == title) else {
            continue;
        };
        match furthest {
            Some(seen) if position == seen => problems.push(problem(
                MAP_FILE,
                index + 1,
                format!("section `## {title}` appears twice"),
            )),
            Some(seen) if position < seen => problems.push(problem(
                MAP_FILE,
                index + 1,
                format!(
                    "section `## {title}` is out of order: the order is {}",
                    order
                        .iter()
                        .map(|s| format!("`## {s}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )),
            _ => furthest = Some(position),
        }
    }
    for (index, _) in headings
        .iter()
        .filter(|(_, title)| title == HANDOFF_SECTION)
        .skip(1)
    {
        problems.push(problem(
            MAP_FILE,
            index + 1,
            format!("section `## {HANDOFF_SECTION}` appears twice"),
        ));
    }
    for section in MAP_SECTIONS {
        if !headings.iter().any(|(_, title)| title == section) {
            problems.push(problem(
                MAP_FILE,
                1,
                format!("missing section `## {section}`"),
            ));
        }
    }
    let goal_anchor = headings
        .iter()
        .position(|(_, title)| title == GOAL_ANCHOR)
        .map(|at| {
            let start = headings[at].0;
            let end = headings.get(at + 1).map_or(lines.len(), |(next, _)| *next);
            let (items, found) = parse_goal_anchor(&lines, start, end);
            problems.extend(found);
            items
        });
    let doc = MapDoc {
        destination: section_text("Destination"),
        goal_anchor,
        decisions: section_text("Decisions so far"),
        out_of_scope: section_text("Out of scope"),
        metadata,
        pause,
        charter_tickets,
        overrides,
        lane,
    };
    (doc, problems)
}

/// The kind and id of a `- <id>: <text>` (or `* <id>: <text>`) goal-anchor
/// item: `G`, `N` or `S`, then a number with no leading zero, then `: `.
pub(super) fn anchor_id(line: &str) -> Option<(AnchorKind, &str)> {
    let rest = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))?;
    let kind = AnchorKind::from_letter(rest.chars().next()?)?;
    let digits = rest[1..]
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len() - 1);
    let number = &rest[1..1 + digits];
    if number.is_empty() || number.starts_with('0') {
        return None;
    }
    rest[1 + digits..]
        .starts_with(": ")
        .then(|| (kind, &rest[..1 + digits]))
}

/// The items of the `## Goal anchor` section whose heading is at line index
/// `heading` and which ends before index `end`, with their problems.
/// Fenced lines do not count; prose lines that are not list items are
/// allowed.
pub(super) fn parse_goal_anchor(
    lines: &[&str],
    heading: usize,
    end: usize,
) -> (Vec<AnchorItem>, Vec<Problem>) {
    let mut items: Vec<AnchorItem> = Vec::new();
    let mut problems = Vec::new();
    for (index, line) in prose_lines(&lines[..end], heading + 1) {
        let line = line.trim_end();
        if !(line.starts_with("- ") || line.starts_with("* ")) {
            continue;
        }
        let Some((kind, id)) = anchor_id(line) else {
            problems.push(problem(
                MAP_FILE,
                index + 1,
                "goal anchor item has no id: write `- G1: <goal>`, `- N1: <non-goal>` or `- S1: <stop condition>`",
            ));
            continue;
        };
        if let Some(first) = items.iter().find(|item| item.id == id) {
            problems.push(problem(
                MAP_FILE,
                index + 1,
                format!("goal anchor id `{id}` repeats line {}", first.line),
            ));
            continue;
        }
        items.push(AnchorItem {
            id: id.to_string(),
            kind,
            line: index + 1,
        });
    }
    if !items.iter().any(AnchorItem::is_goal) {
        problems.push(problem(
            MAP_FILE,
            heading + 1,
            "`## Goal anchor` names no goal: add a `- G1: <goal>` item",
        ));
    }
    (items, problems)
}
