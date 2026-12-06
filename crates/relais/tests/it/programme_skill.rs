//! The `programme` skill teaches the map status the CLI enforces (SPEC §31):
//! its map template parses, and its wording names the statuses, the Approve
//! options and claim exit 8 the CLI uses.

use relais::programme::model::MapStatus;
use relais::programme::parse::parse_map;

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
}

#[test]
fn the_approve_step_names_its_three_options() {
    let step = between(SKILL, "5. **Approve.**", "6. **Commit**");
    for option in ["Approve", "Request changes", "Discard"] {
        assert!(step.contains(&format!("`{option}`")), "missing {option}");
    }
}

#[test]
fn drive_step_zero_refuses_a_map_that_is_not_runnable() {
    let step = between(SKILL, "0. **Check the source.**", "Then adopt what runs");
    assert!(step.contains("proposed") && step.contains("abandoned"));
}

#[test]
fn the_claim_exit_list_names_eight() {
    assert!(SKILL.contains("   - 8: the map is not approved"));
}

#[test]
fn the_skill_status_names_are_the_map_status_variants() {
    let listed = between(SKILL, "`status` is ", ";").replace('\n', " ");
    let names: Vec<&str> = listed.split('|').map(str::trim).collect();
    let variants = MapStatus::ALL.map(MapStatus::as_str);
    assert_eq!(names, variants);
}

#[test]
fn drive_step_stop_keeps_the_approved_date_when_it_sets_done() {
    let stop = between(SKILL, "7. **Stop**", "### The ticket protocol");
    assert!(stop.contains("approved"), "{stop}");
    assert!(stop.contains("git log --diff-filter=A"), "{stop}");
}

#[test]
fn drive_step_two_records_ticket_demand_and_clears_it() {
    let step = between(
        SKILL,
        "2. **Claim what can start now.**",
        "3. **Launch the sessions**",
    );
    assert!(step.contains("--ready <n>"), "step 2 passes --ready");
    assert!(step.contains("--ready 0"), "the drive clears its demand");
    assert!(step.contains("unexpected argument"), "older relais retry");
    assert!(step.contains("yielded_to"), "step 2 reads yielded_to");
}
