//! `map_merge::merge` against the plan's table of conflict shapes
//! (docs/plans/2026-12-18-programme-map-merge-driver.md). Rows 1, 6, 9 and
//! 13 run on fixtures cut from real maps; the rest on small synthetic maps.

use greenlift_programme::programme::map_merge::{merge, MapMerge};

macro_rules! fixture {
    ($case:literal, $file:literal) => {
        include_str!(concat!("fixtures/map_merge/", $case, "/", $file))
    };
}

fn merged(base: &str, a: &str, b: &str) -> String {
    match merge(base.as_bytes(), a.as_bytes(), b.as_bytes()) {
        MapMerge::Merged(text) => text,
        MapMerge::Refused(reasons) => panic!("refused: {reasons:?}"),
    }
}

fn refused(base: &str, a: &str, b: &str) -> Vec<String> {
    match merge(base.as_bytes(), a.as_bytes(), b.as_bytes()) {
        MapMerge::Refused(reasons) => reasons,
        MapMerge::Merged(text) => panic!("merged:\n{text}"),
    }
}

fn has_reason(reasons: &[String], needle: &str) -> bool {
    reasons.iter().any(|r| r.contains(needle))
}

fn map(decisions: &[&str], handoff: &[&str]) -> String {
    let mut text = String::from(
        "# Map\n\n## Destination\n\nWhere.\n\n## Notes\n\nNotes.\n\n## Decisions so far\n\n",
    );
    for entry in decisions {
        text.push_str(entry);
        text.push('\n');
    }
    text.push_str("\n## Handoff\n\n");
    for entry in handoff {
        text.push_str(entry);
        text.push_str("\n\n");
    }
    text.push_str("## Not yet specified\n\nNone.\n\n## Out of scope\n\nNothing.\n");
    text
}

const D1: &str = "- [one](f1-one.md): first.";
const D2: &str = "- [two](f2-two.md): second.";
const D3: &str = "- [three](f3-three.md): third.";
const D4: &str = "- [four](f4-four.md): fourth.";

fn newest_log() -> Vec<&'static str> {
    vec!["2026-12-10 ten.", "2026-12-09 nine.", "2026-12-08 eight."]
}

#[test]
fn row_1_f133_both_sides_append_decisions() {
    let out = merged(
        fixture!("f133-r1", "base.md"),
        fixture!("f133-r1", "a.md"),
        fixture!("f133-r1", "b.md"),
    );
    assert_eq!(out, fixture!("f133-r1", "expected.md"));
}

#[test]
fn row_1_f421_both_sides_append_decisions() {
    let out = merged(
        fixture!("f421-r1", "base.md"),
        fixture!("f421-r1", "a.md"),
        fixture!("f421-r1", "b.md"),
    );
    assert_eq!(out, fixture!("f421-r1", "expected.md"));
}

#[test]
fn row_2_the_same_added_run_is_kept_once() {
    let base = map(&[D1], &[]);
    let side = map(&[D1, D2], &[]);
    assert_eq!(merged(&base, &side, &side), side);
}

/// Row 2 beyond two identical runs has no corpus merge, so it refuses.
#[test]
fn row_2_an_entry_added_on_both_sides_beside_others_is_refused() {
    let base = map(&[D1], &[]);
    let a = map(&[D1, D2], &[]);
    let b = map(&[D1, D2, D3], &[]);
    let reasons = refused(&base, &a, &b);
    assert!(
        has_reason(&reasons, "entry f2-two added on both sides"),
        "{reasons:?}"
    );
}

/// The implementation review's case: A adds `X` above `P0`, B adds the
/// same `X` and rewrites `P0`. Refused, never `X` kept twice.
#[test]
fn row_9_an_entry_both_sides_added_beside_a_rewrite_is_refused() {
    let base = map(&[], &newest_log());
    let x = "2026-12-11 x.";
    let a = map(
        &[],
        &[
            x,
            "2026-12-10 ten.",
            "2026-12-09 nine.",
            "2026-12-08 eight.",
        ],
    );
    let b = map(
        &[],
        &[
            x,
            "2026-12-10 ten, edited.",
            "2026-12-09 nine.",
            "2026-12-08 eight.",
        ],
    );
    let reasons = refused(&base, &a, &b);
    assert!(has_reason(&reasons, "added on both sides"), "{reasons:?}");
}

#[test]
fn row_3_an_id_taken_twice_with_different_text_is_refused() {
    let base = map(&[D1], &[]);
    let a = map(&[D1, "- [two](f2-two.md): from a."], &[]);
    let b = map(&[D1, "- [two](f2-two.md): from b."], &[]);
    let reasons = refused(&base, &a, &b);
    assert!(has_reason(
        &reasons,
        "key f2-two added twice with different text"
    ));
    assert!(has_reason(&reasons, "renumber one"));
}

#[test]
fn row_4_one_edit_and_the_other_side_adds() {
    let base = map(&[D1, D2], &[]);
    let a = map(&[D1, "- [two](f2-two.md): second, edited."], &[]);
    let b = map(&[D1, D2, D3], &[]);
    let out = merged(&base, &a, &b);
    assert_eq!(
        out,
        map(&[D1, "- [two](f2-two.md): second, edited.", D3], &[])
    );
}

#[test]
fn row_4_a_continuation_line_edit_is_an_edit_of_its_entry() {
    let base = map(&["- [one](f1-one.md): first\n  line.", D2], &[]);
    let a = map(&["- [one](f1-one.md): first\n  line, edited.", D2], &[]);
    let b = map(&["- [one](f1-one.md): first\n  line.", D2, D3], &[]);
    assert_eq!(
        merged(&base, &a, &b),
        map(&["- [one](f1-one.md): first\n  line, edited.", D2, D3], &[])
    );
}

#[test]
fn row_5_two_edits_of_one_entry_are_refused() {
    let base = map(&[D1, D2], &[]);
    let a = map(&[D1, "- [two](f2-two.md): a."], &[]);
    let b = map(&[D1, "- [two](f2-two.md): b."], &[]);
    assert!(has_reason(
        &refused(&base, &a, &b),
        "entry f2-two changed on both sides"
    ));
}

#[test]
fn row_5_an_edit_against_a_delete_is_refused() {
    let base = map(&[D1, D2], &[]);
    let a = map(&[D1, "- [two](f2-two.md): a."], &[]);
    let b = map(&[D1], &[]);
    assert!(has_reason(
        &refused(&base, &a, &b),
        "entry f2-two changed on both sides"
    ));
}

#[test]
fn row_6_f421_both_sides_add_a_handoff_entry_newest_first() {
    let out = merged(
        fixture!("f421-r1", "base.md"),
        fixture!("f421-r1", "a.md"),
        fixture!("f421-r1", "b.md"),
    );
    let handoff: Vec<&str> = out
        .lines()
        .filter(|l| l.starts_with("2026-12-17"))
        .collect();
    assert!(
        handoff[0].contains("closed f421"),
        "B goes above A on a tie"
    );
    assert!(handoff[1].contains("closed f411"));
}

#[test]
fn row_6_a_tie_puts_b_above_a() {
    let base = map(&[], &newest_log());
    let mut a_log = vec!["2026-12-11 a."];
    a_log.extend(newest_log());
    let mut b_log = vec!["2026-12-11 b."];
    b_log.extend(newest_log());
    let mut want = vec!["2026-12-11 b.", "2026-12-11 a."];
    want.extend(newest_log());
    assert_eq!(
        merged(&base, &map(&[], &a_log), &map(&[], &b_log)),
        map(&[], &want)
    );
}

#[test]
fn row_7_entries_added_at_one_place_of_an_oldest_first_log_are_refused() {
    let log = ["2026-12-08 eight.", "2026-12-09 nine.", "2026-12-10 ten."];
    let base = map(&[], &log);
    let a = map(&[], &[log[0], log[1], log[2], "2026-12-11 a."]);
    let b = map(&[], &[log[0], log[1], log[2], "2026-12-11 b."]);
    let reasons = refused(&base, &a, &b);
    assert!(has_reason(&reasons, "oldest-first log"), "{reasons:?}");
}

#[test]
fn row_7_entries_added_at_different_places_still_merge() {
    let log = ["2026-12-08 eight.", "2026-12-10 ten."];
    let base = map(&[], &log);
    let a = map(&[], &[log[0], log[1], "2026-12-12 a."]);
    let b = map(&[], &[log[0], "2026-12-09 b.", log[1]]);
    let want = map(&[], &[log[0], "2026-12-09 b.", log[1], "2026-12-12 a."]);
    assert_eq!(merged(&base, &a, &b), want);
}

#[test]
fn row_8_an_unknown_direction_merges_only_at_the_start() {
    let mixed = ["2026-12-09 nine.", "2026-12-08 eight.", "2026-12-10 ten."];
    let base = map(&[], &mixed);
    let at = |extra: &str, place: usize| {
        let mut log = mixed.to_vec();
        log.insert(place, extra);
        map(&[], &log)
    };
    let start = merged(&base, &at("2026-12-11 a.", 0), &at("2026-12-11 b.", 0));
    assert_eq!(
        start,
        map(
            &[],
            &[
                "2026-12-11 b.",
                "2026-12-11 a.",
                mixed[0],
                mixed[1],
                mixed[2]
            ]
        )
    );
    // The end of an unknown log would read as oldest-first, which has no
    // corpus merge (row 7): refused.
    let end = refused(&base, &at("2026-12-11 a.", 3), &at("2026-12-11 b.", 3));
    assert!(has_reason(&end, "handoff order unknown"), "{end:?}");
    let reasons = refused(&base, &at("2026-12-11 a.", 1), &at("2026-12-11 b.", 1));
    assert!(has_reason(&reasons, "handoff order unknown"));
}

#[test]
fn row_9_f40_a_dated_line_glued_above_a_rewritten_paragraph() {
    let out = merged(
        fixture!("f40-r1", "base.md"),
        fixture!("f40-r1", "a.md"),
        fixture!("f40-r1", "b.md"),
    );
    assert_eq!(out, fixture!("f40-r1", "expected.md"));
    assert_eq!(
        out.matches("filed f35").count(),
        fixture!("f40-r1", "a.md").matches("filed f35").count(),
        "the filed f35 text is kept once, not twice as in person.md"
    );
}

/// A new entry beside a rewritten one with the same date goes to the newer
/// end of the log, where its side put it (decisions follow-ups
/// `1aa350e2b`), not below the rewrite as a tie between two additions.
#[test]
fn row_9_a_new_entry_tied_with_a_rewrite_goes_to_the_newer_end() {
    let base = map(&[], &newest_log());
    let a = map(
        &[],
        &[
            "2026-12-10 new.\n2026-12-10 ten.",
            "2026-12-09 nine.",
            "2026-12-08 eight.",
        ],
    );
    let b = map(
        &[],
        &[
            "2026-12-10 ten, edited.",
            "2026-12-09 nine.",
            "2026-12-08 eight.",
        ],
    );
    let want = map(
        &[],
        &[
            "2026-12-10 new.",
            "2026-12-10 ten, edited.",
            "2026-12-09 nine.",
            "2026-12-08 eight.",
        ],
    );
    assert_eq!(merged(&base, &a, &b), want);

    let log = ["2026-12-08 eight.", "2026-12-09 nine.", "2026-12-10 ten."];
    let base = map(&[], &log);
    let a = map(&[], &[log[0], log[1], "2026-12-10 ten.\n2026-12-10 new."]);
    let b = map(&[], &[log[0], log[1], "2026-12-10 ten, edited."]);
    let want = map(
        &[],
        &[log[0], log[1], "2026-12-10 ten, edited.", "2026-12-10 new."],
    );
    assert_eq!(merged(&base, &a, &b), want);
}

#[test]
fn row_10_two_edits_of_one_handoff_paragraph_are_refused() {
    let base = map(&[], &newest_log());
    let edit = |text: &'static str| {
        let mut log = newest_log();
        log[1] = text;
        map(&[], &log)
    };
    let reasons = refused(
        &base,
        &edit("2026-12-09 nine, a."),
        &edit("2026-12-09 nine, b."),
    );
    assert!(has_reason(
        &reasons,
        "handoff entry 2026-12-09 changed on both sides"
    ));
}

#[test]
fn row_10_a_delete_against_an_edit_is_refused() {
    let base = map(&[], &newest_log());
    let a = map(&[], &["2026-12-10 ten.", "2026-12-08 eight."]);
    let b = map(
        &[],
        &[
            "2026-12-10 ten.",
            "2026-12-09 nine, b.",
            "2026-12-08 eight.",
        ],
    );
    assert!(has_reason(
        &refused(&base, &a, &b),
        "handoff entry 2026-12-09 changed on both sides"
    ));
}

#[test]
fn row_11_two_replaced_handoffs_are_refused() {
    let base = map(&[], &newest_log());
    let a = map(&[], &["2026-12-12 a replaced it."]);
    let b = map(&[], &["2026-12-12 b replaced it."]);
    assert!(has_reason(
        &refused(&base, &a, &b),
        "both sides replaced the handoff"
    ));
}

#[test]
fn row_12_another_section_changed_on_both_sides_is_refused() {
    let base = map(&[D1], &[]);
    let a = base.replace("Notes.", "Notes, a.");
    let b = base.replace("Notes.", "Notes, b.");
    assert!(has_reason(
        &refused(&base, &a, &b),
        "section Notes changed on both sides"
    ));
    let a = base.replace("# Map", "# Map a");
    let b = base.replace("# Map", "# Map b");
    assert!(has_reason(
        &refused(&base, &a, &b),
        "section text above the first heading changed on both sides"
    ));
}

#[test]
fn row_12_sections_changed_on_one_side_each_merge() {
    let base = map(&[D1], &[]);
    let a = base.replace("Notes.", "Notes, a.");
    let b = base.replace("Nothing.", "Nothing, b.");
    let out = merged(&base, &a, &b);
    assert!(out.contains("Notes, a.") && out.contains("Nothing, b."));
}

#[test]
fn row_13_f421_union_repeats_handoff_and_is_refused() {
    let base = fixture!("f421-r1", "base.md");
    let reasons = refused(base, fixture!("f421-union", "union.md"), base);
    assert!(has_reason(&reasons, "sections differ"));
    assert!(has_reason(&reasons, "`## Handoff` appears twice"));
}

#[test]
fn row_13_headings_changed_differently_on_both_sides_are_refused() {
    let base = map(&[D1], &[]);
    let a = base.replace("## Notes", "## Remarks");
    let b = base.replace("## Notes", "## Comments");
    assert!(has_reason(&refused(&base, &a, &b), "sections differ"));
}

#[test]
fn row_13_a_heading_out_of_order_in_the_result_is_refused() {
    let base = map(&[D1], &[]);
    let swapped = base
        .replace("## Out of scope", "## TMP")
        .replace("## Destination", "## Out of scope")
        .replace("## TMP", "## Destination");
    assert!(has_reason(&refused(&base, &swapped, &base), "out of order"));
}

#[test]
fn row_15_line_endings_that_differ_are_refused() {
    let base = map(&[D1], &[]);
    let crlf = base.replace('\n', "\r\n");
    assert!(has_reason(
        &refused(&base, &crlf, &base),
        "line endings differ"
    ));
}

#[test]
fn row_15_bytes_that_are_not_utf8_are_refused() {
    let base = map(&[D1], &[]);
    let outcome = merge(base.as_bytes(), &[0xff, 0xfe], base.as_bytes());
    assert_eq!(outcome, MapMerge::Refused(vec!["not UTF-8".to_string()]));
}

#[test]
fn a_side_that_changed_nothing_leaves_the_other_untouched() {
    let base = map(&[D1], &newest_log());
    let a = map(&[D1, D2, D4], &newest_log());
    assert_eq!(merged(&base, &a, &base), a);
    assert_eq!(merged(&base, &base, &a), a);
}

#[test]
fn a_side_that_drops_the_final_newline_keeps_it_dropped() {
    let base = map(&[D1], &[]);
    let a = base.trim_end_matches('\n').to_string();
    let b = map(&[D1], &["2026-12-11 b."]);
    let out = merged(&base, &a, &b);
    assert!(!out.ends_with('\n'), "{out:?}");
    assert!(out.contains("2026-12-11 b."));
    let none = |text: &str| text.trim_end_matches('\n').to_string();
    assert!(!merged(&none(&base), &none(&a), &none(&b)).ends_with('\n'));
    assert!(merged(&base, &base, &b).ends_with('\n'));
}

#[test]
fn a_map_added_on_both_sides_is_refused() {
    let reasons = refused("", &map(&[D1], &[]), &map(&[D2], &[]));
    assert!(has_reason(&reasons, "no common ancestor"), "{reasons:?}");
}

#[test]
fn a_section_past_the_entry_limit_is_refused() {
    let many: Vec<String> = (0..2001).map(|n| format!("- [t](f{n}-t.md): x.")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let base = map(&refs, &[]);
    let mut a_refs = refs.clone();
    a_refs.push(D1);
    let mut b_refs = refs.clone();
    b_refs.push(D2);
    let reasons = refused(&base, &map(&a_refs, &[]), &map(&b_refs, &[]));
    assert!(
        has_reason(&reasons, "entries, more than the 2000"),
        "{reasons:?}"
    );
}

/// One side's new entry beside the other side's rewrite, at the end of a
/// log of unknown direction, reads as oldest-first and merges (row 9).
#[test]
fn row_9_a_new_entry_beside_a_rewrite_at_the_end_of_an_unknown_log_merges() {
    let mixed = ["2026-12-09 nine.", "2026-12-08 eight.", "2026-12-10 ten."];
    let base = map(&[], &mixed);
    let a = map(
        &[],
        &[mixed[0], mixed[1], "2026-12-10 ten.\n2026-12-11 new."],
    );
    let b = map(&[], &[mixed[0], mixed[1], "2026-12-10 ten, edited."]);
    let want = map(
        &[],
        &[
            mixed[0],
            mixed[1],
            "2026-12-10 ten, edited.",
            "2026-12-11 new.",
        ],
    );
    assert_eq!(merged(&base, &a, &b), want);
}
