//! The `programme` skill teaches the map status the CLI enforces (SPEC §31):
//! its map template parses, and its wording names the statuses, the Approve
//! options and claim exit 8 the CLI uses.

use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::parse::parse_map;

const SKILL: &str = include_str!("../../../../claude-plugin/skills/programme/SKILL.md");

fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let start = text
        .find(from)
        .unwrap_or_else(|| panic!("skill lacks {from:?}"));
    let rest = &text[start + from.len()..];
    let end = rest
        .find(to)
        .unwrap_or_else(|| panic!("skill lacks {to:?}"));
    &rest[..end]
}

#[test]
fn the_map_template_opens_with_front_matter_that_parses() {
    let files = between(SKILL, "## The files", "A ticket, `<id>.md`");
    let template = between(files, "```markdown\n", "\n```");
    assert!(template.starts_with("+++\nstatus = \"proposed\"\n+++\n"));
    let (doc, problems) = parse_map(template);
    assert!(problems.is_empty(), "template problems: {problems:?}");
    assert_eq!(doc.status(), Some(MapStatus::Proposed));
    let anchor: Vec<String> = doc
        .goal_anchor
        .expect("the template shows a `## Goal anchor`")
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(anchor, ["G1", "N1", "S1"]);
}

#[test]
fn the_ticket_protocol_carries_the_goals_and_the_invariant_into_the_reviews() {
    let protocol = between(SKILL, "### The ticket protocol", "### Who writes the map");
    for word in [
        "`## Goal anchor`",
        "`serves`",
        "`invariant`",
        "implementation review",
    ] {
        assert!(protocol.contains(word), "protocol lacks {word}");
    }
}

#[test]
fn the_approve_step_names_its_three_options() {
    let step = between(SKILL, "5. **Approve.**", "6. **Commit**");
    for option in ["Approve", "Request changes", "Discard"] {
        assert!(step.contains(&format!("`{option}`")), "missing {option}");
    }
}

#[test]
fn the_skill_status_names_are_the_map_status_variants() {
    let listed = between(SKILL, "`status` is ", ";").replace('\n', " ");
    let names: Vec<&str> = listed.split('|').map(str::trim).collect();
    let variants = MapStatus::ALL.map(MapStatus::as_str);
    assert_eq!(names, variants);
}
