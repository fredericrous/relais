//! What the pass prints: the branches grouped by class, or a JSON array.

use std::collections::BTreeMap;

use greenlift_map::wrap;
use greenlift_programme::programme::stranded::pass::Outcome;
use greenlift_programme::programme::stranded::{Class, Step};
use greenlift_programme::programme::Effects;
use serde_json::{json, Value};

/// The columns no line passes but a branch's own.
const WIDTH: usize = 80;

/// One branch after the pass.
pub(super) struct Row {
    pub(super) repo: String,
    pub(super) branch: String,
    pub(super) pr: Option<u64>,
    pub(super) url: Option<String>,
    pub(super) head: String,
    pub(super) owner: Option<String>,
    pub(super) class: Class,
    pub(super) outcome: Outcome,
}

/// The header words of a class: its reason, or for one whose reason varies
/// by branch, the word they share.
fn words(class: &Class) -> String {
    let shared = match class {
        Class::LiveOwner => "live owner",
        Class::Unknown(_) => "could not be read",
        Class::Held(_) => "held",
        Class::Waiting(_) => "waiting",
        Class::WaitedTooLong(_) => "waited too long",
        Class::Contained(_) => "in another PR",
        Class::BackingOff(_) => "backing off",
        Class::FailedTwice(_) => "failed for good",
        Class::UnknownOwner
        | Class::Unpushed
        | Class::UnpushedDiverged
        | Class::UnpushedAfterMerge
        | Class::InBase
        | Class::TicketOpen
        | Class::ClosedUnmerged
        | Class::PlanActive
        | Class::NoPr
        | Class::MergedWithMore
        | Class::CancelledChecks
        | Class::CancelledAgain
        | Class::RedChecks
        | Class::Conflicting
        | Class::Unreviewed
        | Class::Behind
        | Class::Ready => return class.reason(),
    };
    shared.to_string()
}

/// Where a group goes: what acts first, held and needs-a-session last.
const fn rank(step: Step) -> u8 {
    match step {
        Step::Push => 0,
        Step::OpenPr => 1,
        Step::Rerun => 2,
        Step::RebaseAndLand => 3,
        Step::Merge => 4,
        Step::Wait => 5,
        Step::Report => 6,
        Step::Leave => 7,
        Step::Hold => 8,
        Step::NeedSession => 9,
    }
}

/// What the header says of a step.
const fn step_words(step: Step) -> &'static str {
    match step {
        Step::Leave => "leave",
        Step::Wait => "wait",
        Step::Report => "report",
        Step::Hold => "hold",
        Step::NeedSession => "ask for a session",
        Step::Push => "push",
        Step::OpenPr => "open a PR",
        Step::Rerun => "rerun",
        Step::RebaseAndLand => "rebase and land",
        Step::Merge => "merge",
    }
}

/// The outcome's name and detail.
fn outcome(outcome: &Outcome) -> (&'static str, Option<String>) {
    let (name, detail) = match outcome {
        Outcome::Nothing => ("nothing", None),
        Outcome::Done => ("done", None),
        Outcome::WouldDo => ("would-do", None),
        Outcome::Deferred => ("deferred", None),
        Outcome::Finishing(number) => return ("deferred", Some(finishing(*number))),
        Outcome::Queued(why) => ("queued", Some(why)),
        Outcome::Refused(why) => ("refused", Some(why)),
        Outcome::Unsafe(why) => ("unsafe", Some(why)),
        Outcome::Failed(why) => ("failed", Some(why)),
        Outcome::NeedsSession(why) => ("needs-session", Some(why)),
    };
    (name, detail.cloned())
}

fn finishing(number: u64) -> String {
    format!("finishing #{number}")
}

/// The lines under a row: what its header does not say.
fn details(row: &Row, header: &str) -> Vec<String> {
    let reason = row.class.reason();
    let mut lines = Vec::new();
    match &row.outcome {
        Outcome::Refused(why) => lines.push(format!("refused: {why}")),
        Outcome::Unsafe(why) => lines.push(format!("not safe: {why}")),
        Outcome::Failed(why) => lines.push(format!("failed: {why}")),
        Outcome::NeedsSession(why) if *why != reason => lines.push(why.clone()),
        Outcome::Deferred => lines.push("left for a later pass".to_string()),
        Outcome::Finishing(number) => {
            lines.push(format!("left for a later pass: {}", finishing(*number)));
        }
        Outcome::Queued(why) => lines.push(why.clone()),
        Outcome::Nothing | Outcome::Done | Outcome::WouldDo | Outcome::NeedsSession(_) => {}
    }
    if reason != header {
        lines.insert(0, reason);
    }
    lines
}

/// One detail within 80 columns, its later lines two columns deeper; a word
/// longer than a line is broken inside.
fn detail(text: &str) -> String {
    const INDENT: &str = "    ";
    const DEEPER: &str = "      ";
    wrap(text, WIDTH - DEEPER.len())
        .iter()
        .enumerate()
        .map(|(at, line)| {
            let indent = if at == 0 { INDENT } else { DEEPER };
            format!("{indent}{line}\n")
        })
        .collect()
}

/// Joins `items` with `; ` after `lead`, in lines of at most 80 columns, the
/// later ones indented; the text ends with a period.
fn wrapped(lead: &str, items: &[String]) -> String {
    let mut out = String::new();
    let mut line = lead.to_string();
    // The line holds only its indent.
    let mut fresh = false;
    for (at, item) in items.iter().enumerate() {
        let end = if at + 1 == items.len() { '.' } else { ';' };
        let piece = format!("{item}{end}");
        if !fresh && line.chars().count() + 1 + piece.chars().count() > WIDTH {
            out.push_str(&line);
            out.push('\n');
            line = "  ".to_string();
            fresh = true;
        }
        if !fresh {
            line.push(' ');
        }
        line.push_str(&piece);
        fresh = false;
    }
    out.push_str(&line);
    out.push('\n');
    out
}

/// How much of the repositories the pass read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Read {
    Full,
    /// A repository, or a map of one, could not be read.
    Partly,
    /// A signal, the stop file or a lost ledger ended the pass early.
    Stopped,
}

/// The listing: one group per class, then the lines counting them all. A live
/// or unknown owner is only counted.
pub(super) fn text(rows: &[Row], effects: Effects, read: Read) -> String {
    let mut groups: BTreeMap<(u8, String), Vec<&Row>> = BTreeMap::new();
    for row in rows {
        let key = (rank(row.class.step()), words(&row.class));
        groups.entry(key).or_default().push(row);
    }
    let would = match effects {
        Effects::DryRun => "would ",
        Effects::Write => "",
    };
    let mut out = String::new();
    let mut counts = Vec::new();
    for ((_, header), mut members) in groups {
        counts.push(format!("{header} {}", members.len()));
        members.sort_by_key(|row| (&row.repo, &row.branch));
        let Some(first) = members.first() else {
            continue;
        };
        if matches!(first.class, Class::LiveOwner | Class::UnknownOwner) {
            continue;
        }
        let step = step_words(first.class.step());
        out.push_str(&format!("{header} ({}) -> {would}{step}\n", members.len()));
        for row in members {
            let pr = row
                .pr
                .map_or_else(String::new, |number| format!(" #{number}"));
            out.push_str(&format!("  {}{pr} {}\n", row.repo, row.branch));
            for line in details(row, &header) {
                out.push_str(&detail(&line));
            }
        }
    }
    if counts.is_empty() {
        counts.push(match read {
            Read::Full => "no branch".to_string(),
            Read::Partly | Read::Stopped => "no branch listed".to_string(),
        });
    }
    out.push_str(&wrapped("stranded:", &counts));
    match read {
        Read::Full => {}
        Read::Partly => out.push_str("Not every repository was read in full: stderr says which.\n"),
        Read::Stopped => out.push_str("Stopped early: some repositories or steps were left.\n"),
    }
    out.push_str("Branches older than 14 days are not read.\n");
    out
}

/// Every row, live and unknown owners included.
pub(super) fn json(rows: &[Row]) -> Value {
    rows.iter()
        .map(|row| {
            let (name, detail) = outcome(&row.outcome);
            json!({
                "repo": row.repo,
                "branch": row.branch,
                "pr": row.pr,
                "url": row.url,
                "head": row.head,
                "owner": row.owner,
                "class": row.class.name(),
                "reason": row.class.reason(),
                "step": json!(row.class.step()),
                "outcome": name,
                "outcome_detail": detail,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use greenlift_programme::programme::stranded::HoldReason;

    use super::*;

    fn row(branch: &str, pr: Option<u64>, class: Class, outcome: Outcome) -> Row {
        Row {
            repo: "greenlift".into(),
            branch: branch.into(),
            pr,
            url: None,
            head: "abc".into(),
            owner: None,
            class,
            outcome,
        }
    }

    fn rows() -> Vec<Row> {
        let held = Class::Held(HoldReason::Line("ask first".into()));
        vec![
            row("held/one", Some(3), held, Outcome::WouldDo),
            row(
                "red",
                Some(2),
                Class::RedChecks,
                Outcome::NeedsSession("red checks".into()),
            ),
            row("b/ready", Some(5), Class::Ready, Outcome::WouldDo),
            row("a/ready", Some(4), Class::Ready, Outcome::WouldDo),
            row("new", None, Class::NoPr, Outcome::WouldDo),
            row("mine", None, Class::UnknownOwner, Outcome::Nothing),
            row("theirs", None, Class::LiveOwner, Outcome::Nothing),
        ]
    }

    #[test]
    fn groups_act_first_hold_and_session_last_and_owners_are_only_counted() {
        let expected = "\
no PR (1) -> would open a PR
  greenlift new
green, contains the base (2) -> would merge
  greenlift #4 a/ready
  greenlift #5 b/ready
held (1) -> would hold
  greenlift #3 held/one
    held: ask first
red checks (1) -> would ask for a session
  greenlift #2 red
stranded: no PR 1; green, contains the base 2; live owner 1; owner unknown 1;
  held 1; red checks 1.
Branches older than 14 days are not read.
";
        let listed = text(&rows(), Effects::DryRun, Read::Full);
        assert_eq!(listed, expected);
        assert!(listed.lines().all(|line| line.chars().count() <= 80));
        assert!(text(&rows(), Effects::Write, Read::Full).contains("(2) -> merge\n"));
    }

    #[test]
    fn a_waiting_row_says_its_line_and_the_others_name_the_pr_in_flight() {
        let rows = [
            row(
                "first",
                Some(4),
                Class::Ready,
                Outcome::Queued("waiting: #9 holds the turn".into()),
            ),
            row("next", Some(5), Class::Ready, Outcome::Finishing(4)),
            row("part", Some(6), Class::Contained(4), Outcome::Nothing),
        ];
        let listed = text(&rows, Effects::Write, Read::Full);
        for wanted in [
            "    waiting: #9 holds the turn\n",
            "    left for a later pass: finishing #4\n",
            "    all its changes are in open PR #4\n",
        ] {
            assert!(listed.contains(wanted), "{wanted}: {listed}");
        }
        let listed_json = json(&rows);
        assert_eq!(listed_json[0]["outcome"], "queued");
        assert_eq!(
            listed_json[0]["outcome_detail"],
            "waiting: #9 holds the turn"
        );
        assert_eq!(listed_json[1]["outcome"], "deferred");
        assert_eq!(listed_json[1]["outcome_detail"], "finishing #4");
        assert_eq!(listed_json[2]["class"], "contained");
    }

    #[test]
    fn a_long_detail_wraps_at_80_columns_and_json_keeps_it_whole() {
        let path = format!("/{}", "p".repeat(84));
        let long = format!(
            "greengate land refused the push of this branch: the gate `test-selected` \
             has not run on it\nsee {path} — then land again"
        );
        // With `failed: `, 74 characters, one of them of three bytes, then 75.
        let fits = format!("{}—", "a ".repeat(32) + "b");
        let over = format!("{fits}c");
        assert_eq!("failed: ".len() + fits.chars().count(), 74);
        let rows = [
            row("a", Some(1), Class::Ready, Outcome::Failed(long.clone())),
            row("b", Some(2), Class::Ready, Outcome::Failed(fits.clone())),
            row("c", Some(3), Class::Ready, Outcome::Failed(over)),
        ];
        let listed = text(&rows, Effects::Write, Read::Full);
        let expected = format!(
            "\
green, contains the base (3) -> merge
  greenlift #1 a
    failed: greengate land refused the push of this branch: the gate
      `test-selected` has not run on it see
      /{}
      {} — then land again
  greenlift #2 b
    failed: {fits}
  greenlift #3 c
    failed: {}
      b—c
stranded: green, contains the base 3.
Branches older than 14 days are not read.
",
            "p".repeat(73),
            "p".repeat(11),
            "a ".repeat(32).trim_end(),
        );
        assert_eq!(listed, expected);
        assert!(listed.lines().all(|line| line.chars().count() <= 80));
        assert_eq!(json(&rows)[0]["outcome_detail"], long);
    }

    #[test]
    fn an_empty_listing_after_a_failed_read_does_not_say_no_branch() {
        assert_eq!(
            text(&[], Effects::DryRun, Read::Partly),
            "stranded: no branch listed.\n\
             Not every repository was read in full: stderr says which.\n\
             Branches older than 14 days are not read.\n"
        );
        assert!(text(&[], Effects::DryRun, Read::Full).starts_with("stranded: no branch.\n"));
        assert!(text(&[], Effects::DryRun, Read::Stopped).contains("\nStopped early: "));
    }

    #[test]
    fn json_has_every_row_and_its_outcome() {
        let value = json(&rows());
        let rows = value.as_array().expect("array");
        assert_eq!(rows.len(), 7);
        assert_eq!(
            rows[1],
            json!({"repo": "greenlift", "branch": "red", "pr": 2, "url": null, "head": "abc",
                "owner": null, "class": "red-checks", "reason": "red checks",
                "step": "need-session", "outcome": "needs-session",
                "outcome_detail": "red checks"})
        );
    }
}
