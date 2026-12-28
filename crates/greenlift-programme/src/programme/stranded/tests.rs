use super::body::{body_lines, ChangeKind};
use super::*;

const DAY: i64 = 24 * 60 * 60;

fn pr(checks: Checks, body: &str) -> OpenPr {
    OpenPr {
        number: 7,
        draft: false,
        conflicting: Some(false),
        checks: Some(checks),
        body: body_lines(body),
        merge_after_merged: None,
    }
}

/// A gone owner's green, reviewed PR that holds the base: the last row.
fn ready() -> Facts {
    Facts {
        owner: Owner::Gone,
        prs: Some(Prs {
            open: Some(pr(Checks::Green, "")),
            ..Prs::default()
        }),
        unpushed: Some(false),
        origin: Some(Origin::Ancestor),
        uncommitted: Some(false),
        in_base: Some(false),
        handoff_held: Some(Vec::new()),
        ticket_open: Some(false),
        plan_active: Some(false),
        changes: Some(vec![modified("src/lib.rs")]),
        reviewed: true,
        contains_base: Some(true),
        reran: false,
        contained_in: None,
        head_age_secs: 0,
    }
}

fn modified(path: &str) -> Change {
    Change {
        kind: ChangeKind::Modified,
        path: path.into(),
    }
}

fn with(change: impl FnOnce(&mut Facts)) -> Facts {
    let mut facts = ready();
    change(&mut facts);
    facts
}

fn prs(facts: &mut Facts) -> &mut Prs {
    facts.prs.as_mut().expect("prs")
}

fn open(facts: &mut Facts) -> &mut OpenPr {
    prs(facts).open.as_mut().expect("open PR")
}

fn unpushed() -> Facts {
    with(|f| f.unpushed = Some(true))
}

fn no_pr() -> Facts {
    with(|f| f.prs = Some(Prs::default()))
}

#[track_caller]
fn row(facts: &Facts, class: Class, step: Step) {
    let found = classify(facts);
    assert_eq!(found, class);
    assert_eq!(found.step(), step);
}

#[test]
fn row_unpushed_commits_are_pushed() {
    row(&unpushed(), Class::Unpushed, Step::Push);
    let absent = with(|f| {
        f.unpushed = Some(true);
        f.origin = Some(Origin::Absent);
        f.prs = Some(Prs::default());
    });
    row(&absent, Class::Unpushed, Step::Push);
}

#[test]
fn row_unpushed_commits_on_a_diverged_branch_need_a_session() {
    let diverged = with(|f| {
        f.unpushed = Some(true);
        f.origin = Some(Origin::Diverged);
    });
    row(&diverged, Class::UnpushedDiverged, Step::NeedSession);
}

#[test]
fn a_merged_pr_never_pushes() {
    for origin in [Origin::Absent, Origin::Ancestor, Origin::Diverged] {
        for open in [None, Some(pr(Checks::Green, ""))] {
            let facts = with(|f| {
                f.unpushed = Some(true);
                f.origin = Some(origin);
                f.prs = Some(Prs {
                    merged: true,
                    closed_unmerged: false,
                    open,
                });
            });
            row(&facts, Class::UnpushedAfterMerge, Step::NeedSession);
        }
    }
}

#[test]
fn an_old_closed_pr_beside_an_open_one_still_pushes() {
    let mut facts = unpushed();
    prs(&mut facts).closed_unmerged = true;
    row(&facts, Class::Unpushed, Step::Push);
}

#[test]
fn row_uncommitted_files_are_held() {
    let facts = with(|f| f.uncommitted = Some(true));
    row(&facts, Class::Held(HoldReason::Uncommitted), Step::Hold);
}

#[test]
fn unpushed_commits_come_before_uncommitted_files() {
    let mut facts = unpushed();
    facts.uncommitted = Some(true);
    row(&facts, Class::Unpushed, Step::Push);
}

#[test]
fn row_a_patch_already_in_the_base_is_reported() {
    let facts = with(|f| f.in_base = Some(true));
    row(&facts, Class::InBase, Step::Report);
}

#[test]
fn row_held_lines_and_several_merge_after_names_hold() {
    let line = |text: &str| Class::Held(HoldReason::Line(text.into()));
    let body = with(|f| open(f).body = body_lines("held: preview"));
    row(&body, line("preview"), Step::Hold);
    let handoff = with(|f| f.handoff_held = Some(vec!["ask".into()]));
    row(&handoff, line("ask"), Step::Hold);
    let several = with(|f| open(f).body = body_lines("merge-after: a#1, b#2"));
    let names = [("a", 1), ("b", 2)].map(|(repo, number)| PrName {
        repo: Some(repo.into()),
        number,
    });
    let held = Class::Held(HoldReason::SeveralMergeAfter(names.to_vec()));
    row(&several, held, Step::Hold);
    let unreadable = with(|f| open(f).body = body_lines("merge-after: soon"));
    assert_eq!(classify(&unreadable).step(), Step::Hold);
}

#[test]
fn held_comes_before_needs_a_session() {
    let mut facts = with(|f| open(f).body = body_lines("held: preview"));
    open(&mut facts).checks = Some(Checks::Red);
    facts.ticket_open = Some(true);
    facts.reviewed = false;
    facts.head_age_secs = 3 * DAY;
    assert_eq!(classify(&facts).step(), Step::Hold);
}

#[test]
fn row_waits_then_need_a_session_after_a_day_on_one_head() {
    let waiting = [
        (
            with(|f| {
                open(f).body = body_lines("merge-after: a#1");
                open(f).merge_after_merged = Some(false);
            }),
            WaitFor::MergeAfter,
        ),
        (with(|f| open(f).draft = true), WaitFor::Draft),
        (
            with(|f| open(f).checks = Some(Checks::Pending)),
            WaitFor::Checks,
        ),
    ];
    for (mut facts, wait) in waiting {
        facts.head_age_secs = DAY;
        row(&facts, Class::Waiting(wait), Step::Wait);
        facts.head_age_secs = DAY + 1;
        row(&facts, Class::WaitedTooLong(wait), Step::NeedSession);
    }
    let merged = with(|f| {
        open(f).body = body_lines("merge-after: a#1");
        open(f).merge_after_merged = Some(true);
    });
    row(&merged, Class::Ready, Step::Merge);
}

#[test]
fn row_an_open_ticket_needs_a_session() {
    let facts = with(|f| f.ticket_open = Some(true));
    row(&facts, Class::TicketOpen, Step::NeedSession);
}

#[test]
fn row_a_closed_pr_with_none_open_is_reported_and_never_reopened() {
    for unpushed in [false, true] {
        let facts = with(|f| {
            f.unpushed = Some(unpushed);
            f.prs = Some(Prs {
                closed_unmerged: true,
                ..Prs::default()
            });
        });
        row(&facts, Class::ClosedUnmerged, Step::Report);
    }
}

#[test]
fn row_no_pr_with_an_active_plan_needs_a_session() {
    let mut facts = no_pr();
    facts.plan_active = Some(true);
    row(&facts, Class::PlanActive, Step::NeedSession);
}

#[test]
fn row_no_pr_opens_one() {
    row(&no_pr(), Class::NoPr, Step::OpenPr);
}

#[test]
fn pushed_commits_beyond_a_merged_pr_open_nothing() {
    let mut facts = no_pr();
    prs(&mut facts).merged = true;
    row(&facts, Class::MergedWithMore, Step::NeedSession);
}

#[test]
fn row_cancelled_checks_are_rerun_once() {
    let mut facts = with(|f| open(f).checks = Some(Checks::Cancelled));
    row(&facts, Class::CancelledChecks, Step::Rerun);
    facts.reran = true;
    row(&facts, Class::CancelledAgain, Step::NeedSession);
}

#[test]
fn row_red_or_conflicting_needs_a_session() {
    let red = with(|f| open(f).checks = Some(Checks::Red));
    row(&red, Class::RedChecks, Step::NeedSession);
    let conflicting = with(|f| open(f).conflicting = Some(true));
    row(&conflicting, Class::Conflicting, Step::NeedSession);
}

#[test]
fn row_unreviewed_code_needs_a_session() {
    let code = with(|f| f.reviewed = false);
    row(&code, Class::Unreviewed, Step::NeedSession);
    let docs = with(|f| {
        f.reviewed = false;
        f.changes = Some(vec![modified("docs/a.md")]);
    });
    row(&docs, Class::Ready, Step::Merge);
}

#[test]
fn unreviewed_code_never_reaches_merge() {
    for contains_base in [true, false] {
        for age in [0, 2 * DAY] {
            let facts = with(|f| {
                f.reviewed = false;
                f.contains_base = Some(contains_base);
                f.head_age_secs = age;
            });
            assert_eq!(classify(&facts).step(), Step::NeedSession);
        }
    }
}

#[test]
fn row_green_behind_the_base_is_rebased_and_landed() {
    let facts = with(|f| f.contains_base = Some(false));
    row(&facts, Class::Behind, Step::RebaseAndLand);
}

#[test]
fn row_green_holding_the_base_is_merged() {
    row(&ready(), Class::Ready, Step::Merge);
}

#[test]
fn an_unknown_or_live_owner_never_yields_a_write_step() {
    // One branch for each step the pass can take.
    let every_step = [
        unpushed(),
        no_pr(),
        ready(),
        with(|f| f.contains_base = Some(false)),
        with(|f| open(f).checks = Some(Checks::Cancelled)),
        with(|f| f.uncommitted = Some(true)),
        with(|f| f.ticket_open = Some(true)),
    ];
    for owner in [Owner::Live, Owner::Unknown] {
        for mut facts in every_step.clone() {
            facts.owner = owner;
            assert_eq!(classify(&facts).step(), Step::Leave);
        }
    }
}

/// Takes one fact away.
type Hide = fn(&mut Facts);

#[test]
fn a_fact_that_cannot_be_read_leads_to_no_step_and_is_named() {
    let unreadable: [(Hide, Fact); 10] = [
        (|f| f.prs = None, Fact::PullRequests),
        (|f| f.unpushed = None, Fact::Unpushed),
        (|f| f.uncommitted = None, Fact::Uncommitted),
        (|f| f.in_base = None, Fact::InBase),
        (|f| f.handoff_held = None, Fact::HandoffHeld),
        (|f| f.ticket_open = None, Fact::TicketOpen),
        (|f| open(f).checks = None, Fact::Checks),
        (|f| open(f).conflicting = None, Fact::Conflicting),
        (|f| f.contains_base = None, Fact::ContainsBase),
        (
            |f| {
                f.reviewed = false;
                f.changes = None;
            },
            Fact::Changes,
        ),
    ];
    for (hide, fact) in unreadable {
        row(&with(hide), Class::Unknown(fact), Step::Leave);
    }
    let mut origin = unpushed();
    origin.origin = None;
    row(&origin, Class::Unknown(Fact::Origin), Step::Leave);
    let mut plan = no_pr();
    plan.plan_active = None;
    row(&plan, Class::Unknown(Fact::PlanActive), Step::Leave);
    let after = with(|f| open(f).body = body_lines("merge-after: a#1"));
    row(&after, Class::Unknown(Fact::MergeAfterMerged), Step::Leave);
}

#[test]
fn a_reason_says_what_failed_and_what_is_waited_on() {
    let failed = FailedStep {
        step: Step::Push,
        error: "rejected".into(),
    };
    assert_eq!(
        Class::Unknown(Fact::Checks).reason(),
        "could not read the PR's checks"
    );
    assert_eq!(
        Class::BackingOff(failed.clone()).reason(),
        "push failed under an hour ago: rejected"
    );
    assert_eq!(
        Class::FailedTwice(failed).reason(),
        "push failed for good on this head: rejected"
    );
    let several = with(|f| open(f).body = body_lines("merge-after: a#1, #2"));
    assert_eq!(
        classify(&several).reason(),
        "merge-after names several PRs: a#1, #2"
    );
    let bare = with(|f| open(f).body = body_lines("merge-after:"));
    assert_eq!(
        classify(&bare).reason(),
        "merge-after cannot be read: (empty)"
    );
    assert_eq!(Class::Ready.reason(), "green, contains the base");
    let handoff = with(|f| f.handoff_held = Some(vec!["\u{1b}[31mask\u{7}".into()]));
    assert_eq!(classify(&handoff).reason(), "held: ask");
}

#[test]
fn events_and_classes_have_stable_names() {
    let events = [Step::Push, Step::OpenPr, Step::Merge, Step::Hold]
        .map(|step| step.event().map(Event::name));
    assert_eq!(
        events,
        [
            Some("stranded_pushed"),
            Some("stranded_pr_opened"),
            Some("stranded_merged"),
            Some("stranded_held"),
        ]
    );
    assert_eq!(Step::Rerun.event(), None);
    assert_eq!(Class::Unknown(Fact::Origin).name(), "unknown");
    assert_eq!(Class::Held(HoldReason::Uncommitted).name(), "held");
    assert_eq!(
        Class::WaitedTooLong(WaitFor::Draft).name(),
        "waited-too-long"
    );
}

#[test]
fn the_local_head_is_judged_while_it_holds_unpushed_commits() {
    let (local, origin) = (Some("l"), Some("o"));
    assert_eq!(judged_head(local, origin, Some(true)), local);
    assert_eq!(judged_head(local, origin, Some(false)), origin);
    assert_eq!(judged_head(local, None, Some(false)), local);
    assert_eq!(judged_head(None, origin, None), origin);
    assert_eq!(judged_head(local, origin, None), None);
}

#[test]
fn failures_hold_back_only_a_step_that_acts() {
    let failed = FailedStep {
        step: Step::Merge,
        error: "no".into(),
    };
    assert_eq!(
        after_failures(Class::Ready, Attempt::BackingOff(failed.clone())),
        Class::BackingOff(failed.clone())
    );
    assert_eq!(
        after_failures(Class::Unpushed, Attempt::NeedsSession(failed.clone())).step(),
        Step::NeedSession
    );
    assert_eq!(after_failures(Class::Ready, Attempt::Clear), Class::Ready);
    assert_eq!(
        after_failures(Class::InBase, Attempt::NeedsSession(failed)),
        Class::InBase
    );
}

#[test]
fn a_contained_pr_waits_before_any_other_row_of_an_open_pr() {
    for checks in [Checks::Green, Checks::Red, Checks::Cancelled] {
        let facts = with(|f| {
            open(f).checks = Some(checks);
            f.contains_base = Some(false);
            f.contained_in = Some(9);
        });
        row(&facts, Class::Contained(9), Step::Wait);
    }
    assert_eq!(
        Class::Contained(9).reason(),
        "all its changes are in open PR #9"
    );
}
