//! The fleet on a `FakeState`: what an unread primary stops, what the rows of
//! other nodes keep this one from, and the renewal of running sessions.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use greenlift::shared_state::fake::FakeState;
use greenlift::shared_state::tick::{HostKind, TicketRef};
use greenlift::shared_state::{
    FleetRecord, FleetRow, Launched, Principal, RowState, Shared, SharedState, TicketAnswer,
    TicketRequest,
};
use greenlift_core::test_support::{short_temp_dir, TempDir};
use greenlift_programme::programme::claim::{ClaimKey, Contest, ProgrammeState, Store};
use greenlift_programme::programme::drive::{self, EventKind};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::RefHead;
use greenlift_programme::programme::main_ci::{CacheWrites, Verdict};
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::orchestrator;
use serde_json::json;

use super::super::super::{now_unix, CliOutcome, Fetch, Format};
use super::super::read::tests::Answered;
use super::super::tests::open_places;
use super::super::tick::drive_with;
use super::super::{
    main_red, DriveArgs, Dues, Greenlift, Pass, PassBudget, PassDisk, Ran, Ranks, Report,
};
use super::{Fleet, RunBy, Setup};

/// Past any ticket lease.
const LAPSE_SECS: i64 = 2 * 3600;

fn fleet_on(fake: &FakeState, node: &str, state_dir: &Path, by: RunBy) -> Fleet {
    Fleet::new(Setup {
        shared: Arc::new(fake.clone()),
        node: node.to_string(),
        host: HostKind::Mac,
        repos: Vec::new(),
        seats: Box::new(|| 0),
        by,
        dry_run: false,
        state_dir: state_dir.to_path_buf(),
    })
}

/// Records every command; answers `launches` and `frontier` as given.
#[derive(Default)]
struct Calls {
    launches: String,
    frontier: String,
    made: RefCell<Vec<Vec<String>>>,
}

impl Greenlift for Calls {
    fn run(&self, args: &[String]) -> std::io::Result<Ran> {
        self.made.borrow_mut().push(args.to_vec());
        let stdout = match args.get(1).map(String::as_str) {
            Some("launches") => self.launches.clone(),
            Some("frontier") => self.frontier.clone(),
            _ => String::new(),
        };
        Ok(Ran {
            code: 0,
            stdout,
            stderr: String::new(),
        })
    }
}

struct NoCi;

impl main_red::MainCi for NoCi {
    fn verdict(&self, _: &Path, _: CacheWrites) -> Verdict {
        panic!("no map is read")
    }

    fn existing_repair(&self, _: &Path, _: &str, _: &[String]) -> Option<String> {
        panic!("no map is read")
    }
}

struct Scene {
    fake: FakeState,
    store: Store,
    programme: ProgrammeState,
    dir: TempDir,
}

impl Scene {
    fn new(tag: &str) -> Self {
        let dir = short_temp_dir(&format!("fleet-{tag}"));
        Self {
            fake: FakeState::new(),
            store: Store::in_state_dir(&dir),
            programme: ProgrammeState {
                repo: "alpha".into(),
                repo_path: "/r".into(),
                slug: "p".into(),
                key: ClaimKey {
                    repo_key: "path-key".into(),
                    slug: "p".into(),
                },
                shared_repo_key: Some("owner:alpha".into()),
                ready: Vec::new(),
                open: BTreeMap::new(),
                closed: BTreeSet::new(),
                branch_held: BTreeSet::new(),
            },
            dir,
        }
    }

    fn fleet(&self, node: &str, by: RunBy) -> Fleet {
        fleet_on(&self.fake, node, &self.dir, by)
    }

    fn request(&self, id: &str, session: &str) -> TicketRequest {
        TicketRequest {
            repo_key: "owner:alpha".into(),
            slug: "p".into(),
            id: id.into(),
            holder: Principal::operator(session),
            contest: Contest::Refuse,
        }
    }

    /// `session` of `node` holds `id` and its row names it.
    fn launched(&self, id: &str, node: &str, session: &str) {
        let TicketAnswer::Granted(lease) = self
            .fake
            .claim_ticket(&self.request(id, session))
            .expect("claim")
        else {
            panic!("granted");
        };
        let record = FleetRecord {
            node: node.into(),
            session: Some(session.into()),
            launched: Launched::Tick,
            state: RowState::Running,
            report: None,
            attempts: 0,
            cluster_failed_on: None,
        };
        self.fake.write_fleet_row(&lease, &record).expect("write");
    }

    fn row(&self, id: &str) -> Option<FleetRow> {
        let ticket = TicketRef {
            repo_key: "owner:alpha".into(),
            slug: "p".into(),
            id: id.into(),
        };
        match greenlift::shared_state::tick::read_row(&self.fake, &ticket).expect("read") {
            Shared::Shared(row) => row,
            Shared::NodeDecides => None,
        }
    }

    fn events(&self) -> Vec<String> {
        std::fs::read_to_string(orchestrator::dir(&self.dir).join("events.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|line| {
                serde_json::from_str::<serde_json::Value>(line).expect("json")["kind"]
                    .as_str()
                    .expect("kind")
                    .to_string()
            })
            .collect()
    }

    /// Runs `step` on an approved map's pass over `open`, the rows read.
    fn pass<R>(
        &self,
        fleet: &Fleet,
        greenlift: &dyn Greenlift,
        open: &[&str],
        step: impl FnOnce(&mut Pass<'_>) -> R,
    ) -> R {
        let rows = fleet
            .map_rows(&self.programme, &self.store, now_unix())
            .expect("keyed")
            .expect("read");
        let gate = Gate::new(1);
        let interrupted = || false;
        let mut report = Report::default();
        let own_dir = self.dir.join("own");
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: fleet.setup.dry_run,
            greenlift,
            reads: Box::new(Answered(greenlift)),
            interrupted: &interrupted,
            state_dir: self.dir.to_path_buf(),
            store_path: own_dir.join("events.json"),
            own_dir,
            events: drive::Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: now_unix(),
            open: open.iter().map(|id| id.to_string()).collect(),
            titles: BTreeMap::new(),
            dues: Dues::default(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            fleet,
            fleet_rows: rows,
            report: &mut report,
        };
        step(&mut pass)
    }
}

fn said(fleet: &Fleet) -> Vec<String> {
    fleet.said.borrow().clone()
}

/// One tick's drive of one map: its outcome, and every command it ran.
fn tick_drive(fleet: &Fleet) -> (CliOutcome, Vec<Vec<String>>) {
    let greenlift = Calls::default();
    let dir = PathBuf::from("docs/programmes/p");
    let outcome = drive_with(
        &DriveArgs {
            slug: Some("p"),
            root: None,
            dir: Some(&dir),
            fetch: Fetch::LastFetch,
            dry_run: false,
            format: Format::Text,
        },
        &greenlift,
        (&greenlift_core::disk::StatvfsProbe, 0),
        &NoCi,
        fleet,
    )
    .expect("the drive ends");
    (outcome, greenlift.made.into_inner())
}

#[derive(Clone, Copy)]
enum Outage {
    Refused,
    Silent,
}

fn two_ticks_over_an_outage(outage: Outage, tag: &str) {
    let scene = Scene::new(tag);
    let stall = Arc::new(std::sync::Mutex::new(()));
    let guard = match outage {
        Outage::Refused => {
            scene.fake.set_degraded(Some("no route"));
            None
        }
        Outage::Silent => Some(stall.lock().expect("lock")),
    };
    let tick = || {
        let mut fleet = scene.fleet("mac", RunBy::Tick);
        if guard.is_some() {
            fleet.deadline = Duration::from_millis(50);
            fleet.stall = Arc::clone(&stall);
        }
        fleet
    };
    let mut notices = Vec::new();
    for _ in 0..2 {
        let fleet = tick();
        assert!(!fleet.alive(), "the watch resumes nothing");
        let (outcome, made) = tick_drive(&fleet);
        assert_eq!(outcome, CliOutcome::Blocked);
        assert!(made.is_empty(), "{made:?}");
        notices.extend(said(&fleet));
    }
    assert_eq!(notices.len(), 2, "{notices:?}");
    assert!(notices[0].contains("shared primary unread"), "{notices:?}");
    assert_eq!(notices[1], "next: greenlift programme holders");
    assert_eq!(scene.events(), ["primary_unread"]);

    drop(guard);
    scene.fake.set_degraded(None);
    for _ in 0..2 {
        let fleet = scene.fleet("mac", RunBy::Tick);
        assert!(fleet.alive());
        fleet.note_outage();
    }
    assert_eq!(scene.events(), ["primary_unread", "primary_read"]);
}

#[test]
fn a_primary_that_is_down_is_said_and_recorded_once() {
    two_ticks_over_an_outage(Outage::Refused, "down");
}

#[test]
fn a_primary_that_never_answers_is_said_and_recorded_once() {
    two_ticks_over_an_outage(Outage::Silent, "silent");
}

#[test]
fn an_unread_primary_folds_nothing() {
    let scene = Scene::new("fold");
    let fleet = scene.fleet("mac", RunBy::Tick);
    let greenlift = Calls::default();
    scene.pass(&fleet, &greenlift, &[], |pass| {
        scene.fake.set_degraded(Some("gone"));
        pass.finish(&scene.dir).expect("finishes");
        assert_eq!(pass.pending.len(), 1, "the drained event waits");
        assert!(pass.events.events.is_empty());
    });
    assert!(fleet.is_down());
}

#[test]
fn running_sessions_are_renewed_and_a_lost_lease_is_said_once() {
    let scene = Scene::new("renew");
    scene.launched("t1", "mac", "s1");
    scene
        .fake
        .claim_ticket(&scene.request("t3", "other"))
        .expect("claim");
    let launches: Vec<_> = [("t1", "s1"), ("t2", "s2"), ("t3", "s3")]
        .iter()
        .map(|(ticket, session)| json!({"ticket": ticket, "session": session, "state": "running"}))
        .collect();
    let greenlift = Calls {
        launches: json!(launches).to_string(),
        ..Calls::default()
    };
    let hold = |id: &str| scene.row(id).and_then(|row| row.hold).expect("held");
    let before = hold("t1").expires_at;
    scene.fake.advance(60);
    let tick = || {
        let fleet = scene.fleet("mac", RunBy::Tick);
        scene.pass(&fleet, &greenlift, &["t1", "t2", "t3"], |pass| {
            pass.read_launches().expect("reads");
        });
        said(&fleet)
    };

    assert_eq!(
        tick(),
        [
            "greenlift: lease lost p t3: held by other; two sessions may be on it",
            "next: greenlift programme holders",
        ]
    );
    assert!(hold("t1").expires_at > before, "renewed");
    assert_eq!(hold("t2").holder, Principal::operator("s2"));
    let record = scene
        .row("t2")
        .and_then(|row| row.written)
        .expect("written");
    assert_eq!(record.record.node, "mac");
    assert_eq!(record.record.session.as_deref(), Some("s2"));
    assert!(tick().is_empty(), "once per ticket and holder");

    // The claimed session ends and its hold lapses: the peer leaves it.
    scene.fake.advance(LAPSE_SECS);
    let peer = scene.fleet("homelab", RunBy::Tick);
    let frontier = Calls {
        frontier: json!([{"id": "t2"}]).to_string(),
        ..Calls::default()
    };
    scene.pass(&peer, &frontier, &["t2"], |pass| {
        pass.join_elsewhere();
        pass.read_frontier().expect("reads");
        pass.drop_barred();
        assert!(pass.ready.is_empty(), "{:?}", pass.ready);
    });
    assert_eq!(
        said(&peer),
        [
            "greenlift: p t2 is on mac",
            "next: on mac, greenlift programme drive p",
        ]
    );
}

#[test]
fn another_nodes_ticket_makes_no_stranded_and_no_drained_event() {
    let scene = Scene::new("elsewhere");
    let made = || {
        let fleet = scene.fleet("mac", RunBy::Tick);
        scene.pass(&fleet, &Calls::default(), &["t1"], |pass| {
            pass.parked = vec![RefHead {
                ticket: "t1".into(),
                tip: "abc".into(),
                committed_unix: 1,
                merged: false,
            }];
            pass.join_elsewhere();
            pass.read_stranded();
            pass.add_drained();
            pass.pending
                .iter()
                .map(|event| event.kind)
                .collect::<Vec<EventKind>>()
        })
    };
    assert!(!made().is_empty(), "a free ticket makes its events");
    scene.launched("t1", "homelab", "peer");
    let made = made();
    assert!(made.is_empty(), "{made:?}");
}

#[test]
fn a_dry_run_writes_no_beat_row_marker_or_event() {
    let scene = Scene::new("dry");
    let dry = || {
        let mut fleet = scene.fleet("mac", RunBy::Tick);
        fleet.setup.dry_run = true;
        fleet
    };
    let fleet = dry();
    assert!(fleet.alive());
    let greenlift = Calls {
        launches: json!([{"ticket": "t1", "session": "s1", "state": "running"}]).to_string(),
        ..Calls::default()
    };
    scene.pass(&fleet, &greenlift, &["t1"], |pass| {
        pass.read_launches().expect("reads");
    });
    assert_eq!(scene.row("t1"), None);
    let Shared::Shared(nodes) = scene.fake.fleet_nodes().expect("nodes") else {
        panic!("shared");
    };
    assert!(nodes.nodes.is_empty());

    scene.fake.set_degraded(Some("gone"));
    let fleet = dry();
    assert!(!fleet.alive());
    fleet.note_outage();
    assert!(scene.events().is_empty());
    assert!(!orchestrator::dir(&scene.dir)
        .join("primary_unread")
        .exists());
}

#[test]
fn a_cluster_beat_offers_the_free_seats_less_its_own_starts() {
    let scene = Scene::new("beat");
    let mut fleet = scene.fleet("homelab", RunBy::Tick);
    fleet.setup.host = HostKind::Cluster;
    fleet.setup.repos = vec!["alpha".into()];
    fleet.setup.seats = Box::new(|| 3);
    let beat = |fleet: &Fleet| {
        assert!(fleet.alive());
        let Shared::Shared(nodes) = scene.fake.fleet_nodes().expect("nodes") else {
            panic!("shared");
        };
        nodes.nodes[0].beat.clone()
    };
    assert_eq!(beat(&fleet).free_seats, 3);
    fleet.note_cluster_start();
    assert_eq!(beat(&fleet).free_seats, 2);
    assert_eq!(beat(&fleet).repos, ["alpha"]);
    fleet.note_under_floor();
    assert_eq!(beat(&fleet).free_seats, 0);
}
