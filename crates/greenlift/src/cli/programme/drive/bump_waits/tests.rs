//! The plan's Verification table for bump waits, over the walk and the
//! pass's finish with a fake greenlift.

use super::super::cause::StoppedBy;
use super::super::releases::Held;
use super::super::tests::open_places;
use super::super::ClusterLauncher;
use super::super::{queue, Dues, Greenlift, PassBudget, PassCluster, PassDisk, Ran, Ranks, Report};
use super::*;
use crate::cli::ctx::StartSwitch;
use greenlift_core::test_support::{short_temp_dir, TempDir};
use greenlift_programme::programme::disk_floor;
use greenlift_programme::programme::drive::{Event, Store};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::notify;
use greenlift_programme::programme::worktree_budget::{self, MeasureSource, NewMeasure};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const GIB: u64 = 1024 * 1024 * 1024;
const FLOOR: u64 = 20 * GIB;
/// Free space with room for no worktree, for one, and for many.
const NONE: u64 = 21 * GIB;
const ONE: u64 = 28 * GIB;
const PLENTY: u64 = 500 * GIB;

/// a fake greenlift: `free` host places, and a launch that may fail or leave a
/// running record that takes a worktree.
struct Host {
    state: PathBuf,
    free: Cell<u32>,
    broken: Cell<bool>,
    records: bool,
    frontier: &'static str,
    launched: RefCell<Vec<String>>,
}

impl Greenlift for Host {
    fn run(&self, args: &[String]) -> std::io::Result<Ran> {
        let mut code = 0;
        let free = self.free.get();
        let stdout = match args[1].as_str() {
            "capacity" => json!({
                "free": free, "demand": 0, "cushion": 0, "yielded_to": [],
                "host": {"cap": 5, "sessions": 5 - free, "headroom": 0, "free": free},
                "load_gate": "open", "load_shut": null,
            })
            .to_string(),
            "launches" => "[]".to_string(),
            "frontier" => self.frontier.to_string(),
            "launch" => {
                self.launched.borrow_mut().push(args[3].clone());
                code = i32::from(self.broken.get());
                if self.records {
                    self.record_launch(&args[3]);
                }
                String::new()
            }
            _ => String::new(),
        };
        Ok(Ran {
            code,
            stdout,
            stderr: String::new(),
        })
    }
}

impl Host {
    fn new(state: &Path) -> Self {
        Self {
            state: state.to_path_buf(),
            free: Cell::new(1),
            broken: Cell::new(false),
            records: false,
            frontier: "[]",
            launched: RefCell::new(Vec::new()),
        }
    }

    fn record_launch(&self, ticket: &str) {
        let one = record::LaunchRecord {
            version: record::RECORD_VERSION,
            repo: "relais".into(),
            repo_key: "k".into(),
            slug: "p".into(),
            ticket: ticket.into(),
            session: "0a000000-0000-4000-8000-000000000001".into(),
            driver: "d".into(),
            pid: Some(std::process::id()),
            started: None,
            launcher_pid: None,
            launched_at: chrono::Utc::now().timestamp(),
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: false,
        };
        record::write(&record::launches_dir(&self.state), &one).expect("record");
    }
}

/// One map of a drive.
struct Map {
    repo: &'static str,
    slug: &'static str,
    ready: &'static [&'static str],
    bumped: &'static [&'static str],
    /// The free disk of a repository under the budget; `None` for one with
    /// no footprint.
    disk: Option<u64>,
}

/// The bumped ticket `b` of relais, over a worktree budget with `free` bytes.
fn bumped(free: u64) -> Map {
    Map {
        repo: "relais",
        slug: "p",
        ready: &["b"],
        bumped: &["b"],
        disk: Some(free),
    }
}

/// A factory ticket of another repository.
fn factory() -> Map {
    Map {
        repo: "homelab",
        slug: "f",
        ready: &["f1"],
        bumped: &[],
        disk: None,
    }
}

struct Scene {
    state: TempDir,
    host: Host,
    now: i64,
}

impl Scene {
    fn new(tag: &str) -> Self {
        let state = short_temp_dir(&format!("waits-{tag}"));
        let measure = NewMeasure {
            source: MeasureSource::Reap("prog/p/old".into()),
            bytes: 7 * GIB,
        };
        worktree_budget::record(&state, "k", &[measure], 1).expect("footprint");
        let host = Host::new(&state);
        let scene = Self {
            state,
            host,
            now: chrono::Utc::now().timestamp(),
        };
        scene.bump("b", 7);
        scene
    }

    fn bump(&self, id: &str, at_ms: u64) {
        let ticket = TicketRef::parse(&format!("relais:p/{id}")).expect("ticket");
        Bumps::in_state_dir(&self.state)
            .add(&ticket, "person", "first", at_ms)
            .expect("bump");
    }

    fn pass<'p>(&'p self, gate: &'p Gate, map: &Map, report: &'p mut Report) -> Pass<'p> {
        let own = self.state.join(map.slug);
        let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        Pass {
            gate,
            repo: map.repo.to_string(),
            slug: map.slug,
            dry_run: false,
            greenlift: &self.host,
            reads: Box::new(super::super::read::tests::Answered(&self.host)),
            interrupted: &|| false,
            state_dir: self.state.to_path_buf(),
            own_dir: own.clone(),
            store_path: own.join("events.json"),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: map.slug.to_string(),
            now: self.now,
            open: ids(map.ready).into_iter().collect(),
            titles: Default::default(),
            dues: Dues::default(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: Default::default(),
            ready: ids(map.ready),
            ranks: Ranks {
                bumped: map.bumped.iter().map(|id| (id.to_string(), 7)).collect(),
                factory: if map.slug == "f" {
                    ids(map.ready).into_iter().collect()
                } else {
                    Default::default()
                },
                ..Ranks::default()
            },
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk {
                repo_key: map.disk.map(|_| "k".to_string()),
                repo_dir: PathBuf::new(),
                free: map.disk,
                floor: FLOOR,
                ..PassDisk::default()
            },
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            cluster: PassCluster::default(),
            api: Default::default(),
            fleet: super::super::tests::local_fleet(),
            fleet_rows: Default::default(),
            report,
        }
    }

    /// One drive over `maps`: the walk, then each map's finish.
    fn drive(&self, maps: &[Map]) -> Vec<Report> {
        let gate = Gate::new(1);
        let mut reports: Vec<Report> = maps.iter().map(|_| Report::default()).collect();
        let mut passes: Vec<Pass<'_>> = maps
            .iter()
            .zip(&mut reports)
            .map(|(map, report)| self.pass(&gate, map, report))
            .collect();
        let mut borrowed: Vec<&mut Pass<'_>> = passes.iter_mut().collect();
        let switch = StartSwitch::local(&self.state);
        let walked = queue::start_in_order(&mut borrowed, &[], &switch);
        assert!(walked.failures.iter().all(Option::is_none));
        for pass in &mut passes {
            pass.finish(Path::new("")).expect("finish");
        }
        drop(passes);
        reports
    }

    /// The judgement of one pass over `map`, after `set` says what it saw.
    fn judge(&self, map: &Map, set: impl FnOnce(&mut Pass<'_>)) -> Report {
        let gate = Gate::new(1);
        let mut report = Report::default();
        let mut pass = self.pass(&gate, map, &mut report);
        set(&mut pass);
        pass.judge_bumps();
        drop(pass);
        report
    }

    fn kinds(&self, kind: &str) -> Vec<Value> {
        std::fs::read_to_string(orchestrator::events_path(&self.state))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("json"))
            .filter(|line| line["kind"] == kind)
            .collect()
    }

    fn wait(&self, id: &str) -> Option<waits::Wait> {
        let ticket = TicketRef::parse(&format!("relais:p/{id}")).expect("ticket");
        Waits::in_state_dir(&self.state)
            .read(&ticket)
            .expect("read")
    }

    fn reason(&self, id: &str) -> Option<Reason> {
        self.wait(id).and_then(|wait| wait.reason)
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.state.join("p/pass.log")).unwrap_or_default()
    }

    /// `passes` drives of the refused bump, half an hour apart.
    fn half_hours(&mut self, passes: usize, free: u64) {
        for _ in 0..passes {
            self.drive(&[bumped(free)]);
            self.now += 1800;
        }
    }
}

#[test]
fn a_refused_bump_says_its_worktree_budget_while_the_factory_ticket_starts() {
    let scene = Scene::new("walk");
    let reports = scene.drive(&[bumped(NONE), factory()]);
    assert_eq!(*scene.host.launched.borrow(), ["f1"]);
    assert_eq!(
        reports[0].summary(),
        "idle: 1 ready, worktree budget full; see greenlift programme reap --all --dry-run"
    );
    let events = scene.kinds("ticket_bump_waiting");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["ticket"], "relais:p/b");
    assert_eq!(events[0]["repo"], "relais");
    assert_eq!(events[0]["reason"], "worktree_budget");
    assert_eq!(events[0]["detail"], "worktree budget (relais allows 0)");
    assert!(scene
        .log()
        .contains("bump waits b: worktree budget (relais allows 0)"));
    assert_eq!(
        scene.wait("b").expect("wait").detail,
        "worktree budget (relais allows 0)"
    );
}

#[test]
fn each_reason_is_journalled_once() {
    let mut scene = Scene::new("once");
    scene.half_hours(3, NONE);
    scene.host.free.set(0);
    scene.half_hours(1, PLENTY);
    assert_eq!(scene.reason("b"), Some(Reason::HostFull));
    scene.host.free.set(1);
    scene.half_hours(1, NONE);
    let reasons: Vec<Value> = scene
        .kinds("ticket_bump_waiting")
        .iter()
        .map(|line| line["reason"].clone())
        .collect();
    assert_eq!(reasons, ["worktree_budget", "host_full"]);
}

#[test]
fn a_lifted_budget_starts_the_ticket_and_drops_its_wait() {
    let scene = Scene::new("lift");
    scene.drive(&[bumped(NONE)]);
    assert!(scene.wait("b").is_some());
    scene.drive(&[bumped(PLENTY)]);
    assert_eq!(scene.kinds("ticket_bump_launched").len(), 1);
    assert_eq!(scene.wait("b"), None);
}

#[test]
fn six_hours_on_the_budget_page_once_through_passes_that_start_nothing() {
    let mut scene = Scene::new("stuck");
    scene.half_hours(10, NONE);
    for cause in [Reason::EventRuns, Reason::StartsBusy] {
        scene.judge(&bumped(NONE), |pass| {
            pass.wait_for(Cause::new(cause, "waits"));
        });
        scene.now += 1800;
    }
    scene.half_hours(2, NONE);
    let stuck = scene.kinds("ticket_bump_stuck");
    assert_eq!(stuck.len(), 1);
    let page = notify::page_of(&stuck[0], chrono::Utc::now()).expect("page");
    assert!(page
        .text
        .starts_with("BUMP WAITS relais:p/b - 6h, worktree budget (relais allows 0)"));
    assert!(page
        .text
        .ends_with("greenlift programme reap --all --dry-run"));
}

#[test]
fn a_full_host_or_an_interrupted_streak_pages_nothing() {
    let mut scene = Scene::new("full");
    scene.host.free.set(0);
    scene.half_hours(14, PLENTY);
    assert_eq!(scene.reason("b"), Some(Reason::HostFull));
    scene.host.free.set(1);
    scene.half_hours(4, NONE);
    for _ in 0..14 {
        scene.judge(&bumped(NONE), |pass| pass.ready.clear());
        scene.now += 1800;
    }
    scene.half_hours(4, NONE);
    assert!(scene.kinds("ticket_bump_stuck").is_empty());
}

#[test]
fn a_failed_launch_breaks_the_streak() {
    let mut scene = Scene::new("broken");
    scene.half_hours(10, NONE);
    scene.host.broken.set(true);
    scene.half_hours(1, PLENTY);
    assert_eq!(scene.reason("b"), Some(Reason::StartFailed));
    scene.half_hours(4, NONE);
    assert!(scene.kinds("ticket_bump_stuck").is_empty());
}

/// A cluster that `b` may run in.
fn cluster_for_b() -> PassCluster {
    let launcher = ClusterLauncher {
        launcher: PathBuf::from("/launch.sh"),
        resume: None,
        fork: "bot/relais".to_string(),
    };
    PassCluster {
        launchers: [("relais".to_string(), launcher)].into(),
        tickets: [("b".to_string(), Default::default())].into(),
        ..PassCluster::default()
    }
}

#[test]
fn a_failed_cluster_start_leaves_the_budget_streak_as_it_was() {
    let mut scene = Scene::new("actor");
    scene.half_hours(2, NONE);
    let since = scene.wait("b").expect("wait").refused_since_ms;
    assert!(since.is_some());
    scene.judge(&bumped(NONE), |pass| {
        pass.cluster = cluster_for_b();
        let day = pass.budget.day.clone();
        pass.events.cluster.failed.insert("b".into(), day);
        pass.note_walk_end(0, None, &BTreeMap::new());
        pass.keep_start("b", Start::Unstarted, StartPlace::Cluster);
    });
    let wait = scene.wait("b").expect("wait");
    assert_eq!(wait.reason, Some(Reason::StartFailed));
    assert_eq!(wait.refused_since_ms, since);
}

#[test]
fn a_pass_that_counted_no_seats_does_not_blame_the_budget_of_a_cluster_ticket() {
    let scene = Scene::new("seats");
    scene.judge(&bumped(NONE), |pass| {
        pass.cluster = cluster_for_b();
        pass.wait_for(Cause::new(Reason::StartsBusy, "busy"));
    });
    let wait = scene.wait("b").expect("wait");
    assert_eq!(wait.reason, Some(Reason::StartsBusy));
    assert_eq!(wait.refused_since_ms, None);
    scene.judge(&bumped(NONE), |pass| {
        pass.cluster = cluster_for_b();
        pass.note_walk_end(0, None, &BTreeMap::new());
    });
    assert_eq!(scene.reason("b"), Some(Reason::WorktreeBudget));
}

#[test]
fn a_tripped_charter_is_recorded_by_the_pass_itself() {
    let mut scene = Scene::new("scope");
    scene.host.frontier = r#"[{"id": "b"}]"#;
    let gate = Gate::new(1);
    let mut report = Report {
        tripwire: Some("scope tripwire: 5 tickets".into()),
        ..Report::default()
    };
    let mut pass = scene.pass(&gate, &bumped(PLENTY), &mut report);
    pass.prepare(Path::new("")).expect("prepare");
    pass.finish(Path::new("")).expect("finish");
    drop(pass);
    assert_eq!(scene.reason("b"), Some(Reason::Scope));
}

#[test]
fn a_full_disk_records_every_queued_bump_and_no_event() {
    let scene = Scene::new("floor");
    scene.bump("c", 8);
    let gate = Gate::new(1);
    let mut report = Report::default();
    let mut pass = scene.pass(&gate, &bumped(NONE), &mut report);
    pass.ready.clear();
    pass.open.clear();
    pass.disk.repo_key = None;
    pass.disk_low = Some(disk_floor::Low {
        mount: "/".into(),
        free: 1,
        floor: FLOOR,
    });
    pass.prepare(Path::new("")).expect("leave");
    drop(pass);
    for id in ["b", "c"] {
        assert_eq!(scene.reason(id), Some(Reason::DiskLow));
    }
    assert_eq!(
        Bumps::in_state_dir(&scene.state)
            .list()
            .expect("list")
            .len(),
        2
    );
    assert!(scene.kinds("ticket_bump_waiting").is_empty());
}

#[test]
fn a_sibling_map_that_takes_the_last_worktree_leaves_the_bump_none() {
    let mut scene = Scene::new("sibling");
    scene.host.free.set(3);
    scene.host.records = true;
    let first = Map {
        slug: "a",
        ready: &["a1"],
        bumped: &["a1"],
        ..bumped(ONE)
    };
    scene.drive(&[first, bumped(ONE), factory()]);
    assert_eq!(*scene.host.launched.borrow(), ["a1", "f1"]);
    assert_eq!(
        scene.wait("b").expect("wait").detail,
        "worktree budget (relais allows 0)"
    );
}

#[test]
fn every_other_reason_is_recorded_by_its_word() {
    let scene = Scene::new("words");
    let recorded = |set: &dyn Fn(&mut Pass<'_>)| {
        scene.judge(&bumped(PLENTY), |pass| set(pass));
        scene.reason("b").expect("reason")
    };
    for reason in [
        Reason::MapFailed,
        Reason::LoadHigh,
        Reason::HostFull,
        Reason::CapacityUnread,
        Reason::StartsBusy,
        Reason::Drift,
        Reason::EventRuns,
        Reason::Other,
    ] {
        assert_eq!(
            recorded(&|pass| pass.wait_for(Cause::new(reason, "said"))),
            reason
        );
    }
    assert_eq!(recorded(&|pass| pass.note_scope_tripped()), Reason::Scope);
    for halt in [Halt::Stopped(StoppedBy::Node), Halt::Interrupted] {
        let word = recorded(&|pass| pass.note_walk_end(0, Some(halt), &BTreeMap::new()));
        assert_eq!(word, halt.cause().reason);
    }
    assert_eq!(
        recorded(&|pass| pass.keep_start("b", Start::Failed, StartPlace::Mac)),
        Reason::StartFailed
    );
    assert_eq!(
        recorded(&|pass| pass.report.main_red.held_back.push("b".into())),
        Reason::MainRed
    );
    assert_eq!(
        recorded(&|pass| {
            pass.ready.clear();
            pass.pending.push(Event {
                key: "ended:b".into(),
                kind: EventKind::Ended,
                ticket: Some("b".into()),
                detail: String::new(),
            });
        }),
        Reason::EventRuns
    );
}

#[test]
fn a_blocked_running_later_or_release_bound_bump_records_nothing() {
    let scene = Scene::new("quiet");
    scene.judge(&bumped(NONE), |pass| pass.ready.clear());
    scene.judge(&bumped(NONE), |pass| {
        pass.running.insert("b".into());
    });
    scene.judge(&bumped(NONE), |pass| {
        // Main red holds it back too: the release it waits on comes first.
        let line = "b waits on a release".to_string();
        pass.awaiting.insert("b".into(), Held::OwnWaits(vec![line]));
        pass.report.main_red.held_back.push("b".into());
    });
    assert_eq!(scene.wait("b"), None);
    assert_eq!(scene.log(), "");
}

#[test]
fn a_dry_run_prints_the_line_and_writes_nothing() {
    let scene = Scene::new("dry");
    let report = scene.judge(&bumped(NONE), |pass| pass.dry_run = true);
    assert_eq!(
        report.lines,
        ["bump waits b: worktree budget (relais allows 0)"]
    );
    assert_eq!(scene.wait("b"), None);
    assert_eq!(scene.log(), "");
    assert!(scene.kinds("ticket_bump_waiting").is_empty());
}

#[test]
fn a_bump_made_again_is_journalled_afresh() {
    let scene = Scene::new("again");
    scene.judge(&bumped(NONE), |_| {});
    let ticket = TicketRef::parse("relais:p/b").expect("ticket");
    Bumps::in_state_dir(&scene.state)
        .remove(&ticket)
        .expect("unbump");
    scene.bump("b", 9);
    scene.judge(&bumped(NONE), |_| {});
    assert_eq!(scene.kinds("ticket_bump_waiting").len(), 2);
}

#[test]
fn an_unreadable_wait_is_a_warning_and_no_failure() {
    let scene = Scene::new("garbled");
    scene.judge(&bumped(NONE), |_| {});
    let dir = scene.state.join("programme-bumps/waits");
    for file in std::fs::read_dir(&dir).expect("dir").flatten() {
        std::fs::write(file.path(), "{not json").expect("garble");
    }
    let report = scene.judge(&bumped(NONE), |_| {});
    assert!(report
        .lines
        .iter()
        .any(|line| line.starts_with("warning: bump wait unread")));
    assert_eq!(report.failures, 0);
    assert_eq!(scene.reason("b"), Some(Reason::WorktreeBudget));
}

#[cfg(unix)]
#[test]
fn a_read_only_wait_directory_warns_and_appends_no_event() {
    use std::os::unix::fs::PermissionsExt;
    let scene = Scene::new("readonly");
    let dir = scene.state.join("programme-bumps/waits");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).expect("lock");
    for _ in 0..3 {
        let report = scene.judge(&bumped(NONE), |_| {});
        assert_eq!(report.failures, 0);
        assert!(report
            .lines
            .iter()
            .any(|line| line.starts_with("warning: bump wait not kept")));
    }
    assert!(scene.kinds("ticket_bump_waiting").is_empty());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("unlock");
}

#[test]
fn a_failed_append_warns_keeps_no_wait_and_the_next_pass_appends_once() {
    let scene = Scene::new("append");
    let events = orchestrator::events_path(&scene.state);
    std::fs::create_dir_all(&events).expect("events as a directory");
    let report = scene.judge(&bumped(NONE), |_| {});
    assert_eq!(report.failures, 0);
    assert!(report
        .lines
        .iter()
        .any(|line| line.starts_with("warning: could not record the bump wait")));
    assert_eq!(scene.wait("b"), None);
    let kept = std::fs::read_dir(scene.state.join("programme-bumps/waits")).expect("dir");
    assert_eq!(kept.count(), 0, "neither a wait nor a temporary file");
    std::fs::remove_dir(&events).expect("writable again");
    scene.judge(&bumped(NONE), |_| {});
    assert_eq!(scene.kinds("ticket_bump_waiting").len(), 1);
    assert!(scene.wait("b").is_some());
}

/// Judges `b`, which names the full repository `other` alone, every half hour
/// for six: the map's own budget has room.
#[test]
fn a_bump_charged_elsewhere_says_and_pages_the_full_repository() {
    let mut scene = Scene::new("elsewhere");
    let other = scene.state.join("root/other");
    std::fs::create_dir_all(&other).expect("dir");
    let made = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&other)
        .status()
        .expect("git");
    assert!(made.success());
    let common = greenlift_programme::programme::load::git_common_dir(&Gate::new(1), &other);
    let key = greenlift_programme::programme::claim::repo_key(&common.expect("common dir"));
    let measure = NewMeasure {
        source: MeasureSource::Reap("prog/p/old".into()),
        bytes: 1 << 50,
    };
    worktree_budget::record(&scene.state, &key, &[measure], 1).expect("footprint");
    let root = scene.state.join("root");
    for _ in 0..13 {
        scene.judge(&bumped(PLENTY), |pass| {
            pass.disk.root = root.clone();
            let named = super::super::TicketPlace {
                place: None,
                repos: Some(vec!["other".into()]),
            };
            pass.cluster.tickets.insert("b".into(), named);
            // The map's own refusal is not this ticket's wait.
            pass.wait_for(Cause::new(Reason::WorktreeBudget, "worktree budget full"));
        });
        scene.now += 1800;
    }
    assert_eq!(
        scene.wait("b").expect("wait").detail,
        "worktree budget (other allows 0)"
    );
    let stuck = scene.kinds("ticket_bump_stuck");
    assert_eq!(stuck.len(), 1);
    assert_eq!(stuck[0]["detail"], "worktree budget (other allows 0)");
}
