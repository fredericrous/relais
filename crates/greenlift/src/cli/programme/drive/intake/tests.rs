use super::super::owner::{Board, BoardUnread};
use super::super::tests::{capacity_answer, release_test_pass};
use super::super::{CliError, FrontierRow, Greenlift, MapReads, Pass, Ran, Report};
use greenlift_core::test_support::{short_temp_dir, TempDir};
use greenlift_programme::programme::capacity::LoadGate;
use greenlift_programme::programme::drive::{
    self, Decision, Entry, Event, EventHost, EventKind, EventPlaces, HostCount, LaunchRow,
    RunState, Store,
};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::launch::{record, Launch, Launcher, Running};
use greenlift_programme::programme::load::RefHead;
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::stranded::board::{BoardBranch, BoardOwner, OwnerState};
use greenlift_programme::programme::stranded::ledger::{Judged, Ledger};
use greenlift_programme::programme::stranded::{Class, HoldReason, WaitFor};
use greenlift_programme::programme::Effects;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const NOW: i64 = 10 * 86_400;

/// A repository named `repo` with maps `p` and `follow-ups`, and a state
/// directory beside it.
struct World {
    _temp: TempDir,
    repo: PathBuf,
    state: PathBuf,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = greenlift_core::git::git_command(dir)
        // The fixture's own repository: no signing, none of the host's hooks.
        .args(["-c", "user.email=t@t", "-c", "user.name=t"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .expect("git runs");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?}: {said}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

impl World {
    fn new(name: &str) -> Self {
        let temp = short_temp_dir(name);
        let (repo, state) = (temp.join("repo"), temp.join("state"));
        for slug in ["p", "follow-ups"] {
            let dir = repo.join("docs/programmes").join(slug);
            std::fs::create_dir_all(&dir).expect("map dir");
            std::fs::write(
                dir.join("map.md"),
                "+++\nstatus = \"approved\"\napproved = \"2026-12-01\"\n+++\n## Destination\n\nx\n",
            )
            .expect("map");
        }
        std::fs::create_dir_all(orchestrator::dir(&state)).expect("state");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "init"]);
        Self {
            _temp: temp,
            repo,
            state,
        }
    }

    /// Creates `branches` and records them in `stranded.json`, the first one
    /// seen longest; the head they all stand at.
    fn judged(&self, branches: &[(&str, Class)]) -> String {
        self.judged_at(branches, NOW - 60)
    }

    /// As [`Self::judged`], by a pass that read the repository at `read_at`.
    fn judged_at(&self, branches: &[(&str, Class)], read_at: i64) -> String {
        let head = git(&self.repo, &["rev-parse", "HEAD"]);
        let mut ledger = Ledger::default();
        for (upto, seen) in (1..=branches.len()).zip(1..) {
            let judged = branches[..upto]
                .iter()
                .map(|(branch, class)| Judged {
                    branch: (*branch).to_string(),
                    class: class.clone(),
                    head: head.clone(),
                    pr: Some(7),
                })
                .collect();
            ledger.repository("repo").replace_branches(judged, seen);
        }
        ledger.repository("repo").pass_succeeded(read_at);
        for (branch, _) in branches {
            git(&self.repo, &["branch", "-f", branch, "HEAD"]);
        }
        ledger.store(&self.ledger()).expect("ledger");
        head
    }

    fn ledger(&self) -> PathBuf {
        orchestrator::dir(&self.state).join("stranded.json")
    }

    /// `step` on a pass of map `slug` over `store`, with t1 open.
    fn pass<T>(&self, slug: &str, store: Store, step: impl FnOnce(&mut Pass<'_>) -> T) -> T {
        let greenlift = Host;
        let interrupted = || false;
        let mut report = Report::default();
        let gate = Gate::new(1);
        let mut pass = release_test_pass(
            &gate,
            &greenlift,
            &interrupted,
            &mut report,
            &self.state,
            store,
        );
        pass.slug = slug;
        pass.now = NOW;
        pass.disk.repo_dir = self.repo.clone();
        step(&mut pass)
    }
}

/// A host with one free place.
struct Host;

impl Greenlift for Host {
    fn run(&self, args: &[String]) -> std::io::Result<Ran> {
        Ok(Ran {
            code: 0,
            stdout: if args[1] == "capacity" {
                capacity_answer(1)
            } else {
                String::new()
            },
            stderr: String::new(),
        })
    }
}

fn head_of(tip: &str, age: i64) -> RefHead {
    RefHead {
        ticket: "t1".into(),
        tip: tip.into(),
        committed_unix: NOW - age,
        merged: false,
    }
}

/// The key, kind and detail of each pending event once the branches are read.
fn taken(pass: &mut Pass<'_>, parked: Vec<RefHead>) -> Vec<(String, EventKind, String)> {
    pass.parked = parked;
    pass.read_stranded();
    pass.pending
        .iter()
        .map(|event| (event.key.clone(), event.kind, event.detail.clone()))
        .collect()
}

/// A `finish` run that is this very process, so it is live.
fn live_finish() -> Entry {
    let mut entry = Entry::pending("live".into(), EventKind::Finish, None, NOW);
    entry.state = RunState::Started;
    entry.pid = Some(std::process::id());
    entry.process_start = greenlift_core::procs::start_time(std::process::id());
    entry
}

fn store_of(key: &str, entry: Entry) -> Store {
    let mut store = Store::default();
    store.events.insert(key.into(), entry);
    store
}

/// `step` on a pass whose gate's budget is spent, over `store`.
fn spent_pass<T>(
    world: &World,
    slug: &str,
    store: Store,
    step: impl FnOnce(&mut Pass<'_>) -> T,
) -> T {
    let greenlift = Host;
    let interrupted = || false;
    let mut report = Report::default();
    let gate = Gate::new(1).budgeted(std::time::Duration::ZERO);
    let mut pass = release_test_pass(
        &gate,
        &greenlift,
        &interrupted,
        &mut report,
        &world.state,
        store,
    );
    pass.slug = slug;
    pass.now = NOW;
    pass.disk.repo_dir = world.repo.clone();
    // Not approved, so `finish` makes no closing run, which would start a
    // real `claude`.
    pass.status = None;
    step(&mut pass)
}

#[test]
fn a_cut_later_step_keeps_the_stranded_keys_and_fails_after_settle() {
    let world = World::new("intake-cut");
    let head = world.judged(&[("prog/p/t1", Class::Unreviewed)]);
    let key = drive::stranded_key("t1", &head);
    let old = || Entry::pending("old".into(), EventKind::Ended, Some("t1".into()), 0);
    let mut store = store_of(&key, old());
    store.events.insert("finished-long-ago".into(), old());
    let (failure, kept) = spent_pass(&world, "p", store, |pass| {
        pass.read_stranded();
        let failure = pass.finish(&world.repo).expect_err("the pass fails");
        let kept: Vec<String> = pass.events.events.keys().cloned().collect();
        (failure.to_string(), kept)
    });
    assert!(
        failure.contains(
            "timed out after 0 s (cut at the stranded entries); \
             the pass ran to its end, with fallbacks from that step on"
        ),
        "{failure}"
    );
    // `settle` ran: it dropped the old entry and kept the stranded key.
    assert_eq!(kept, [key]);
}

#[test]
fn a_held_branch_makes_no_event_when_its_entries_were_cut() {
    // Five days old, judged held: unread, the 24 h rule would end it.
    let world = World::new("intake-cut-parked");
    let head = world.judged(&[("prog/p/t1", Class::Held(HoldReason::Uncommitted))]);
    let key = drive::stranded_key("t1", &head);
    let (found, listed) = spent_pass(&world, "p", Store::default(), |pass| {
        let found = taken(pass, vec![head_of(&head, 5 * 86_400)]);
        (found, pass.listed.contains(&key))
    });
    assert_eq!(found, [], "no event from entries that were never read");
    assert!(listed, "the head's key stays listed");
}

#[test]
fn an_approved_map_whose_reads_were_cut_is_not_drained() {
    let world = World::new("intake-cut-drained");
    let pending = spent_pass(&world, "p", Store::default(), |pass| {
        pass.status = Some(greenlift_programme::programme::model::MapStatus::Approved);
        // The listing reads git, which the spent budget cuts.
        assert_eq!(pass.driven_slugs(), None);
        pass.add_drained();
        pass.pending.len()
    });
    assert_eq!(pending, 0, "no drained event from a cut pass");
}

#[test]
fn a_cut_gate_leaves_the_driven_maps_unknown() {
    let world = World::new("intake-cut-driven");
    let driven = spent_pass(&world, "follow-ups", Store::default(), |pass| {
        pass.driven_slugs()
    });
    assert_eq!(driven, None);
}

#[test]
fn a_listing_that_answers_on_a_cut_gate_is_still_unknown() {
    // No map on disk and no origin: the listing asks git whether origin holds
    // maps, and on a spent gate that read is cut and read as "none", so the
    // listing answers with no map. Only the cut tells it from a real "none".
    let world = World::new("intake-cut-listed");
    std::fs::remove_dir_all(world.repo.join("docs")).expect("no maps on disk");
    let driven = spent_pass(&world, "follow-ups", Store::default(), |pass| {
        pass.driven_slugs()
    });
    assert_eq!(driven, None, "a cut listing is no answer");
    let greenlift = Host;
    let interrupted = || false;
    let mut report = Report::default();
    let gate = Gate::new(1);
    let mut pass = release_test_pass(
        &gate,
        &greenlift,
        &interrupted,
        &mut report,
        &world.state,
        Store::default(),
    );
    pass.disk.repo_dir = world.repo.clone();
    assert_eq!(
        pass.driven_slugs(),
        Some(std::collections::BTreeSet::new()),
        "uncut: none"
    );
}

#[test]
fn a_map_that_leaves_early_after_a_cut_fails() {
    let world = World::new("intake-cut-leave");
    let failure = spent_pass(&world, "p", Store::default(), |pass| {
        assert_eq!(pass.driven_slugs(), None);
        pass.leave("disk low".into()).map_err(|e| e.to_string())
    });
    let failure = failure.expect_err("the pass fails");
    assert!(failure.contains("(cut at the driven maps)"), "{failure}");
}

#[test]
fn a_held_event_whose_preview_read_is_cut_is_neither_run_nor_written() {
    let world = World::new("intake-cut-preview");
    let event = Event {
        key: "held-t1".into(),
        kind: EventKind::Held,
        ticket: Some("t1".into()),
        detail: "push-preview".into(),
    };
    let (ran, written) = spent_pass(&world, "p", Store::default(), |pass| {
        let ran = pass.start_run(&NoLaunch, &event, Decision::Run, "model", &world.repo);
        (ran.expect("no failure yet"), pass.events.events.len())
    });
    assert_eq!((ran, written), (false, 0));
}

struct NoLaunch;

impl Launcher for NoLaunch {
    fn start(&self, launch: &Launch) -> std::io::Result<Box<dyn Running>> {
        panic!("no run starts on a cut read: {}", launch.name);
    }

    fn describe(&self) -> String {
        "none".into()
    }
}

#[test]
fn a_branch_that_needs_a_session_ends_at_once_and_once_per_head() {
    let world = World::new("intake-need");
    let head = world.judged(&[("prog/p/t1", Class::Unreviewed)]);
    let key = drive::stranded_key("t1", &head);
    let found = world.pass("p", Store::default(), |pass| {
        taken(pass, vec![head_of(&head, 60)])
    });
    let reason = "code with no review on record".to_string();
    assert_eq!(found, [(key.clone(), EventKind::Ended, reason)]);
    let judged = Entry {
        kind: EventKind::Ended,
        ticket: Some("t1".into()),
        ..live_finish()
    };
    let again = world.pass("p", store_of(&key, judged), |pass| {
        taken(pass, vec![head_of(&head, 60)])
    });
    assert_eq!(again, []);
}

#[test]
fn a_held_or_waiting_branch_makes_no_event_however_old() {
    for class in [
        Class::Held(HoldReason::Uncommitted),
        Class::Waiting(WaitFor::Checks),
    ] {
        let world = World::new("intake-held");
        let head = world.judged(&[("prog/p/t1", class)]);
        let found = world.pass("p", Store::default(), |pass| {
            taken(pass, vec![head_of(&head, 5 * 86_400)])
        });
        assert_eq!(found, []);
    }
}

#[test]
fn a_hold_judged_days_ago_no_longer_mutes_the_day_rule() {
    let world = World::new("intake-stale");
    let class = Class::Held(HoldReason::Uncommitted);
    let head = world.judged_at(&[("prog/p/t1", class)], NOW - 3 * 86_400);
    let found = world.pass("p", Store::default(), |pass| {
        taken(pass, vec![head_of(&head, 5 * 86_400)])
    });
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].1, EventKind::Ended);
}

#[test]
fn a_moved_heads_entry_is_ignored_and_the_day_rule_applies() {
    let world = World::new("intake-moved");
    world.judged(&[("prog/p/t1", Class::Unreviewed)]);
    git(&world.repo, &["commit", "-qm", "more", "--allow-empty"]);
    git(&world.repo, &["branch", "-f", "prog/p/t1", "HEAD"]);
    let tip = git(&world.repo, &["rev-parse", "HEAD"]);
    let young = world.pass("p", Store::default(), |pass| {
        taken(pass, vec![head_of(&tip, 60)])
    });
    assert_eq!(young, []);
    let old = world.pass("p", Store::default(), |pass| {
        taken(pass, vec![head_of(&tip, 2 * 86_400)])
    });
    assert_eq!(old[0].2, "idle 48h");
}

#[test]
fn an_unreadable_ledger_keeps_the_stranded_keys() {
    let world = World::new("intake-unread");
    std::fs::write(world.ledger(), "not json").expect("write");
    let key = drive::finish_key("docs/a", "abc");
    let listed = world.pass("p", store_of(&key, live_finish()), |pass| {
        assert_eq!(taken(pass, Vec::new()), []);
        assert_eq!(pass.report.failures, 0);
        pass.listed.clone()
    });
    assert!(listed.contains(&key));
}

#[test]
fn each_branch_goes_to_one_map_of_the_repository() {
    let world = World::new("intake-maps");
    world.judged(&[
        ("prog/p/fold-x", Class::Unreviewed),
        ("docs/a", Class::RedChecks),
        ("prog/gone/t9", Class::Conflicting),
        ("prog/p/t1", Class::Unreviewed),
    ]);
    let branches = |slug: &str| -> Vec<String> {
        world.pass(slug, Store::default(), |pass| {
            taken(pass, Vec::new())
                .iter()
                .filter_map(|(key, _, _)| drive::finish_branch(key).map(str::to_string))
                .collect()
        })
    };
    assert_eq!(branches("p"), ["prog/p/fold-x"]);
    assert_eq!(branches("follow-ups"), ["docs/a", "prog/gone/t9"]);
}

#[test]
fn one_finish_run_lives_per_map_and_holds_no_launch() {
    let world = World::new("intake-one");
    world.judged(&[("docs/b", Class::Unreviewed), ("docs/a", Class::Unreviewed)]);
    let run = |store: Store| {
        world.pass("follow-ups", store, |pass| {
            pass.dry_run = true;
            taken(pass, Vec::new());
            let waiting = pass.reserve_event_runs();
            pass.run_events(&world.repo).expect("events");
            let would: Vec<String> = pass
                .report
                .lines
                .iter()
                .filter_map(|line| line.strip_prefix("would run finish "))
                .filter_map(|line| line.split(' ').next())
                .map(str::to_string)
                .collect();
            (waiting, would)
        })
    };
    // The longest seen first, and only it.
    assert_eq!(run(Store::default()), (0, vec!["docs/b".to_string()]));
    assert_eq!(run(store_of("other", live_finish())), (0, Vec::new()));
    let ended = Entry {
        pid: None,
        ..live_finish()
    };
    let runs = world.state.join("own").join("runs");
    std::fs::create_dir_all(&runs).expect("runs");
    std::fs::write(record::exit_path(&runs, "live"), "0\n").expect("exit");
    assert_eq!(run(store_of("other", ended)).1, ["docs/b"]);
}

#[test]
fn a_finish_event_over_the_daily_cap_holds_no_launch() {
    let world = World::new("intake-cap");
    world.judged(&[("docs/a", Class::Unreviewed), ("docs/b", Class::Unreviewed)]);
    let mut store = Store::default();
    for n in 0..drive::RUNS_PER_DAY {
        let entry = Entry::pending(format!("s{n}"), EventKind::Ended, None, NOW);
        store.events.insert(format!("k{n}"), entry);
    }
    let waiting = world.pass("follow-ups", store, |pass| {
        taken(pass, Vec::new());
        pass.reserve_event_runs()
    });
    assert_eq!(waiting, 0);
}

/// What a [`Boarded`] pass reads on the board.
#[derive(Clone, Copy)]
enum Seen {
    Gone,
    Live,
    Unreadable,
}

/// The reads of a pass whose board answers in turn: each read takes the next
/// of `boards`, the last one staying, and gives the branch in `live` a live
/// owner whatever the turn.
struct Boarded {
    boards: Vec<Seen>,
    live: Option<&'static str>,
    reads: Rc<Cell<usize>>,
    claims_broken: bool,
}

impl MapReads for Boarded {
    fn launches(&self, _caller: &str) -> Result<Vec<LaunchRow>, CliError> {
        Ok(Vec::new())
    }

    fn frontier(&self) -> Result<Vec<FrontierRow>, CliError> {
        Ok(Vec::new())
    }

    fn board(&self, branches: &[String]) -> Board {
        let turn = self.reads.replace(self.reads.get() + 1);
        let seen = self.boards[turn.min(self.boards.len() - 1)];
        let entry = |branch: &String| {
            let live = matches!(seen, Seen::Live) || self.live == Some(branch.as_str());
            BoardBranch {
                path: None,
                branch: branch.clone(),
                sessions: Vec::new(),
                owner: Some(BoardOwner {
                    state: if live {
                        OwnerState::Live
                    } else {
                        OwnerState::Gone
                    },
                    session: live.then(|| "s9".to_string()),
                }),
                pushed: None,
            }
        };
        Board {
            repo: "repo".to_string(),
            branches: match seen {
                Seen::Unreadable => Err(BoardUnread::Failed("no board".to_string())),
                Seen::Gone | Seen::Live => Ok(branches.iter().map(entry).collect()),
            },
        }
    }

    fn live_claim(&self, _branch: &str) -> Result<bool, String> {
        if self.claims_broken {
            return Err("broken".to_string());
        }
        Ok(false)
    }
}

/// What one `follow-ups` pass did with its `finish` events.
#[derive(Debug)]
struct Outcome {
    waiting: usize,
    would: Vec<String>,
    held: Vec<String>,
    board_reads: usize,
    free_places: u32,
    entries: usize,
    drained: bool,
}

/// One free place and no load.
struct OnePlace;

impl EventHost for OnePlace {
    fn count(&self) -> HostCount {
        HostCount { cap: 1, live: 0 }
    }

    fn load_gate(&self) -> LoadGate {
        LoadGate::Open
    }
}

/// A dry pass, or a real one that must start nothing, over `branches`.
fn finish_pass(
    name: &str,
    branches: &[(&str, Class)],
    boards: Vec<Seen>,
    live: Option<&'static str>,
    effects: Effects,
) -> Outcome {
    let world = World::new(name);
    world.judged(branches);
    let reads = Rc::new(Cell::new(0));
    let places = EventPlaces::new(Box::new(OnePlace));
    let greenlift = Host;
    let interrupted = || false;
    let mut report = Report::default();
    let gate = Gate::new(1);
    let mut pass = release_test_pass(
        &gate,
        &greenlift,
        &interrupted,
        &mut report,
        &world.state,
        Store::default(),
    );
    pass.slug = "follow-ups";
    pass.now = NOW;
    pass.disk.repo_dir = world.repo.clone();
    pass.dry_run = effects == Effects::DryRun;
    pass.places = &places;
    pass.open = Default::default();
    pass.reads = Box::new(Boarded {
        boards,
        live,
        claims_broken: false,
        reads: Rc::clone(&reads),
    });
    taken(&mut pass, Vec::new());
    let waiting = pass.reserve_event_runs();
    pass.add_drained();
    let drained = pass
        .pending
        .iter()
        .any(|event| event.kind == EventKind::Drained);
    pass.pending.retain(|event| event.kind == EventKind::Finish);
    pass.run_events(&world.repo).expect("events");
    let lines = &pass.report.lines;
    Outcome {
        waiting,
        would: lines
            .iter()
            .filter_map(|line| line.strip_prefix("would run finish "))
            .filter_map(|line| line.split(' ').next())
            .map(str::to_string)
            .collect(),
        held: lines
            .iter()
            .filter(|line| line.contains(": not started, its owner is "))
            .cloned()
            .collect(),
        board_reads: reads.get(),
        free_places: places.free(),
        entries: pass.events.events.len(),
        drained,
    }
}

const ONE: &[(&str, Class)] = &[("docs/a", Class::Unreviewed)];
const TWO: &[(&str, Class)] = &[("docs/b", Class::Unreviewed), ("docs/a", Class::Unreviewed)];

#[test]
fn a_live_owner_starts_no_finish_run_takes_no_place_and_makes_no_drained_event() {
    let found = finish_pass(
        "intake-owner-live",
        ONE,
        vec![Seen::Live],
        None,
        Effects::Write,
    );
    assert_eq!(
        found.held,
        [
            "finish docs/a: not started, its owner is live (session s9); \
          see greenbelay board --repo repo --since 14d"
        ]
    );
    assert_eq!((found.waiting, found.free_places, found.entries), (0, 1, 0));
    assert!(!found.drained, "{found:?}");
    let gone = finish_pass(
        "intake-owner-gone",
        ONE,
        vec![Seen::Gone],
        None,
        Effects::DryRun,
    );
    assert_eq!(gone.would, ["docs/a"]);
    assert_eq!(gone.held, Vec::<String>::new());
}

#[test]
fn an_unreadable_board_is_read_once_and_starts_no_run() {
    let boards = vec![Seen::Unreadable];
    let found = finish_pass("intake-owner-unread", TWO, boards, None, Effects::DryRun);
    assert_eq!((found.board_reads, found.waiting), (1, 0));
    assert_eq!(found.would, Vec::<String>::new());
    assert_eq!(found.held.len(), 2, "{found:?}");
    assert!(found.held[0].contains("its owner is unknown (no board)"));
}

#[test]
fn a_live_first_branch_leaves_the_one_place_to_the_next() {
    let boards = vec![Seen::Gone];
    let found = finish_pass(
        "intake-owner-next",
        TWO,
        boards,
        Some("docs/b"),
        Effects::DryRun,
    );
    assert_eq!(found.would, ["docs/a"]);
    assert_eq!(found.held.len(), 1, "{found:?}");
}

#[test]
fn an_owner_back_between_reservation_and_start_frees_the_place() {
    let boards = vec![Seen::Gone, Seen::Live];
    let found = finish_pass("intake-owner-back", ONE, boards, None, Effects::Write);
    assert_eq!(found.board_reads, 2);
    assert_eq!((found.free_places, found.entries), (1, 0));
    assert_eq!(found.held.len(), 1, "{found:?}");
}

#[test]
fn a_held_line_is_said_once_a_day() {
    let world = World::new("intake-owner-once");
    world.judged(ONE);
    let said = |now: i64| {
        world.pass("follow-ups", Store::default(), |pass| {
            pass.now = now;
            pass.reads = Box::new(Boarded {
                boards: vec![Seen::Live],
                live: None,
                claims_broken: false,
                reads: Rc::default(),
            });
            taken(pass, Vec::new());
            pass.reserve_event_runs();
            pass.run_events(&world.repo).expect("events");
            pass.report.lines.len()
        })
    };
    assert_eq!([said(NOW), said(NOW), said(NOW + 86_400)], [1, 0, 1]);
}

#[test]
fn a_pending_signal_makes_no_event_and_keeps_the_head_listed() {
    let world = World::new("intake-signal");
    let head = world.judged(&[("prog/p/t1", Class::Unreviewed)]);
    let key = drive::stranded_key("t1", &head);
    let greenlift = Host;
    let interrupted = || true;
    let mut report = Report::default();
    let gate = Gate::new(1);
    let mut pass = release_test_pass(
        &gate,
        &greenlift,
        &interrupted,
        &mut report,
        &world.state,
        Store::default(),
    );
    pass.slug = "p";
    pass.now = NOW;
    pass.disk.repo_dir = world.repo.clone();
    assert_eq!(taken(&mut pass, vec![head_of(&head, 60)]), []);
    assert!(pass.listed.contains(&key));
}

/// The finish events of `follow-ups` over a branch of an undriven map, then
/// one of its own whose failed runs are not yet reported: the pager's log,
/// whether that report was recorded, and how many events are pending.
/// `signalled` answers each interrupt check, given how many came before it.
fn given_up_after_a_listing(name: &str, signalled: impl Fn(u32) -> bool) -> (String, bool, usize) {
    let world = World::new(name);
    let own = "prog/follow-ups/t9";
    // The first one seen longest: it is decided first.
    let head = world.judged(&[
        ("prog/gone/t9", Class::Unreviewed),
        (own, Class::Unreviewed),
    ]);
    let key = drive::finish_key(own, &head);
    let mut entry = Entry::pending("failed".into(), EventKind::Finish, None, NOW);
    entry.state = RunState::Started;
    entry.attempts = 10;
    let runs = world.state.join("own").join("runs");
    std::fs::create_dir_all(&runs).expect("runs");
    std::fs::write(record::exit_path(&runs, "failed"), "1\n").expect("exit");
    let checks = Cell::new(0);
    let interrupted = || signalled(checks.replace(checks.get() + 1));
    let greenlift = Host;
    let mut report = Report::default();
    let gate = Gate::new(1);
    let mut pass = release_test_pass(
        &gate,
        &greenlift,
        &interrupted,
        &mut report,
        &world.state,
        store_of(&key, entry),
    );
    pass.slug = "follow-ups";
    pass.now = NOW;
    pass.disk.repo_dir = world.repo.clone();
    let standing = pass.read_standing();
    pass.add_finish_events(&standing);
    let pager = std::fs::read_to_string(orchestrator::dir(&world.state).join("events.jsonl"))
        .unwrap_or_default();
    let said = pass.events.events[&key].failed_said;
    (pager, said, pass.pending.len())
}

#[test]
fn a_signal_during_the_driven_listing_reports_no_later_finish_failure() {
    let (pager, said, pending) =
        given_up_after_a_listing("intake-signal-finish", |before| before > 0);
    assert_eq!(pending, 0, "no event from the branch whose listing was cut");
    assert!(!pager.contains("session_given_up"), "{pager}");
    assert!(!said);
    // Without the signal the same pass does report it.
    let (pager, said, pending) = given_up_after_a_listing("intake-finish-said", |_| false);
    assert_eq!(pending, 1);
    assert!(pager.contains("session_given_up"), "{pager}");
    assert!(said);
    // One poll later, the other map's event is made before the signal. This
    // pins the second poll as the one after the listing: with an earlier one
    // added, no event is made here.
    let (_, said, pending) = given_up_after_a_listing("intake-signal-third", |before| before > 1);
    assert_eq!(pending, 1);
    assert!(!said);
}

#[test]
fn an_unreadable_claim_store_holds_the_branch_and_says_why() {
    let world = World::new("intake-owner-claims");
    world.judged(ONE);
    let lines = world.pass("follow-ups", Store::default(), |pass| {
        pass.dry_run = true;
        pass.reads = Box::new(Boarded {
            boards: vec![Seen::Gone],
            live: None,
            claims_broken: true,
            reads: Rc::default(),
        });
        taken(pass, Vec::new());
        pass.reserve_event_runs();
        pass.report.lines.clone()
    });
    assert!(
        lines
            .iter()
            .any(|line| line.contains("unknown (claims unreadable: broken)")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("could not read the claim of docs/a: broken")),
        "{lines:?}"
    );
}

#[test]
fn a_map_that_cannot_be_loaded_is_named_and_still_counts_as_driven() {
    let world = World::new("intake-lines-load");
    let map = world.repo.join("docs/programmes/p/map.md");
    // Not UTF-8: listed, and no load reads it.
    std::fs::write(map, [0xff, 0xfe]).expect("map");
    let (driven, lines) = world.pass("follow-ups", Store::default(), |pass| pass.driven_maps());
    assert!(driven.expect("all listed").contains("p"));
    assert!(
        lines.iter().any(|line| line
            .starts_with("greenlift: follow-ups: map p cannot be read, its branches wait: ")),
        "{lines:?}"
    );
}

#[test]
fn a_text_is_prefixed_line_by_line() {
    let said = |text| super::prefixed("p", text);
    assert_eq!(said("one"), ["greenlift: p: one"]);
    for text in ["one\ntwo\n", "one\r\ntwo", "one\rtwo", "one\n\n  \ntwo"] {
        assert_eq!(
            said(text),
            ["greenlift: p: one", "greenlift: p: two"],
            "{text:?}"
        );
    }
}

/// Asserts that `lines` are several entries of one line each, all prefixed.
#[cfg(unix)]
fn assert_each_prefixed(lines: &[String]) {
    assert!(lines.len() > 1, "{lines:?}");
    for line in lines {
        assert!(!line.contains(['\n', '\r']), "{lines:?}");
        assert!(line.starts_with("greenlift: follow-ups: "), "{lines:?}");
    }
}

// A directory name may hold a newline on Unix, and the messages name the path.
#[cfg(unix)]
#[test]
fn every_line_of_a_load_error_carries_the_prefix() {
    let world = World::new("intake-lines-many");
    let dir = world.repo.join("docs/programmes/two\nlines");
    std::fs::create_dir_all(&dir).expect("map dir");
    // Not UTF-8: listed, and no load reads it.
    std::fs::write(dir.join("map.md"), [0xff, 0xfe]).expect("map");
    let (driven, lines) = world.pass("follow-ups", Store::default(), |pass| pass.driven_maps());
    assert!(driven.expect("all listed").contains("two\nlines"));
    assert!(
        lines.iter().any(|line| line
            .starts_with("greenlift: follow-ups: lines cannot be read, its branches wait: ")),
        "{lines:?}"
    );
    assert_each_prefixed(&lines);
}

#[cfg(unix)]
#[test]
fn every_line_of_a_listing_note_carries_the_prefix() {
    let world = World::new("intake-lines-note");
    // An unborn head: the maps are on disk and git cannot date them.
    git(&world.repo, &["checkout", "-q", "--orphan", "unborn"]);
    let programmes = world.repo.join("docs/programmes");
    std::fs::rename(programmes.join("p"), programmes.join("two\nlines")).expect("renamed");
    let (driven, lines) = world.pass("follow-ups", Store::default(), |pass| pass.driven_maps());
    // One note is one map, however many lines it prints.
    assert!(driven.expect("all listed").contains("two\nlines"));
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("greenlift: follow-ups: lines: ")
                && line.ends_with("; skipped")),
        "{lines:?}"
    );
    assert_each_prefixed(&lines);
}

#[test]
fn an_unreadable_map_s_note_is_said_when_no_map_is_missing() {
    let world = World::new("intake-lines-unread");
    // An unborn head: the maps are on disk and git cannot date them.
    git(&world.repo, &["checkout", "-q", "--orphan", "unborn"]);
    let (driven, lines) = world.pass("follow-ups", Store::default(), |pass| pass.driven_maps());
    let driven = driven.expect("all listed");
    assert!(driven.contains("p"), "{driven:?}");
    let note = format!("{}: ", Path::new("programmes").join("p").display());
    assert!(
        lines
            .iter()
            .any(|line| line.contains(&note) && line.ends_with("; skipped")),
        "{lines:?}"
    );
}

#[test]
fn a_cut_gate_has_no_line_for_the_driven_maps() {
    let world = World::new("intake-lines-cut");
    let found = spent_pass(&world, "follow-ups", Store::default(), |pass| {
        pass.driven_maps()
    });
    assert_eq!(found, (None, Vec::new()));
}
