//! Pure parsing of a ticket file and of `map.md`, modelled on
//! `task_labels`: every fault is reported with its line number and none
//! stops the parse of the rest.

use crate::programme::budget::Overrides;

use super::model::{
    Lane, MapMetadata, Mode, Pause, Place, Problem, Status, Ticket, TicketRef, TicketType,
};
use super::sections::prose_lines;
use super::waits::Wait;

mod map_front;

pub use map_front::*;

const FENCE_OF_FRONTMATTER: &str = "+++";

fn problem(file: &str, line: usize, message: impl Into<String>) -> Problem {
    Problem {
        file: file.to_string(),
        line,
        message: message.into(),
    }
}

/// Whether one word of a ticket names a temporary directory a reboot can
/// empty: `/tmp`, `/private/tmp` or `$TMPDIR`, alone or followed by `/`.
fn names_temporary_path(word: &str) -> bool {
    ["/tmp", "/private/tmp", "$TMPDIR", "${TMPDIR}"]
        .iter()
        .any(|dir| {
            word.strip_prefix(dir)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

/// What the `## Look at` section says about a measure's before window: the
/// first word naming a temporary path, with its 1-based line, and whether a
/// prose line records the count already (`Before-count: <digit>…`). The
/// section ends at the next `# ` or `## ` heading outside a fence. The path
/// is looked for on every raw line of the section, fenced lines included,
/// since a command in a fence names the path it reads; the count only on
/// the lines outside fences, so an example in a fence records nothing.
fn look_at_scan(lines: &[&str], body: &[(usize, &str)]) -> (Option<(usize, String)>, bool) {
    let Some(start) = body.iter().position(|(_, l)| l.trim_end() == "## Look at") else {
        return (None, false);
    };
    let first = body[start].0 + 1;
    let end = body[start + 1..]
        .iter()
        .find(|(_, l)| l.starts_with("# ") || l.starts_with("## "))
        .map_or(lines.len(), |(index, _)| *index);
    let temporary = lines
        .iter()
        .enumerate()
        .take(end)
        .skip(first)
        .find_map(|(index, raw)| {
            raw.split_whitespace()
                .map(|w| w.trim_matches(&['`', '\'', '"', '(', ')', ',', ';', ':', '.'][..]))
                .find(|w| names_temporary_path(w))
                .map(|w| (index + 1, w.to_string()))
        });
    let before_count = body
        .iter()
        .filter(|(index, _)| (first..end).contains(index))
        .any(|(_, raw)| {
            let text = raw.trim_start();
            let text = text
                .strip_prefix("- ")
                .or_else(|| text.strip_prefix("* "))
                .unwrap_or(text);
            // A filled value only: an empty label or the unfilled
            // `<n> (<date>)` template records nothing.
            text.strip_prefix("Before-count:")
                .is_some_and(|value| value.trim_start().starts_with(|c: char| c.is_ascii_digit()))
        });
    (temporary, before_count)
}

/// The reason on a `held:` line under the ticket's `## Handoff`: a hold the
/// frontier honours until the line is removed. The line starts with `held:`
/// (no list marker).
fn handoff_held(body: &[(usize, &str)]) -> Option<String> {
    let start = body
        .iter()
        .position(|(_, l)| l.trim_end() == "## Handoff")?;
    body[start + 1..]
        .iter()
        .map(|(_, l)| *l)
        .take_while(|l| !l.starts_with("## "))
        .find_map(|l| {
            let line = l.trim();
            let prefix = line.get(..5).filter(|p| p.eq_ignore_ascii_case("held:"))?;
            let reason = line[prefix.len()..].trim();
            Some(if reason.is_empty() { "held" } else { reason }.to_string())
        })
}

/// The decision a `## Resolution` states in one line: its first non-empty
/// `gist: <text>` line, else its first non-empty line that does not start
/// `decided-by:`. `body` is the ticket's lines outside fences.
fn resolution_gist(body: &[(usize, &str)]) -> Option<String> {
    let start = body
        .iter()
        .position(|(_, l)| l.trim_end() == "## Resolution")?;
    let section: Vec<&str> = body[start + 1..]
        .iter()
        .map(|(_, l)| *l)
        .take_while(|l| !l.starts_with("## "))
        .map(str::trim)
        .collect();
    section
        .iter()
        .find_map(|l| {
            l.strip_prefix("gist:")
                .map(str::trim)
                .filter(|t| !t.is_empty())
        })
        .or_else(|| {
            section
                .iter()
                .find(|l| {
                    !l.is_empty()
                        && !l.starts_with("decided-by:")
                        && !l.starts_with("gist:")
                        && !l.starts_with('#')
                })
                .copied()
        })
        .map(str::to_string)
}

/// The 1-based line of `key` in a frontmatter block whose first line is
/// line 2; line 2 when the key is not there.
fn key_line_in(frontmatter_lines: &[&str], key: &str) -> usize {
    frontmatter_lines
        .iter()
        .position(|l| {
            let bare = l.trim_start();
            let rest = bare
                .strip_prefix(key)
                .or_else(|| bare.strip_prefix('"')?.strip_prefix(key)?.strip_prefix('"'))
                .or_else(|| {
                    bare.strip_prefix('\'')?
                        .strip_prefix(key)?
                        .strip_prefix('\'')
                });
            rest.is_some_and(|rest| rest.trim_start().starts_with('='))
        })
        .map_or(2, |index| index + 2)
}

/// A ticket's `waits_on`, with a problem for each entry that is not a known
/// condition. A refused value is kept as [`Wait::Invalid`], never dropped:
/// the ticket is still built, and dropping it would read it ready.
fn parse_waits(
    waits_on: Option<&toml::Value>,
    file: &str,
    line: usize,
) -> (Vec<Wait>, Vec<Problem>) {
    let not_strings = || problem(file, line, "`waits_on` must be an array of strings");
    let entries = match waits_on {
        None => return (Vec::new(), Vec::new()),
        Some(toml::Value::Array(entries)) => entries,
        Some(other) => {
            let raw = other.to_string();
            return (vec![Wait::Invalid { raw }], vec![not_strings()]);
        }
    };
    let mut problems = Vec::new();
    let waits = entries
        .iter()
        .map(|entry| {
            let Some(text) = entry.as_str() else {
                problems.push(not_strings());
                return Wait::Invalid {
                    raw: entry.to_string(),
                };
            };
            let (wait, error) = Wait::parse(text);
            problems.extend(error.map(|error| problem(file, line, error.to_string())));
            wait
        })
        .collect();
    (waits, problems)
}

/// `model_floor` and `budget_downshift` (t28), from a ticket's or a map's
/// front matter, with a problem for each wrong value (on its own line; the
/// key then reads as unset).
fn parse_overrides(
    table: &toml::Table,
    file: &str,
    key_line: &dyn Fn(&str) -> usize,
) -> (crate::programme::budget::Overrides, Vec<Problem>) {
    use crate::programme::budget::{ModelFloor, Overrides};
    let mut problems = Vec::new();
    let text = |key: &str| match table.get(key) {
        None => None,
        Some(toml::Value::String(text)) => Some(text.clone()),
        Some(other) => Some(other.to_string()),
    };
    let model_floor = text("model_floor").and_then(|floor_name| {
        let floor = ModelFloor::parse(&floor_name);
        if floor.is_none() {
            problems.push(problem(
                file,
                key_line("model_floor"),
                format!(
                    "model_floor {floor_name:?} is not one of {}",
                    ModelFloor::NAMES
                ),
            ));
        }
        floor
    });
    let never = match text("budget_downshift") {
        None => false,
        Some(downshift) if downshift == "never" => true,
        Some(downshift) => {
            problems.push(problem(
                file,
                key_line("budget_downshift"),
                format!("budget_downshift {downshift:?} is not \"never\""),
            ));
            false
        }
    };
    (Overrides { model_floor, never }, problems)
}

/// A `lane` value, of a ticket or of a map.
fn parse_lane(raw: &toml::Value) -> Result<Lane, String> {
    raw.as_str().and_then(Lane::parse).ok_or_else(|| {
        let shown = match raw {
            toml::Value::String(text) => format!("\"{text}\""),
            other => other.to_string(),
        };
        format!("lane must be {}, got {shown}", Lane::NAMES)
    })
}

/// A `due` value: a quoted `YYYY-MM-DD` string naming a real day. chrono's
/// `%Y-%m-%d` also takes a signed or longer year and one-digit fields, so the
/// day must print back as the exact text it was read from.
fn parse_due(raw_due: &toml::Value) -> Result<chrono::NaiveDate, &'static str> {
    match raw_due {
        toml::Value::String(text) => chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
            .ok()
            .filter(|day| day.format("%Y-%m-%d").to_string() == *text)
            .ok_or(DUE_NOT_A_DATE),
        toml::Value::Datetime(_) => Err("due must be a quoted string \"YYYY-MM-DD\""),
        _ => Err(DUE_NOT_A_DATE),
    }
}

const DUE_NOT_A_DATE: &str = "due must be a date as \"YYYY-MM-DD\"";

/// `held_until` read as a quoted `YYYY-MM-DD` naming a real day.
fn parse_held_until(raw: &toml::Value) -> Result<chrono::NaiveDate, &'static str> {
    const NOT_A_DATE: &str = "held_until must be a date as \"YYYY-MM-DD\"";
    match raw {
        toml::Value::String(text) => chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
            .ok()
            .filter(|day| day.format("%Y-%m-%d").to_string() == *text)
            .ok_or(NOT_A_DATE),
        toml::Value::Datetime(_) => Err("held_until must be a quoted string \"YYYY-MM-DD\""),
        _ => Err(NOT_A_DATE),
    }
}

/// What the map's leading `+++` block says.
#[derive(Default)]
struct FrontMatter {
    metadata: MapMetadata,
    pause: Option<Pause>,
    charter_tickets: Option<u32>,
    overrides: Overrides,
    lane: Option<Lane>,
    problems: Vec<Problem>,
}

// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
/// The ticket `id` read from `text`. The ticket is `None` when its
/// frontmatter cannot be read or its type, mode or status is missing or
/// unknown: nothing else about it can be trusted then.
pub fn parse_ticket(id: &str, text: &str) -> (Option<Ticket>, Vec<Problem>) {
    let file = format!("{id}.md");
    let lines: Vec<&str> = text.lines().collect();
    let mut problems = Vec::new();
    if lines.first().map(|l| l.trim_end()) != Some(FENCE_OF_FRONTMATTER) {
        problems.push(problem(
            &file,
            1,
            "no TOML frontmatter: the file must start with a `+++` line",
        ));
        return (None, problems);
    }
    let Some(close) = lines
        .iter()
        .skip(1)
        .position(|l| l.trim_end() == FENCE_OF_FRONTMATTER)
        .map(|offset| offset + 1)
    else {
        problems.push(problem(
            &file,
            1,
            "the frontmatter has no closing `+++` line",
        ));
        return (None, problems);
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
            problems.push(problem(
                &file,
                line,
                format!("invalid frontmatter: {}", error.message()),
            ));
            return (None, problems);
        }
    };
    let key_line = |key: &str| key_line_in(frontmatter_lines, key);
    for key in table.keys() {
        if ![
            "type",
            "mode",
            "status",
            "blocked_by",
            "waits_on",
            "repos",
            "due",
            "model_floor",
            "budget_downshift",
            "serves",
            "invariant",
            "repairs_main",
            "lane",
            "place",
            "held_on",
            "held_until",
        ]
        .contains(&key.as_str())
        {
            problems.push(problem(
                &file,
                key_line(key),
                format!("unknown frontmatter key `{key}`"),
            ));
        }
    }
    let word = |key: &str| -> Result<String, Problem> {
        match table.get(key) {
            None => Err(problem(&file, 2, format!("frontmatter has no `{key}`"))),
            Some(toml::Value::String(text)) => Ok(text.clone()),
            Some(_) => Err(problem(
                &file,
                key_line(key),
                format!("`{key}` must be a string"),
            )),
        }
    };
    let words = |key: &str| -> Result<Option<Vec<String>>, Problem> {
        let Some(value) = table.get(key) else {
            return Ok(None);
        };
        let not_strings = || {
            problem(
                &file,
                key_line(key),
                format!("`{key}` must be an array of strings"),
            )
        };
        let toml::Value::Array(items) = value else {
            return Err(not_strings());
        };
        items
            .iter()
            .map(|item| item.as_str().map(str::to_string))
            .collect::<Option<Vec<String>>>()
            .map(Some)
            .ok_or_else(not_strings)
    };
    let unknown = |key: &str, text: &str, names: &str| {
        problem(
            &file,
            key_line(key),
            format!("unknown {key} `{text}`: use one of {names}"),
        )
    };
    let kind = word("type").and_then(|text| {
        TicketType::parse(&text).ok_or_else(|| unknown("type", &text, TicketType::NAMES))
    });
    let mode = word("mode")
        .and_then(|text| Mode::parse(&text).ok_or_else(|| unknown("mode", &text, Mode::NAMES)));
    let status = word("status").and_then(|text| {
        Status::parse(&text).ok_or_else(|| unknown("status", &text, Status::NAMES))
    });
    let blocked_by = words("blocked_by");
    let repos = words("repos");
    let (waits_on, wait_problems) = parse_waits(table.get("waits_on"), &file, key_line("waits_on"));
    let serves = words("serves");
    let held_on = words("held_on");
    let invariant = match table.get("invariant") {
        None => Ok(None),
        Some(toml::Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(problem(
            &file,
            key_line("invariant"),
            "`invariant` must be a string",
        )),
    };
    let repairs_main = match table.get("repairs_main") {
        None => Ok(false),
        Some(toml::Value::Boolean(flag)) => Ok(*flag),
        Some(_) => Err(problem(
            &file,
            key_line("repairs_main"),
            "`repairs_main` must be a boolean",
        )),
    };
    problems.extend(wait_problems);
    let kind = kind.map_err(|found| problems.push(found)).ok();
    let mode = mode.map_err(|found| problems.push(found)).ok();
    let status = status.map_err(|found| problems.push(found)).ok();
    let blocked_by = blocked_by
        .map_err(|found| problems.push(found))
        .ok()
        .flatten();
    let repos = repos.map_err(|found| problems.push(found)).ok().flatten();
    let serves = serves.map_err(|found| problems.push(found)).ok().flatten();
    let held_on: Vec<TicketRef> = held_on
        .map_err(|found| problems.push(found))
        .ok()
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| {
            let parsed = TicketRef::parse(&entry);
            if parsed.is_none() {
                problems.push(problem(
                    &file,
                    key_line("held_on"),
                    format!("held_on entry `{entry}` is not a ticket key `<repo>:<slug>/<id>`"),
                ));
            }
            parsed
        })
        .collect();
    let held_until = table.get("held_until").and_then(|raw| {
        parse_held_until(raw)
            .map_err(|message| problems.push(problem(&file, key_line("held_until"), message)))
            .ok()
    });
    let invariant = invariant
        .map_err(|found| problems.push(found))
        .ok()
        .flatten();
    let repairs_main = repairs_main
        .map_err(|found| problems.push(found))
        .ok()
        .unwrap_or(false);
    let due = match (table.get("due"), kind) {
        (Some(raw_due), Some(TicketType::Task)) => parse_due(raw_due)
            .map_err(|message| problems.push(problem(&file, key_line("due"), message)))
            .ok(),
        (Some(_), Some(_)) => {
            problems.push(problem(
                &file,
                key_line("due"),
                "due is only allowed on a task ticket",
            ));
            None
        }
        // No `due`, or a type that did not parse (already a problem).
        (None, _) | (_, None) => None,
    };

    let (overrides, override_problems) = parse_overrides(&table, &file, &key_line);
    problems.extend(override_problems);
    let place = table.get("place").and_then(|raw| {
        let parsed = raw.as_str().and_then(Place::parse);
        if parsed.is_none() {
            let found = match raw.as_str() {
                Some(text) => format!("unknown place `{text}`"),
                None => "`place` must be a string".to_string(),
            };
            problems.push(problem(
                &file,
                key_line("place"),
                format!("{found}: use {}", Place::NAMES),
            ));
        }
        parsed
    });
    let lane = table.get("lane").and_then(|raw| {
        parse_lane(raw)
            .map_err(|why| problems.push(problem(&file, key_line("lane"), why)))
            .ok()
    });

    let body = prose_lines(&lines, close + 1);
    let heading = body
        .iter()
        .find(|(_, l)| l.starts_with("# "))
        .map(|(index, l)| (*index + 1, l[2..].trim().to_string()));
    if heading.is_none() {
        problems.push(problem(
            &file,
            close + 1,
            "no `# ` heading naming the ticket",
        ));
    }
    let has_section = |title: &str| body.iter().any(|(_, l)| l.trim_end() == title);
    let has_question = has_section("## Question");
    let has_resolution = has_section("## Resolution");
    let gist = if has_resolution {
        resolution_gist(&body)
    } else {
        None
    };
    let handoff_held = handoff_held(&body);
    if table.contains_key("held_until") && handoff_held.is_none() && held_on.is_empty() {
        problems.push(problem(
            &file,
            key_line("held_until"),
            "held_until without a hold: add a `held:` line under `## Handoff` or `held_on`, or remove it",
        ));
    }
    let has_look_at = has_section("## Look at");
    let has_answer_looks_like = has_section("## Answer looks like");
    let (look_at_tmp, has_before_count) = look_at_scan(&lines, &body);
    if !has_question {
        problems.push(problem(
            &file,
            heading.as_ref().map_or(close + 1, |(line, _)| *line),
            "no `## Question` section",
        ));
    }
    let (Some(kind), Some(mode), Some(status)) = (kind, mode, status) else {
        return (None, problems);
    };
    let (heading_line, name) = heading.unwrap_or((close + 1, id.to_string()));
    let ticket = Ticket {
        id: id.to_string(),
        name,
        kind,
        mode,
        status,
        blocked_by: blocked_by.unwrap_or_default(),
        waits_on,
        repos,
        has_question,
        has_look_at,
        has_answer_looks_like,
        look_at_tmp,
        has_before_count,
        has_resolution,
        handoff_held,
        held_on,
        held_until,
        gist,
        status_line: key_line("status"),
        blocked_by_line: key_line("blocked_by"),
        waits_on_line: key_line("waits_on"),
        repos_line: key_line("repos"),
        due,
        due_line: key_line("due"),
        heading_line,
        serves,
        serves_line: key_line("serves"),
        invariant,
        repairs_main,
        overrides,
        lane,
        place,
    };
    (Some(ticket), problems)
}

#[cfg(test)]
mod tests {
    use super::super::model::{AnchorKind, MapDoc, MapStatus, Until};
    use super::*;

    const TICKET: &str = "+++\ntype = \"research\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = [\"A\"]\n+++\n# Pick a store\n\n## Question\n\nWhich?\n";

    #[test]
    fn place_takes_only_mac() {
        let with = |line: &str| {
            parse_ticket(
                "B",
                &TICKET.replace("mode = \"afk\"\n", &format!("mode = \"afk\"\n{line}\n")),
            )
        };
        let (ticket, problems) = with("place = \"mac\"");
        assert_eq!(problems, []);
        assert_eq!(ticket.expect("ticket").place, Some(Place::Mac));
        for bad in ["place = \"x\"", "place = 1"] {
            let (ticket, problems) = with(bad);
            assert_eq!(ticket.expect("ticket").place, None);
            assert!(
                problems.len() == 1 && problems[0].message.ends_with("use \"mac\""),
                "{bad}: {problems:?}"
            );
        }
    }

    #[test]
    fn a_ticket_is_read_with_its_defaults() {
        let (ticket, problems) = parse_ticket("B", TICKET);
        assert_eq!(problems, []);
        let ticket = ticket.expect("ticket");
        assert_eq!(ticket.name, "Pick a store");
        assert_eq!(ticket.blocked_by, ["A"]);
        assert_eq!(ticket.repos, None);
        assert_eq!(ticket.blocked_by_line, 5);
        assert!(ticket.has_question && !ticket.has_resolution);
        assert!(!ticket.has_look_at && !ticket.has_answer_looks_like);
    }

    #[test]
    fn a_held_line_under_the_ticket_handoff_is_read() {
        let held = |tail: &str| {
            let text = format!("{TICKET}\n{tail}");
            parse_ticket("B", &text).0.expect("ticket").handoff_held
        };
        assert_eq!(
            held("## Handoff\n\nheld: wait for X\n"),
            Some("wait for X".into())
        );
        assert_eq!(
            held("## Handoff\r\n\r\nHeld: wait\r\n"),
            Some("wait".into())
        );
        assert_eq!(held("## Handoff\n\nheld:\n"), Some("held".into()));
        assert_eq!(held("## Handoff\n\nnothing\n"), None);
        assert_eq!(held("## Notes\n\nheld: x\n"), None);
        assert_eq!(held("## Handoff\n\n```\nheld: x\n```\n"), None);
        assert_eq!(
            held("## Handoff\n\nsoon\n\n## Resolution\n\nheld: x\n"),
            None
        );
    }

    #[test]
    fn held_on_and_held_until_are_read_and_their_faults_refused_on_their_lines() {
        let with = |keys: &str, tail: &str| {
            let text = format!(
                "{}{tail}",
                TICKET.replace("mode = \"afk\"\n", &format!("mode = \"afk\"\n{keys}"))
            );
            parse_ticket("B", &text)
        };
        let (ticket, problems) = with(
            "held_on = [\"greengate:follow-ups/f210\"]\nheld_until = \"2026-12-24\"\n",
            "",
        );
        assert_eq!(problems, []);
        let ticket = ticket.expect("ticket");
        assert_eq!(
            ticket.held_on,
            [TicketRef::parse("greengate:follow-ups/f210").unwrap()]
        );
        assert_eq!(
            ticket.held_until,
            chrono::NaiveDate::from_ymd_opt(2026, 12, 24)
        );
        let lines = |keys: &str, tail: &str| -> Vec<(usize, String)> {
            with(keys, tail)
                .1
                .into_iter()
                .map(|p| (p.line, p.message))
                .collect()
        };
        assert_eq!(
            lines("held_on = [\"2026-12-24\"]\n", ""),
            [(
                4,
                "held_on entry `2026-12-24` is not a ticket key `<repo>:<slug>/<id>`".to_string()
            )]
        );
        assert_eq!(
            lines("held_until = \"soon\"\n", "\n## Handoff\n\nheld: x\n"),
            [(4, "held_until must be a date as \"YYYY-MM-DD\"".to_string())]
        );
        assert_eq!(
            lines("held_until = \"2026-12-24\"\n", ""),
            [(4, "held_until without a hold: add a `held:` line under `## Handoff` or `held_on`, or remove it".to_string())]
        );
        // A `held:` line is a hold for `held_until`.
        assert_eq!(
            lines("held_until = \"2026-12-24\"\n", "\n## Handoff\n\nheld: x\n"),
            []
        );
    }

    /// `TICKET` with `look_at` as its `## Look at` section (starting on line
    /// 15) and a `## Answer looks like` after it.
    fn looking_at(look_at: &str) -> Ticket {
        let text = TICKET.replace(
            "Which?\n",
            &format!("Which?\n\n## Look at\n\n{look_at}\n\n## Answer looks like\n\n/tmp/after\n"),
        );
        let (ticket, problems) = parse_ticket("B", &text);
        assert_eq!(problems, []);
        ticket.expect("ticket")
    }

    #[test]
    fn each_temporary_path_form_under_look_at_is_found() {
        for (look_at, word) in [
            (
                "- `/tmp/greenharness-slots-501/waits.jsonl`: rows",
                "/tmp/greenharness-slots-501/waits.jsonl",
            ),
            ("the /tmp directory", "/tmp"),
            ("in (/private/tmp).", "/private/tmp"),
            ("\"/private/tmp/x\",", "/private/tmp/x"),
            ("read $TMPDIR/x", "$TMPDIR/x"),
            ("read ${TMPDIR}/x;", "${TMPDIR}/x"),
        ] {
            let ticket = looking_at(look_at);
            assert_eq!(
                ticket.look_at_tmp,
                Some((15, word.to_string())),
                "{look_at}"
            );
            assert!(!ticket.has_before_count, "{look_at}");
        }
    }

    #[test]
    fn other_paths_and_other_sections_are_not_temporary() {
        for look_at in [
            "$TMPDIRS/x",
            "x\n\n# Appendix\n\n/tmp/z",
            "${TMPDIR}x",
            "/var/tmp/x",
            "tmp/x",
            "/tmpfs/x",
            "~/.local/state/x/waits.jsonl",
        ] {
            assert_eq!(looking_at(look_at).look_at_tmp, None, "{look_at}");
        }
        let text = TICKET.replace("Which?\n", "Which? /tmp/y\n");
        let (ticket, _) = parse_ticket("B", &text);
        assert_eq!(ticket.expect("ticket").look_at_tmp, None);
    }

    #[test]
    fn a_fenced_path_counts_and_a_before_count_is_read_in_both_forms() {
        let fenced = looking_at("```sh\n## not a heading\njq . /tmp/x/w.jsonl\n```");
        assert_eq!(fenced.look_at_tmp, Some((17, "/tmp/x/w.jsonl".to_string())));
        for line in [
            "Before-count: 23 (2026-12-01)",
            "- Before-count: 23 (2026-12-01)",
            "  * Before-count: 23",
        ] {
            let ticket = looking_at(&format!("- `/tmp/x`\n{line}"));
            assert!(ticket.has_before_count, "{line}");
            assert_eq!(ticket.look_at_tmp, Some((15, "/tmp/x".to_string())));
        }
        for line in [
            "Before-count:",
            "- Before-count: <n> (<date>)",
            "Before-count: pending",
            "```\nBefore-count: 23 (2026-12-01)\n```",
        ] {
            let ticket = looking_at(&format!("- `/tmp/x`\n{line}"));
            assert!(!ticket.has_before_count, "{line}");
        }
    }

    #[test]
    fn the_afk_sections_are_read() {
        let text = TICKET.replace(
            "Which?\n",
            "Which?\n\n## Look at\n\nx\n\n## Answer looks like\n\ny\n",
        );
        let (ticket, problems) = parse_ticket("B", &text);
        assert_eq!(problems, []);
        let ticket = ticket.expect("ticket");
        assert!(ticket.has_look_at && ticket.has_answer_looks_like);
    }

    #[test]
    fn every_fault_of_a_ticket_is_reported_with_its_line() {
        let text = TICKET
            .replace("research", "poetry")
            .replace("\"afk\"", "\"never\"")
            .replace("## Question", "## Ask");
        let (ticket, problems) = parse_ticket("B", &text);
        assert!(ticket.is_none(), "an unknown type or mode drops the ticket");
        let lines: Vec<usize> = problems.iter().map(|p| p.line).collect();
        assert_eq!(lines, [2, 3, 7]);
        assert!(problems[0].message.contains("poetry"));
    }

    #[test]
    fn an_unknown_status_or_broken_frontmatter_drops_the_ticket() {
        let (ticket, problems) = parse_ticket("B", &TICKET.replace("\"open\"", "\"done\""));
        assert!(ticket.is_none());
        assert_eq!(problems[0].line, 4);
        let (ticket, problems) = parse_ticket("B", "# no frontmatter\n");
        assert!(ticket.is_none());
        assert_eq!(problems[0].line, 1);
        let (ticket, problems) = parse_ticket("B", "+++\nstatus = \n+++\n");
        assert!(ticket.is_none());
        assert_eq!(problems[0].line, 2);
    }

    #[test]
    fn a_repeated_handoff_section_is_a_problem() {
        let map = "## Destination\n\nd\n\n## Notes\n\nn\n\n## Decisions so far\n\n## Handoff\n\nx\n\n## Handoff\n\ny\n\n## Not yet specified\n\n## Out of scope\n";
        let (_, problems) = parse_map(map);
        assert!(problems
            .iter()
            .any(|p| p.message == "section `## Handoff` appears twice" && p.line == 15));
        let once = map.replacen("## Handoff\n\ny\n\n", "", 1);
        assert!(parse_map(&once).1.is_empty());
    }

    #[test]
    fn headings_inside_code_fences_do_not_count() {
        let text = TICKET.replace("Which?", "```\n## Resolution\n```");
        let (ticket, _) = parse_ticket("B", &text);
        assert!(!ticket.expect("ticket").has_resolution);
    }

    #[test]
    fn a_resolution_gist_is_its_gist_line_else_its_first_line_after_decided_by() {
        let gist = |resolution: &str| {
            let text = format!("{TICKET}\n## Resolution\n\n{resolution}\n");
            parse_ticket("B", &text).0.expect("ticket").gist
        };
        let cases = [
            ("decided-by: agent\n\nMethod: m\ngist: G", Some("G")),
            (
                "decided-by: agent\n\nFirst line.\nSecond.",
                Some("First line."),
            ),
            ("gist:\ngist: later\nFirst.", Some("later")),
            ("decided-by: agent", None),
            ("### Method\nThe line.", Some("The line.")),
            ("```\ngist: fenced\n```\nPlain.", Some("Plain.")),
        ];
        for (resolution, want) in cases {
            assert_eq!(gist(resolution).as_deref(), want, "{resolution:?}");
        }
        assert_eq!(parse_ticket("B", TICKET).0.expect("ticket").gist, None);
    }

    #[test]
    fn a_map_reports_missing_repeated_and_misordered_sections() {
        let (doc, problems) = parse_map(
            "# Map\n## Destination\nGo far.\n## Decisions so far\n- x (A.md)\n## Notes\n## Notes\n",
        );
        assert_eq!(doc.destination, "Go far.");
        assert_eq!(doc.decisions, "- x (A.md)");
        let found: Vec<(usize, &str)> = problems
            .iter()
            .map(|p| (p.line, p.message.as_str()))
            .collect();
        assert_eq!(found.len(), 4, "{found:?}");
        assert_eq!(found[0].0, 6, "Notes after Decisions so far");
        assert_eq!(found[1].0, 7, "Notes twice");
        assert!(found[2].1.contains("Not yet specified"));
        assert!(found[3].1.contains("Out of scope"));
    }

    fn task_with(extra: &str) -> String {
        TICKET.replace("research", "task").replace(
            "blocked_by = [\"A\"]\n",
            &format!("blocked_by = [\"A\"]\n{extra}\n"),
        )
    }

    fn due_problems(text: &str) -> Vec<(usize, String)> {
        parse_ticket("B", text)
            .1
            .into_iter()
            .map(|p| (p.line, p.message))
            .collect()
    }

    #[test]
    fn a_valid_due_on_a_task_is_read() {
        let (ticket, problems) = parse_ticket("B", &task_with("due = \"2026-11-19\""));
        assert_eq!(problems, []);
        let ticket = ticket.expect("ticket");
        assert_eq!(ticket.due, chrono::NaiveDate::from_ymd_opt(2026, 11, 19));
        assert_eq!(ticket.due_line, 6);
    }

    #[test]
    fn due_on_another_type_gives_only_the_task_only_problem() {
        for value in ["\"2026-11-19\"", "\"next week\""] {
            let text = TICKET.replace("blocked_by", &format!("due = {value}\nblocked_by"));
            assert_eq!(
                due_problems(&text),
                [(5, "due is only allowed on a task ticket".to_string())]
            );
        }
    }

    #[test]
    fn a_malformed_due_is_refused() {
        for value in [
            "\"2026-1-5\"",
            "\"2026-02-30\"",
            "\"next week\"",
            "5",
            "\"02026-1-05\"",
            "\"+999-01-01\"",
            "\" 2026-1-05\"",
        ] {
            assert_eq!(
                due_problems(&task_with(&format!("due = {value}"))),
                [(6, "due must be a date as \"YYYY-MM-DD\"".to_string())],
                "{value}"
            );
        }
        let (ticket, _) = parse_ticket("B", &task_with("due = \"nope\""));
        assert_eq!(ticket.expect("ticket").due, None);
    }

    #[test]
    fn an_unquoted_date_has_its_own_message() {
        assert_eq!(
            due_problems(&task_with("due = 2026-11-19")),
            [(6, "due must be a quoted string \"YYYY-MM-DD\"".to_string())]
        );
    }

    #[test]
    fn an_indented_or_quoted_due_key_reports_its_own_line() {
        for key in ["  due", "\"due\"", "'due'"] {
            assert_eq!(
                due_problems(&task_with(&format!("{key} = \"x\""))),
                [(6, "due must be a date as \"YYYY-MM-DD\"".to_string())],
                "{key}"
            );
        }
    }

    #[test]
    fn an_indented_or_quoted_status_key_reports_its_own_line() {
        for key in ["  status", "\"status\""] {
            let text = TICKET.replace("status = \"open\"", &format!("{key} = \"bogus\""));
            let lines: Vec<usize> = due_problems(&text)
                .into_iter()
                .map(|(line, _)| line)
                .collect();
            assert_eq!(lines, [4], "{key}");
        }
    }

    const MAP_BODY: &str = "# M\n\n## Destination\n\nx\n\n## Notes\n\n## Decisions so far\n\n## Not yet specified\n\n## Out of scope\n";

    #[test]
    fn a_map_front_matter_is_read_and_the_sections_keep_their_lines() {
        let text = format!(
            "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\n+++\n{MAP_BODY}\n## Notes\n"
        );
        let (doc, problems) = parse_map(&text);
        assert_eq!(
            doc.metadata,
            MapMetadata::Set {
                status: MapStatus::Approved,
                approved: chrono::NaiveDate::from_ymd_opt(2026, 12, 3),
            }
        );
        assert!(doc.runnable());
        // `## Notes` repeats on the file's own last line, block included.
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].line, text.lines().count());
    }

    #[test]
    fn a_tickets_budget_overrides_are_read() {
        use crate::programme::budget::{ModelFloor, Overrides};
        let (ticket, problems) = parse_ticket(
            "B",
            &task_with("model_floor = \"opus\"\nbudget_downshift = \"never\""),
        );
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            ticket.expect("ticket").overrides,
            Overrides {
                model_floor: Some(ModelFloor::Opus),
                never: true,
            }
        );
    }

    #[test]
    fn a_wrong_override_value_is_refused_on_its_line() {
        let (ticket, problems) = parse_ticket("B", &task_with("model_floor = \"gpt\""));
        assert_eq!(
            problems
                .iter()
                .map(|p| (p.line, p.message.clone()))
                .collect::<Vec<_>>(),
            [(
                6,
                "model_floor \"gpt\" is not one of opus|sonnet|haiku".to_string()
            )]
        );
        assert_eq!(ticket.expect("ticket").overrides.model_floor, None);
        let (_, problems) = parse_ticket("B", &task_with("budget_downshift = \"sometimes\""));
        assert_eq!(
            problems[0].message,
            "budget_downshift \"sometimes\" is not \"never\""
        );
    }

    #[test]
    fn a_maps_overrides_are_read_and_a_bad_one_keeps_its_approval() {
        use crate::programme::budget::ModelFloor;
        let text = format!("+++\nstatus = \"standing\"\nmodel_floor = \"sonnet\"\n+++\n{MAP_BODY}");
        let (doc, problems) = parse_map(&text);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(doc.overrides.model_floor, Some(ModelFloor::Sonnet));
        let bad = format!("+++\nstatus = \"standing\"\nbudget_downshift = \"no\"\n+++\n{MAP_BODY}");
        let (doc, problems) = parse_map(&bad);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].line, 3);
        assert_eq!(doc.status(), Some(MapStatus::Standing));
        assert!(!doc.overrides.never);
    }

    fn pause_of(key: &str) -> (Option<Pause>, Vec<Problem>) {
        let text = format!("+++\nstatus = \"standing\"\n{key}\n+++\n{MAP_BODY}");
        let (doc, problems) = parse_map(&text);
        (doc.pause, problems)
    }

    #[test]
    fn a_pause_key_is_read_with_each_form_of_until() {
        let (pause, problems) =
            pause_of("pause = { reason = \"saturated\", until = \"2026-12-20\" }");
        assert_eq!(problems, []);
        let pause = pause.expect("a pause");
        assert_eq!(pause.reason, "saturated");
        assert_eq!(
            pause.until,
            Until::Date(chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap())
        );
        let (pause, problems) =
            pause_of("pause = { reason = \"gate\", until = \"homelab:agents-many-nodes/an-t05\" }");
        assert_eq!(problems, []);
        assert_eq!(
            pause.expect("a pause").until,
            Until::Ticket(TicketRef {
                repo: "homelab".into(),
                slug: "agents-many-nodes".into(),
                id: "an-t05".into()
            })
        );
        let (doc, _) = parse_map(MAP_BODY);
        assert_eq!(doc.pause, None);
    }

    #[test]
    fn a_malformed_pause_key_is_a_problem_on_its_own_line_and_the_map_is_invalid() {
        for bad in [
            "pause = true",
            "pause = { reason = \"x\" }",
            "pause = { until = \"2026-12-20\" }",
            "pause = { reason = \" \", until = \"2026-12-20\" }",
            "pause = { reason = \"x\", until = \"2026-02-30\" }",
            "pause = { reason = \"x\", until = 2026-12-20 }",
            "pause = { reason = \"x\", until = \"repo:slug\" }",
            "pause = { reason = \"x\", until = \"repo:../id\" }",
            "pause = { reason = \"x\", until = \"repo:slug/a..b\" }",
            "pause = { reason = \"x\", until = \"2026-12-20\", note = 1 }",
            "pause = { reason = \"a\\tb\", until = \"2026-12-20\" }",
        ] {
            let (pause, problems) = pause_of(bad);
            assert_eq!(pause, None, "{bad}");
            assert_eq!(problems.len(), 1, "{bad}: {problems:?}");
            assert_eq!(problems[0].line, 3, "{bad}");
            assert!(problems[0].message.contains("pause"), "{bad}");
            let (doc, _) = parse_map(&format!(
                "+++\nstatus = \"standing\"\n{bad}\n+++\n{MAP_BODY}"
            ));
            assert!(doc.is_invalid() && !doc.runnable(), "{bad}");
        }
    }

    #[test]
    fn a_map_without_a_block_is_legacy_and_runs() {
        let (doc, problems) = parse_map(MAP_BODY);
        assert_eq!(problems, []);
        assert_eq!(doc.metadata, MapMetadata::Legacy);
        assert!(doc.runnable());
        assert_eq!(doc.claim_refusal(), None);
        assert_eq!(doc.status_label(), "legacy");
    }

    #[test]
    fn the_status_decides_runnable_and_claimable_in_one_place() {
        use crate::programme::model::ClaimRefusal;
        let of = |status| MapDoc {
            metadata: MapMetadata::Set {
                status,
                approved: None,
            },
            ..MapDoc::default()
        };
        let runnable = |s| of(s).runnable();
        assert!(runnable(MapStatus::Approved) && runnable(MapStatus::Standing));
        assert!(!runnable(MapStatus::Proposed));
        assert!(!runnable(MapStatus::Abandoned) && !runnable(MapStatus::Done));
        assert_eq!(
            of(MapStatus::Proposed).claim_refusal(),
            Some(ClaimRefusal::Proposed)
        );
        assert_eq!(
            of(MapStatus::Abandoned).claim_refusal(),
            Some(ClaimRefusal::Abandoned)
        );
        assert_eq!(of(MapStatus::Done).claim_refusal(), None);
        let invalid = MapDoc {
            metadata: MapMetadata::Invalid,
            ..MapDoc::default()
        };
        assert!(!invalid.runnable());
        assert_eq!(invalid.claim_refusal(), Some(ClaimRefusal::InvalidStatus));
    }

    #[test]
    fn a_missing_status_is_reported_at_the_first_key() {
        let text = format!("+++\n\n# a comment\napproved = \"2026-12-03\"\n+++\n{MAP_BODY}");
        let (doc, problems) = parse_map(&text);
        assert_eq!(doc.metadata, MapMetadata::Invalid);
        let missing = problems
            .iter()
            .find(|p| p.message.contains("no `status`"))
            .expect("problem");
        assert_eq!(missing.line, 4);
        let (_, empty) = parse_map(&format!("+++\n+++\n{MAP_BODY}"));
        assert_eq!(empty[0].line, 2);
    }

    const ANCHORED: &str = "# Map\n## Destination\nGo far.\n## Goal anchor\nThe goals, by id.\n- G1: pods run tasks\n- N1: merge policy\n- S1: one real task ran\n## Notes\n## Decisions so far\n## Not yet specified\n## Out of scope\n";

    #[test]
    fn a_goal_anchor_is_read_with_its_lines_and_is_optional() {
        let (doc, problems) = parse_map(ANCHORED);
        assert!(problems.is_empty(), "{problems:?}");
        let items: Vec<(&str, usize)> = doc
            .goal_anchor
            .as_deref()
            .unwrap()
            .iter()
            .map(|item| (item.id.as_str(), item.line))
            .collect();
        assert_eq!(items, [("G1", 6), ("N1", 7), ("S1", 8)]);
        let (plain, problems) = parse_map(&ANCHORED.replace("## Goal anchor\n", ""));
        assert!(plain.goal_anchor.is_none());
        assert!(problems.is_empty(), "no missing section: {problems:?}");
    }

    #[test]
    fn every_fault_of_a_goal_anchor_is_reported_on_its_line() {
        let text = ANCHORED.replace(
            "- G1: pods run tasks\n",
            "- g1: lower case\n- G01: leading zero\n- G1 no colon\n- G1:\n```\n- not counted\n```\n",
        );
        let (doc, problems) = parse_map(&text);
        let found: Vec<(usize, &str)> = problems
            .iter()
            .map(|p| (p.line, p.message.as_str()))
            .collect();
        assert_eq!(
            found.iter().map(|(line, _)| *line).collect::<Vec<_>>(),
            [6, 7, 8, 9, 4],
            "{found:?}"
        );
        assert!(found[0].1.starts_with("goal anchor item has no id"));
        assert!(found[4].1.contains("names no goal"));
        assert_eq!(doc.goal_anchor.unwrap().len(), 2, "N1 and S1 are kept");

        let (_, repeated) = parse_map(&ANCHORED.replace("- N1:", "- G1:"));
        assert_eq!(repeated.len(), 1);
        assert_eq!(repeated[0].line, 7);
        assert_eq!(repeated[0].message, "goal anchor id `G1` repeats line 6");

        let (_, misplaced) = parse_map(&ANCHORED.replace(
            "## Goal anchor\nThe goals, by id.\n- G1: pods run tasks\n- N1: merge policy\n- S1: one real task ran\n## Notes\n",
            "## Notes\n## Goal anchor\n- G1: pods run tasks\n",
        ));
        assert_eq!(misplaced.len(), 1, "{misplaced:?}");
        assert!(misplaced[0].message.contains("out of order"));
    }

    #[test]
    fn serves_and_invariant_are_read_and_their_types_checked() {
        let (ticket, problems) = parse_ticket(
            "A",
            &TICKET.replace(
                "blocked_by",
                "serves = [\"G1\"]\ninvariant = \"no step needs the person\"\nblocked_by",
            ),
        );
        assert!(problems.is_empty(), "{problems:?}");
        let ticket = ticket.unwrap();
        assert_eq!(ticket.serves.as_deref(), Some(&["G1".to_string()][..]));
        assert_eq!(ticket.serves_line, 5);
        assert_eq!(
            ticket.invariant.as_deref(),
            Some("no step needs the person")
        );

        for (extra, line, message) in [
            ("serves = \"G1\"", 5, "`serves` must be an array of strings"),
            ("serves = [1]", 5, "`serves` must be an array of strings"),
            ("invariant = 1", 5, "`invariant` must be a string"),
            (
                "repairs_main = \"yes\"",
                5,
                "`repairs_main` must be a boolean",
            ),
        ] {
            let (_, problems) = parse_ticket(
                "A",
                &TICKET.replace("blocked_by", &format!("{extra}\nblocked_by")),
            );
            let found: Vec<(usize, &str)> = problems
                .iter()
                .map(|p| (p.line, p.message.as_str()))
                .collect();
            assert_eq!(found, [(line, message)], "{extra}");
        }
    }

    #[test]
    fn a_malformed_waits_on_is_refused_on_its_line_and_kept() {
        for (toml_text, raw) in [
            ("[\"github-pr:o/r#1\"]", "github-pr:o/r#1"),
            ("\"github-release:o/r>=1\"", "\"github-release:o/r>=1\""),
            ("[3]", "3"),
        ] {
            let text = TICKET.replace("blocked_by", &format!("waits_on = {toml_text}\nblocked_by"));
            let (ticket, problems) = parse_ticket("B", &text);
            assert_eq!(
                problems.iter().map(|p| p.line).collect::<Vec<_>>(),
                [5],
                "{toml_text}"
            );
            let ticket = ticket.expect("still a ticket");
            assert_eq!(ticket.waits_on, [Wait::Invalid { raw: raw.into() }]);
        }
        let text = TICKET.replace(
            "blocked_by",
            "waits_on = [\"github-release:o/r>=v1.2.3\"]\nblocked_by",
        );
        let (ticket, problems) = parse_ticket("B", &text);
        assert_eq!(problems, []);
        let ticket = ticket.expect("a ticket");
        assert!(matches!(ticket.waits_on[..], [Wait::GithubRelease(_)]));
        assert_eq!(ticket.waits_on_line, 5);
    }

    #[test]
    fn repairs_main_is_read_and_defaults_to_false() {
        let (ticket, problems) = parse_ticket(
            "A",
            &TICKET.replace("blocked_by", "repairs_main = true\nblocked_by"),
        );
        assert!(problems.is_empty(), "{problems:?}");
        assert!(ticket.unwrap().repairs_main);
        let (plain, problems) = parse_ticket("A", TICKET);
        assert!(problems.is_empty(), "{problems:?}");
        assert!(!plain.unwrap().repairs_main);
    }

    #[test]
    fn a_star_bullet_item_is_read_and_a_repeated_anchor_is_reported() {
        let (doc, problems) = parse_map(&ANCHORED.replace("- N1:", "* N1:"));
        assert!(problems.is_empty(), "{problems:?}");
        let kinds: Vec<AnchorKind> = doc.goal_anchor.unwrap().iter().map(|i| i.kind).collect();
        assert_eq!(
            kinds,
            [
                AnchorKind::Goal,
                AnchorKind::NonGoal,
                AnchorKind::StopCondition
            ]
        );

        let twice = ANCHORED.replace("## Notes\n", "## Goal anchor\n- G2: again\n## Notes\n");
        let (_, problems) = parse_map(&twice);
        let found: Vec<(usize, &str)> = problems
            .iter()
            .map(|p| (p.line, p.message.as_str()))
            .collect();
        assert_eq!(found, [(9, "section `## Goal anchor` appears twice")]);
    }

    #[test]
    fn a_map_without_an_anchor_is_told_the_order_it_always_was() {
        let (_, problems) = parse_map(
            "# Map\n## Destination\n## Decisions so far\n## Notes\n## Not yet specified\n## Out of scope\n",
        );
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(
            problems[0].message,
            "section `## Notes` is out of order: the order is `## Destination`, `## Notes`, \
             `## Decisions so far`, `## Not yet specified`, `## Out of scope`"
        );
    }

    /// A ticket and a map carrying `ticket_key` and `map_key`.
    fn lanes(ticket_key: &str, map_key: &str) -> (Ticket, MapDoc, Vec<Problem>) {
        let ticket = TICKET.replacen("+++\n", &format!("+++\n{ticket_key}\n"), 1);
        let (ticket, mut problems) = parse_ticket("t1", &ticket);
        let text = format!("+++\nstatus = \"standing\"\n{map_key}\n+++\n{MAP_BODY}");
        let (map, map_problems) = parse_map(&text);
        problems.extend(map_problems);
        (ticket.expect("the ticket is read"), map, problems)
    }

    #[test]
    fn a_tickets_lane_is_its_own_else_the_maps_else_normal() {
        let factory = "lane = \"factory\"";
        let normal = "lane = \"normal\"";
        for (ticket_key, map_key, expected) in [
            ("", "", Lane::Normal),
            ("", factory, Lane::Factory),
            (factory, "", Lane::Factory),
            (factory, normal, Lane::Factory),
            (normal, factory, Lane::Normal),
        ] {
            let (ticket, map, problems) = lanes(ticket_key, map_key);
            assert_eq!(problems, Vec::new(), "{ticket_key} / {map_key}");
            assert_eq!(
                Lane::of(&ticket, &map),
                expected,
                "{ticket_key} / {map_key}"
            );
        }
    }

    #[test]
    fn a_bad_lane_is_refused_naming_both_words_and_a_map_keeps_its_approval() {
        for bad in ["lane = \"fast\"", "lane = 1", "lane = true"] {
            let (ticket, map, problems) = lanes(bad, bad);
            assert_eq!((ticket.lane, map.lane), (None, None), "{bad}");
            assert_eq!(map.status(), Some(MapStatus::Standing), "{bad}");
            assert_eq!(problems.len(), 2, "{problems:?}");
            for found in &problems {
                assert!(
                    found.message.contains("\"factory\" or \"normal\""),
                    "{found:?}"
                );
            }
        }
    }

    #[test]
    fn charter_tickets_is_read_and_a_bad_value_is_a_problem_that_keeps_the_approval() {
        let map = |key: &str| {
            parse_map(&format!(
                "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\n{key}\n+++\n{MAP_BODY}"
            ))
        };
        let (doc, problems) = map("charter_tickets = 4");
        assert_eq!((doc.charter_tickets, problems.len()), (Some(4), 0));
        for bad in [
            "charter_tickets = 0",
            "charter_tickets = \"x\"",
            "charter_tickets = -1",
        ] {
            let (doc, problems) = map(bad);
            assert_eq!(doc.charter_tickets, None, "{bad}");
            assert!(doc.runnable(), "{bad}: the approval stands");
            assert!(
                problems.iter().any(|p| p
                    .message
                    .contains("charter_tickets must be a positive integer")),
                "{bad}: {problems:?}"
            );
        }
        assert_eq!(parse_map(MAP_BODY).0.charter_tickets, None);
    }
}
