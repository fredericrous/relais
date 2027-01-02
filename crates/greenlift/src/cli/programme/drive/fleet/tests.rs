//! The fleet on a `FakeState`: what an unread primary stops, what the rows of
//! other nodes keep this one from, and the renewal of running sessions.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use greenlift::shared_state::fake::FakeState;
use greenlift::shared_state::tick::{HostKind, RowChange, TicketRef};
use greenlift::shared_state::{
    FleetRecord, FleetRow, Launched, LocalState, Principal, RowState, Shared, SharedState,
    SharedStateError, TicketAnswer, TicketRequest,
};
#[cfg(unix)]
use greenlift_core::procs::{signal_errno, SignalError, SignalKind};
use greenlift_core::test_support::{short_temp_dir, TempDir};
use greenlift_policy::policy::ClusterLauncher;
use greenlift_programme::programme::bumps::{Bumps, TicketRef as BumpRef};
use greenlift_programme::programme::claim::{ClaimKey, Contest, ProgrammeState, Store, LOCK_WAIT};
use greenlift_programme::programme::drive::{self, EventKind};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::load::RefHead;
use greenlift_programme::programme::main_ci::{CacheWrites, Verdict};
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::parse::parse_ticket;
use serde_json::json;

use super::super::super::hold::{
    give_back_shared, hand_over_core, no_state_warning, release_claim, take_ticket,
    taken_over_line, ClaimSite, Moved,
};
use super::super::super::launch::unspawned_change;
use super::super::super::{now_unix, CliOutcome, Fetch, Format};
use super::super::read::tests::Answered;
use super::super::tests::open_places;
use super::super::tick::{drive_under, drive_with};
use super::super::{
    main_red, queue, DriveArgs, Dues, Greenlift, Pass, PassBudget, PassCluster, PassDisk, Ran,
    Ranks, Report, TicketPlace,
};
use super::{Fleet, RunBy, Setup};
use crate::cli::ctx::StartSwitch;
use greenlift::shared_state::node::NodeError;
use greenlift::shared_state::switch::{FleetSwitch, Mirror};
use greenlift_programme::programme::load::ProgrammeError;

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
    /// The exit code and stderr of `release`; `None` is a silent success.
    release: Option<(i32, String)>,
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
        let (code, stderr) = match (args.get(1).map(String::as_str), &self.release) {
            (Some("release"), Some(answer)) => answer.clone(),
            _ => (0, String::new()),
        };
        Ok(Ran {
            code,
            stdout,
            stderr,
        })
    }
}

struct NoCi;

impl main_red::MainCi for NoCi {
    fn verdict(&self, _: &Gate, _: &Path, _: CacheWrites) -> Verdict {
        panic!("no map is read")
    }

    fn existing_repair(
        &self,
        _: &Gate,
        _: &Path,
        _: &str,
        _: &[String],
    ) -> Result<Option<String>, main_red::RepairLookUpError> {
        panic!("no map is read")
    }

    fn repo_key(&self, _: &Gate, _: &Path) -> Result<String, ProgrammeError> {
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

    /// A repository with one commit and no `prog/` branch, made once.
    fn checkout(&self) -> PathBuf {
        let repo = self.dir.join("checkout");
        if !repo.exists() {
            std::fs::create_dir_all(&repo).expect("checkout");
            for args in [
                &["init", "-q", "-b", "main"][..],
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.com",
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.hooksPath=/dev/null",
                    "commit",
                    "-q",
                    "--allow-empty",
                    "-m",
                    "init",
                ][..],
            ] {
                let out = greenlift_core::git::git_command(&repo)
                    .args(args)
                    .output()
                    .expect("git runs");
                assert!(out.status.success(), "git {args:?}");
            }
        }
        repo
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
            held_on: Default::default(),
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
            api: Default::default(),
            fleet,
            fleet_rows: rows,
            report: &mut report,
        };
        pass.disk.repo_dir = self.checkout();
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
    assert_eq!(
        notices[1],
        "next: check the primary, then greenlift programme holders"
    );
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

/// The switch reads the same primary as the fleet, and answers unread before
/// any beat.
#[test]
fn a_hand_drive_under_an_unread_primary_is_blocked_and_said() {
    let scene = Scene::new("hand");
    scene.fake.set_degraded(Some("no route"));
    let fleet = scene.fleet("mac", RunBy::Hand);
    let switch = StartSwitch::over(
        FleetSwitch::new(Arc::new(scene.fake.clone()), Some("mac".to_string())),
        &scene.dir,
        Mirror::Write,
    );
    let greenlift = Calls::default();
    let dir = PathBuf::from("docs/programmes/p");
    let outcome = drive_under(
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
        &fleet,
        &switch,
    )
    .expect("the drive ends");
    assert_eq!(outcome, CliOutcome::Blocked);
    let notices = said(&fleet);
    assert!(notices[0].contains("shared primary unread"), "{notices:?}");
    assert_eq!(
        notices[1],
        "next: check the primary, then greenlift programme holders"
    );
    assert_eq!(scene.events(), ["primary_unread"]);
}

/// Under a task grant the row's holder is the task, and is this pass's own.
#[test]
fn a_task_hold_reads_as_this_passs_own() {
    let fake = FakeState::new();
    fake.set_task_scope(Some("scope-1"));
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    assert_eq!(mac.claim("t1", "driver").code, 0);
    assert_eq!(mac.launch("t1", "driver", false).code, 0);
    let hold = mac.scene.row("t1").expect("a row").hold.expect("held");
    assert_eq!(hold.holder, Principal::task("scope-1"));
    let fleet = mac.fleet();
    mac.scene.pass(&fleet, &mac, &["t1"], |pass| {
        pass.read_launches().expect("reads");
        assert!(pass.holds_row("t1", "mac-t1"));
    });
}

/// The session ends between the listing and the renewal: the renewal takes
/// the hold again, and the next pass gives it back with no claim file left.
#[test]
fn a_session_that_ended_before_its_renewal_is_released() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    mac.scene.launched("t1", "mac", "s1");
    release_claim(&mac.site(), "t1", "s1", RowChange::Keep, now_unix());
    let listed = Calls {
        launches: json!([{"ticket": "t1", "session": "s1", "state": "running"}]).to_string(),
        ..Calls::default()
    };
    let fleet = mac.fleet();
    mac.scene.pass(&fleet, &listed, &["t1"], |pass| {
        pass.read_launches().expect("reads");
    });
    assert!(mac.scene.row("t1").expect("a row").hold.is_some());

    mac.sessions
        .borrow_mut()
        .push(("t1".to_string(), "s1".to_string(), true));
    let fleet = mac.fleet();
    mac.scene.pass(&fleet, &mac, &["t1"], |pass| {
        pass.join_elsewhere();
        pass.read_launches().expect("reads");
        assert!(!pass.running.contains("t1"), "no longer held");
    });
    assert_eq!(mac.scene.row("t1").expect("a row").hold, None);
}

/// The session ended while its hold lapsed, with no claim file left: the
/// pass still gives the hold back, or a peer would take the ticket over and
/// redo its work.
#[test]
fn an_ended_session_whose_hold_lapsed_without_a_claim_file_is_released() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    mac.scene.launched("t1", "mac", "s1");
    release_claim(&mac.site(), "t1", "s1", RowChange::Keep, now_unix());
    let listed = Calls {
        launches: json!([{"ticket": "t1", "session": "s1", "state": "running"}]).to_string(),
        ..Calls::default()
    };
    let fleet = mac.fleet();
    mac.scene.pass(&fleet, &listed, &["t1"], |pass| {
        pass.read_launches().expect("reads");
    });
    assert!(
        mac.scene.row("t1").expect("a row").hold.is_some(),
        "renewed"
    );
    fake.advance(LAPSE_SECS);

    mac.sessions
        .borrow_mut()
        .push(("t1".to_string(), "s1".to_string(), true));
    let fleet = mac.fleet();
    mac.scene.pass(&fleet, &mac, &["t1"], |pass| {
        pass.read_launches().expect("reads");
        assert!(!pass.running.contains("t1"), "no longer held");
    });
    assert_eq!(mac.scene.row("t1").expect("a row").hold, None);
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
            "greenlift: lease lost p t3: the row names other; two sessions may be on it",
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

    // The claimed session ends and its tick lease lapses: the peer may take
    // the ticket over (ADR-0122, jade-grouse).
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
        assert_eq!(pass.ready, ["t2"]);
    });
    assert!(said(&peer).is_empty(), "{:?}", said(&peer));
}

/// One tick on `mac` that finds its session `s1` running on `t1`, with
/// `between` run after the rows are read and before the renewal.
fn renewing_tick(scene: &Scene, between: impl FnOnce()) -> Vec<String> {
    renewing_pass(scene, RunBy::Tick, between)
}

/// [`renewing_tick`] run by `by`.
fn renewing_pass(scene: &Scene, by: RunBy, between: impl FnOnce()) -> Vec<String> {
    let greenlift = Calls {
        launches: json!([{"ticket": "t1", "session": "s1", "state": "running"}]).to_string(),
        ..Calls::default()
    };
    let fleet = scene.fleet("mac", by);
    scene.pass(&fleet, &greenlift, &["t1"], |pass| {
        between();
        pass.read_launches().expect("reads");
    });
    said(&fleet)
}

const LOST_TO_PEER: &str =
    "greenlift: lease lost p t1: the row names peer; two sessions may be on it";
const NEXT_ON_HOMELAB: &str = "next: on homelab, greenlift programme drive p";
const NEXT_HOLDERS: &str = "next: greenlift programme holders";

/// What the pass's stderr does with a line.
#[derive(Clone, Copy)]
enum Stderr {
    Read,
    Gone,
}

/// A notice whose write failed is not marked: the next pass says it again.
#[test]
fn a_lost_lease_or_refused_report_that_stderr_dropped_is_said_again() {
    let scene = Scene::new("unheard");
    scene.launched("t1", "homelab", "peer");
    let greenlift = Calls {
        launches: json!([{"ticket": "t1", "session": "s1", "state": "running"}]).to_string(),
        ..Calls::default()
    };
    let tick = |stderr: Stderr| {
        let fleet = scene.fleet("mac", RunBy::Tick);
        fleet.stderr_lost.set(matches!(stderr, Stderr::Gone));
        scene.pass(&fleet, &greenlift, &["t1"], |pass| {
            pass.read_launches().expect("reads");
        });
        said(&fleet)
    };
    let marker = scene.dir.join("own").join("lease-lost-t1");

    assert_eq!(
        tick(Stderr::Gone),
        [LOST_TO_PEER, NEXT_ON_HOMELAB],
        "both tried"
    );
    assert!(!marker.exists());
    assert_eq!(tick(Stderr::Read), [LOST_TO_PEER, NEXT_ON_HOMELAB]);
    assert!(marker.exists());
    assert!(tick(Stderr::Read).is_empty());

    let refuse = |stderr: Stderr| {
        let fleet = scene.fleet("mac", RunBy::Tick);
        fleet.stderr_lost.set(matches!(stderr, Stderr::Gone));
        scene.pass(&fleet, &Calls::default(), &["t1"], |pass| {
            pass.say_refused("t1", "s1", Some("homelab"));
        });
        said(&fleet).len()
    };
    let marker = scene.dir.join("own").join("refused-s1");

    assert_eq!(refuse(Stderr::Gone), 1);
    assert!(!marker.exists());
    assert_eq!(refuse(Stderr::Read), 1);
    assert!(marker.exists());
    assert_eq!(refuse(Stderr::Read), 0);
}

/// Held or not, the session is on that node alone, and `holders` may list
/// nothing for it.
#[test]
fn a_lease_lost_to_another_nodes_session_names_that_node() {
    for held in [true, false] {
        let scene = Scene::new("lost-node");
        scene.launched("t1", "homelab", "peer");
        if !held {
            scene
                .fake
                .release_tickets(&Principal::operator("peer"))
                .expect("release");
        }
        assert_eq!(scene.row("t1").expect("a row").hold.is_some(), held);
        assert_eq!(
            renewing_tick(&scene, || {}),
            [LOST_TO_PEER, NEXT_ON_HOMELAB],
            "held: {held}"
        );
        assert!(renewing_tick(&scene, || {}).is_empty(), "held: {held}");
    }
}

/// A process of this node, recorded as session `s1`'s launch of `t1`.
#[cfg(unix)]
struct OwnProcess {
    child: std::process::Child,
}

#[cfg(unix)]
impl OwnProcess {
    fn record(scene: &Scene) -> Self {
        let child = std::process::Command::new("sleep")
            .arg("60")
            .stdin(std::process::Stdio::null())
            .spawn()
            .expect("sleep");
        let pid = child.id();
        let record = greenlift_programme::programme::launch::record::LaunchRecord {
            version: 1,
            repo: "alpha".into(),
            repo_key: "path-key".into(),
            slug: "p".into(),
            ticket: "t1".into(),
            session: "s1".into(),
            driver: "d".into(),
            pid: Some(pid),
            started: greenlift_core::procs::start_time(pid),
            launcher_pid: None,
            launched_at: now_unix(),
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: true,
        };
        let launches = greenlift_programme::programme::launch::record::launches_dir(&scene.dir);
        greenlift_programme::programme::launch::record::write(&launches, &record).expect("record");
        Self { child }
    }

    /// Whether SIGTERM ended it, waiting up to 5 s.
    fn terminated(&mut self) -> bool {
        use std::os::unix::process::ExitStatusExt;
        for _ in 0..50 {
            if let Some(status) = self.child.try_wait().expect("wait") {
                return status.signal() == Some(15);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    }
}

#[cfg(unix)]
impl Drop for OwnProcess {
    fn drop(&mut self) {
        let _ = self.child.kill(); // it may have ended already: SIGTERM is the test
        let _ = self.child.wait(); // reaped so that no zombie outlives the test
    }
}

/// [`renewing_tick`] on a fleet whose processes have `terminal`.
#[cfg(unix)]
fn fencing_tick(scene: &Scene, terminal: fn(u32) -> Option<bool>) -> Vec<String> {
    let greenlift = Calls {
        launches: json!([{"ticket": "t1", "session": "s1", "state": "running"}]).to_string(),
        ..Calls::default()
    };
    let mut fleet = scene.fleet("mac", RunBy::Tick);
    fleet.terminal = terminal;
    scene.pass(&fleet, &greenlift, &["t1"], |pass| {
        pass.read_launches().expect("reads");
    });
    said(&fleet)
}

#[cfg(unix)]
#[test]
fn a_lost_session_with_a_live_process_is_stopped_once_and_its_report_refused() {
    let scene = Scene::new("fence");
    let mut launched = OwnProcess::record(&scene);
    let pid = launched.child.id();
    scene.launched("t1", "homelab", "peer");
    assert_eq!(
        fencing_tick(&scene, |_| Some(false)),
        [
            format!("greenlift: lease lost p t1: stopped s1 (pid {pid}); homelab holds the ticket"),
            NEXT_ON_HOMELAB.to_string(),
        ]
    );
    assert!(launched.terminated(), "SIGTERM");
    let marker = scene.dir.join("own").join("fenced-s1");
    let text = std::fs::read_to_string(&marker).expect("marker");
    assert_eq!(
        text.lines().next(),
        Some("t1"),
        "the marker names the ticket"
    );
    assert!(fencing_tick(&scene, |_| Some(false)).is_empty(), "once");

    let fleet = scene.fleet("mac", RunBy::Tick);
    scene.pass(&fleet, &Calls::default(), &["t1"], |pass| {
        assert_eq!(
            pass.refused_report("t1", "s1"),
            Some(Some("homelab".to_string()))
        );
        assert_eq!(
            pass.refused_report("t1", "peer"),
            None,
            "the holder's own report"
        );
        pass.say_refused("t1", "s1", Some("homelab"));
    });
    assert_eq!(
        said(&fleet),
        ["greenlift: report of s1 refused: t1 is on homelab; this checkout holds no local branch for it, so nothing is left unpushed here"]
    );
}

#[cfg(unix)]
#[test]
fn a_lost_session_with_a_terminal_is_warned_once_and_left_running() {
    let scene = Scene::new("fence-tty");
    let mut launched = OwnProcess::record(&scene);
    scene.launched("t1", "homelab", "peer");
    for terminal in [(|_| Some(true)) as fn(u32) -> Option<bool>, |_| None] {
        let scene_said = fencing_tick(&scene, terminal);
        // The once-per-holder mark goes, so the next terminal is said too.
        std::fs::remove_file(scene.dir.join("own").join("lease-lost-t1")).expect("the mark");
        assert_eq!(
            scene_said,
            [
                "greenlift: lease lost p t1: s1 has or may have a terminal; it was not stopped",
                "next: end that session; homelab holds the ticket",
            ]
        );
    }
    assert!(
        launched.child.try_wait().expect("wait").is_none(),
        "still running"
    );
    assert!(!scene.dir.join("own").join("fenced-s1").exists());
}

#[cfg(unix)]
thread_local! {
    /// The calls of [`failing_stop`] on this test's thread.
    static STOPS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// A `stop` that signals nothing and fails with the OS error `ERRNO`.
#[cfg(unix)]
fn failing_stop<const ERRNO: i32>(pid: u32) -> Result<(), SignalError> {
    STOPS.set(STOPS.get() + 1);
    Err(SignalError::new(
        pid,
        SignalKind::Terminate,
        std::io::Error::from_raw_os_error(ERRNO),
    ))
}

#[cfg(unix)]
#[test]
fn a_signal_that_fails_is_worded_by_its_cause() {
    type Stop = fn(u32) -> Result<(), SignalError>;
    let causes: [(&str, Stop); 3] = [
        ("esrch", failing_stop::<{ signal_errno::GONE }>),
        ("eperm", failing_stop::<{ signal_errno::NOT_OURS }>),
        ("einval", failing_stop::<{ signal_errno::REFUSED }>),
    ];
    let mut lines = Vec::new();
    let mut pids = Vec::new();
    let mut marked_and_stops = Vec::new();
    for (cause, stop) in causes {
        let scene = Scene::new(cause);
        let launched = OwnProcess::record(&scene);
        pids.push(launched.child.id());
        scene.launched("t1", "homelab", "peer");
        STOPS.set(0);
        let marker = scene.dir.join("own").join("fenced-s1");
        let pass = || {
            let greenlift = Calls {
                launches: json!([{"ticket": "t1", "session": "s1", "state": "running"}])
                    .to_string(),
                ..Calls::default()
            };
            let mut fleet = scene.fleet("mac", RunBy::Tick);
            fleet.terminal = |_| Some(false);
            fleet.stop = stop;
            scene.pass(&fleet, &greenlift, &["t1"], |pass| {
                pass.read_launches().expect("reads");
            });
            (said(&fleet), STOPS.get())
        };
        let (first, stops_after_first) = pass();
        let (second, stops_after_second) = pass();
        lines.push([first, second]);
        marked_and_stops.push((marker.exists(), stops_after_first, stops_after_second));
    }
    let [gone, not_ours, refused] = [pids[0], pids[1], pids[2]];
    let invalid = std::io::Error::from_raw_os_error(signal_errno::REFUSED);
    assert_eq!(
        lines,
        [
            [
                vec![
                    format!("greenlift: lease lost p t1: s1 (pid {gone}) had already ended"),
                    NEXT_ON_HOMELAB.to_string(),
                ],
                Vec::new(),
            ],
            [
                vec![
                    format!("greenlift: lease lost p t1: s1 was not stopped; permission denied for pid {not_ours}"),
                    format!("next: check ps -ww -o user,command -p {not_ours}; if it is s1, end it; homelab holds the ticket"),
                ],
                Vec::new(),
            ],
            [
                vec![
                    format!("greenlift: lease lost p t1: could not stop s1 (pid {refused}): terminate could not be delivered to pid {refused}: {invalid}"),
                    "next: end that session; homelab holds the ticket".to_string(),
                ],
                Vec::new(),
            ],
        ]
    );
    assert_eq!(
        marked_and_stops,
        [(true, 1, 1), (true, 1, 1), (false, 1, 2)]
    );
}

#[cfg(unix)]
#[test]
fn a_denied_signal_with_no_node_known_names_the_holders_command() {
    let scene = Scene::new("eperm-no-node");
    let launched = OwnProcess::record(&scene);
    let pid = launched.child.id();
    let mut fleet = scene.fleet("mac", RunBy::Tick);
    fleet.terminal = |_| Some(false);
    fleet.stop = failing_stop::<{ signal_errno::NOT_OURS }>;
    scene.pass(&fleet, &Calls::default(), &["t1"], |pass| {
        pass.fence("t1", "s1", None);
    });
    assert_eq!(
        said(&fleet),
        [
            format!("greenlift: lease lost p t1: s1 was not stopped; permission denied for pid {pid}"),
            format!("next: check ps -ww -o user,command -p {pid}; if it is s1, end it; greenlift programme holders names the holder"),
        ]
    );
}

#[cfg(unix)]
#[test]
fn an_unwritable_fence_marker_sends_no_signal() {
    let scene = Scene::new("fence-ro");
    let launched = OwnProcess::record(&scene);
    scene.launched("t1", "homelab", "peer");
    // The pass's own directory is a file: no marker can be written in it.
    std::fs::write(scene.dir.join("own"), "").expect("file");
    let said = fencing_tick(&scene, |_| Some(false));
    assert!(
        said[0].starts_with(
            "greenlift: lease lost p t1: s1 was not stopped; its fence marker could not be written: "
        ),
        "{said:?}"
    );
    let mut launched = launched;
    assert!(
        launched.child.try_wait().expect("wait").is_none(),
        "no signal"
    );
}

#[test]
fn a_dry_run_names_the_lease_it_would_take_over() {
    let scene = Scene::new("would-take");
    scene.launched("t1", "homelab", "peer");
    scene.fake.advance(LAPSE_SECS);
    let mut fleet = scene.fleet("mac", RunBy::Tick);
    fleet.setup.dry_run = true;
    scene.pass(&fleet, &Calls::default(), &["t1"], |pass| {
        pass.say_would_start_parked("t1")
    });
    assert_eq!(
        said(&fleet),
        ["greenlift: would take over p t1 from homelab"]
    );
}

#[test]
fn a_node_the_rows_did_not_name_yet_is_said_by_the_next_tick() {
    let scene = Scene::new("lost-late");
    assert_eq!(
        renewing_tick(&scene, || scene.launched("t1", "homelab", "peer")),
        [LOST_TO_PEER, NEXT_HOLDERS]
    );
    assert_eq!(
        renewing_tick(&scene, || {}),
        [LOST_TO_PEER, NEXT_ON_HOMELAB]
    );
    assert!(renewing_tick(&scene, || {}).is_empty());
}

#[test]
fn a_hand_drive_says_once_the_lost_lease_the_tick_said() {
    let scene = Scene::new("lost-hand");
    scene.launched("t1", "homelab", "peer");
    let lost = [LOST_TO_PEER, NEXT_ON_HOMELAB];
    assert_eq!(renewing_tick(&scene, || {}), lost);
    assert_eq!(renewing_pass(&scene, RunBy::Hand, || {}), lost);
    assert!(renewing_pass(&scene, RunBy::Hand, || {}).is_empty());
    assert!(renewing_tick(&scene, || {}).is_empty());
}

#[test]
fn a_tick_does_not_repeat_the_lost_lease_a_hand_drive_said() {
    let scene = Scene::new("lost-hand-first");
    scene.launched("t1", "homelab", "peer");
    assert_eq!(
        renewing_pass(&scene, RunBy::Hand, || {}),
        [LOST_TO_PEER, NEXT_ON_HOMELAB]
    );
    assert!(renewing_tick(&scene, || {}).is_empty());
}

#[test]
fn a_renewed_lease_drops_both_lease_lost_markers() {
    let scene = Scene::new("lost-renewed");
    scene.launched("t1", "homelab", "peer");
    assert_eq!(renewing_pass(&scene, RunBy::Hand, || {}).len(), 2);
    let markers =
        ["lease-lost-t1", "lease-lost-t1.hand"].map(|name| scene.dir.join("own").join(name));
    assert!(markers.iter().all(|marker| marker.exists()));
    scene
        .fake
        .release_tickets(&Principal::operator("peer"))
        .expect("release");
    scene.launched("t1", "mac", "s1");
    assert!(renewing_pass(&scene, RunBy::Hand, || {}).is_empty());
    assert!(!markers.iter().any(|marker| marker.exists()));
}

/// The rows read name `peer` of `homelab`; the lease is lost to a later
/// session, whose node they do not know.
#[test]
fn a_stale_row_names_no_node_for_the_new_holder() {
    let scene = Scene::new("lost-stale");
    scene.launched("t1", "homelab", "peer");
    let retaken = || {
        scene
            .fake
            .release_tickets(&Principal::operator("peer"))
            .expect("release");
        scene.launched("t1", "third", "later");
    };
    assert_eq!(
        renewing_tick(&scene, retaken),
        [
            "greenlift: lease lost p t1: the row names later; two sessions may be on it",
            NEXT_HOLDERS,
        ]
    );
}

/// A task's scope may equal the id of the session the stale row names.
#[test]
fn a_stale_row_names_no_node_for_a_task_of_the_same_id() {
    let scene = Scene::new("lost-task");
    scene.launched("t1", "homelab", "peer");
    let retaken = || {
        scene
            .fake
            .release_tickets(&Principal::operator("peer"))
            .expect("release");
        let request = TicketRequest {
            holder: Principal::task("peer"),
            ..scene.request("t1", "peer")
        };
        let TicketAnswer::Granted(lease) = scene.fake.claim_ticket(&request).expect("claim") else {
            panic!("granted");
        };
        let mut record = scene
            .row("t1")
            .and_then(|row| row.written)
            .expect("written")
            .record;
        record.node = "mac".into();
        record.session = Some("theirs".into());
        scene.fake.write_fleet_row(&lease, &record).expect("write");
    };
    assert_eq!(
        renewing_tick(&scene, retaken),
        [
            "greenlift: lease lost p t1: the row names task:peer; two sessions may be on it",
            NEXT_HOLDERS,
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

/// What one pass of `mac` makes of `t1`, parked on its pushed branch: whether
/// it is ready, resumed ahead of new work, and how many events it makes.
fn parked_t1(scene: &Scene, merged: bool, set: impl FnOnce(&mut Pass<'_>)) -> (bool, bool, usize) {
    let fleet = scene.fleet("mac", RunBy::Tick);
    let calls = Calls {
        frontier: "[]".to_string(),
        ..Calls::default()
    };
    scene.pass(&fleet, &calls, &["t1"], |pass| {
        pass.parked = vec![RefHead {
            ticket: "t1".into(),
            tip: "abc".into(),
            committed_unix: 1,
            merged,
        }];
        set(pass);
        pass.join_elsewhere();
        pass.read_stranded();
        pass.read_frontier().expect("reads");
        (
            pass.ready == ["t1"],
            pass.ranks.resumed.contains("t1"),
            pass.pending.len(),
        )
    })
}

const TAKEN_OVER: (bool, bool, usize) = (true, true, 0);

/// A ticket with a pushed branch is never on the frontier: the takeover
/// starts it from the parked head, with no event.
#[test]
fn a_lapsed_ticket_with_a_pushed_branch_is_taken_over() {
    let scene = Scene::new("lapsed-branch");
    scene.launched("t1", "homelab", "peer");
    let live = parked_t1(&scene, false, |_| ());
    assert_eq!(live, (false, false, 0), "a live lease is kept");
    scene.fake.advance(LAPSE_SECS);
    assert_eq!(parked_t1(&scene, false, |_| ()), TAKEN_OVER);
}

#[test]
fn a_lapsed_ticket_with_a_pushed_branch_is_left_when_it_may_not_start() {
    let scene = Scene::new("lapsed-kept");
    scene.launched("t1", "homelab", "peer");
    scene.fake.advance(LAPSE_SECS);
    let judged = (false, false, 1);
    assert_eq!(parked_t1(&scene, true, |_| ()), judged, "merged work");
    let blocked = parked_t1(&scene, false, |pass| {
        pass.fleet_rows.kept_back.insert("t1".into());
    });
    assert_eq!(blocked, judged, "blocked, waiting or held");
    let later = parked_t1(&scene, false, |pass| {
        let text = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\ndue = \"2027-01-02\"\n+++\n# T\n\n## Question\n\nq\n";
        let ticket = parse_ticket("t1", text).0.expect("a ticket");
        let today = chrono::NaiveDate::from_ymd_opt(2027, 1, 1).expect("a day");
        pass.dues = Dues::of(&BTreeMap::from([("t1".to_string(), ticket)]), today);
    });
    assert_eq!(later, (false, false, 0), "due later");
    let judging = parked_t1(&scene, false, |pass| {
        pass.evented.insert("t1".into());
    });
    assert_eq!(judging, (false, false, 0), "an event run is on it");

    let released = Scene::new("lapsed-released");
    released.launched("t1", "homelab", "peer");
    let ticket = TicketRef {
        repo_key: "owner:alpha".into(),
        slug: "p".into(),
        id: "t1".into(),
    };
    greenlift::shared_state::tick::release(
        &released.fake,
        &ticket,
        "homelab",
        "peer",
        RowChange::Keep,
    )
    .expect("released");
    released.fake.advance(LAPSE_SECS);
    let ended = parked_t1(&released, false, |_| ());
    assert_eq!(ended, (false, false, 0), "its report is on the other node");

    let own = Scene::new("lapsed-own");
    own.launched("t1", "mac", "s1");
    own.fake.advance(LAPSE_SECS);
    assert_eq!(parked_t1(&own, false, |_| ()), judged, "this node's row");
}

/// `mac`, whose claim took `t1` over from `homelab`: the row names no session
/// and the driver holds the lease.
fn mac_took_over_t1() -> Node {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    mac.scene.launched("t1", "homelab", "peer");
    fake.advance(LAPSE_SECS);
    assert_eq!(mac.claim("t1", "driver").code, 0);
    mac
}

/// The node and session the row of `t1` names, and whether it has a hold.
fn named_on_t1(scene: &Scene) -> (String, Option<String>, bool) {
    let row = scene.row("t1").expect("a row");
    let record = row.written.expect("written").record;
    (record.node, record.session, row.hold.is_some())
}

#[test]
fn a_parked_branch_whose_start_never_ran_is_started_again() {
    // The launch failed after the claim cleared the old session.
    let claimed = mac_took_over_t1();
    release_claim(&claimed.site(), "t1", "driver", RowChange::Keep, now_unix());
    assert_eq!(
        named_on_t1(&claimed.scene),
        ("homelab".to_string(), None, false),
        "the row names the peer"
    );
    assert_eq!(parked_t1(&claimed.scene, false, |_| ()), TAKEN_OVER);

    // The spawn failed after the hand-over wrote the new session.
    let handed = mac_took_over_t1();
    let moved = hand_over_core(
        &handed.site(),
        "t1",
        "driver",
        "mac-t1",
        Launched::Tick,
        now_unix(),
    )
    .expect("answered");
    assert!(matches!(moved, Moved::Session));
    assert_eq!(named_on_t1(&handed.scene).1.as_deref(), Some("mac-t1"));
    release_claim(
        &handed.site(),
        "t1",
        "mac-t1",
        RowChange::ClearSession,
        now_unix(),
    );
    assert_eq!(
        named_on_t1(&handed.scene),
        ("mac".to_string(), None, false),
        "the row names this node"
    );
    assert_eq!(parked_t1(&handed.scene, false, |_| ()), TAKEN_OVER);

    let kept_back = parked_t1(&handed.scene, false, |pass| {
        pass.fleet_rows.kept_back.insert("t1".into());
    });
    assert!(!kept_back.0, "blocked, waiting or held");
}

#[test]
fn a_sessionless_row_with_a_live_hold_or_not_running_is_not_started() {
    let held = mac_took_over_t1();
    assert_eq!(
        named_on_t1(&held.scene),
        ("homelab".to_string(), None, true)
    );
    assert!(!parked_t1(&held.scene, false, |_| ()).0, "a live hold");

    let scene = Scene::new("never-ran-folded");
    let TicketAnswer::Granted(lease) = scene
        .fake
        .claim_ticket(&scene.request("t1", "driver"))
        .expect("claim")
    else {
        panic!("granted");
    };
    let record = FleetRecord {
        node: "homelab".into(),
        session: None,
        launched: Launched::Tick,
        state: RowState::Folded,
        report: None,
        attempts: 0,
        cluster_failed_on: None,
    };
    scene.fake.write_fleet_row(&lease, &record).expect("write");
    scene
        .fake
        .release_tickets(&Principal::operator("driver"))
        .expect("release");
    assert!(!parked_t1(&scene, false, |_| ()).0, "not running");
}

#[test]
fn a_dry_run_says_a_parked_start_never_ran() {
    let claimed = mac_took_over_t1();
    release_claim(&claimed.site(), "t1", "driver", RowChange::Keep, now_unix());
    let fleet = claimed.scene.fleet("mac", RunBy::Tick);
    let calls = Calls {
        frontier: "[]".to_string(),
        ..Calls::default()
    };
    claimed.scene.pass(&fleet, &calls, &["t1"], |pass| {
        pass.join_elsewhere();
        pass.ranks.resumed.insert("t1".into());
        pass.say_would_start_parked("t1")
    });
    let slug = claimed.scene.programme.slug.clone();
    let line = format!("would start {slug} t1 from its branch: its recorded start never ran");
    let said = fleet.said.borrow();
    assert!(said.iter().any(|one| one.ends_with(&line)), "{said:?}");
}

/// A whole pass over a repository: the map's own bars reach the takeover. The
/// pass reads which state the machine selects, and its claims, from the
/// process's own directories, so the pass runs in a child that has its own.
#[test]
fn a_pass_takes_over_the_free_pushed_ticket_and_leaves_the_blocked_one() {
    const CHILD: &str = "GREENLIFT_TEST_WHOLE_PASS";
    if std::env::var_os(CHILD).is_some() {
        return whole_pass_over_pushed_tickets();
    }
    let root = greenlift_core::test_support::short_temp_dir("whole-pass");
    let (config, state) = (root.join("config"), root.join("state"));
    std::fs::create_dir_all(&config).expect("config");
    std::fs::create_dir_all(&state).expect("state");
    std::fs::write(
        config.join("machine.toml"),
        "schema_version = 1\nshared_state = \"external\"\n",
    )
    .expect("machine.toml");
    let this = "a_pass_takes_over_the_free_pushed_ticket_and_leaves_the_blocked_one";
    let module = module_path!().split_once("::").expect("a crate path").1;
    let child = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", &format!("{module}::{this}"), "--nocapture"])
        .env(CHILD, "1")
        .env(greenlift_core::paths::CONFIG_DIR_ENV, &config)
        .env(greenlift_core::paths::STATE_DIR_ENV, &state)
        .output()
        .expect("the child runs");
    let stdout = String::from_utf8_lossy(&child.stdout);
    let stderr = String::from_utf8_lossy(&child.stderr);
    assert!(child.status.success(), "{stdout}{stderr}");
    assert!(stdout.contains("1 passed"), "{stdout}{stderr}");
}

fn whole_pass_over_pushed_tickets() {
    struct Green;
    impl main_red::MainCi for Green {
        fn verdict(&self, _: &Gate, _: &Path, _: CacheWrites) -> Verdict {
            Verdict::Green
        }
        fn existing_repair(
            &self,
            _: &Gate,
            _: &Path,
            _: &str,
            _: &[String],
        ) -> Result<Option<String>, main_red::RepairLookUpError> {
            Ok(None)
        }
        fn repo_key(&self, _: &Gate, _: &Path) -> Result<String, ProgrammeError> {
            Ok("alpha".into())
        }
    }
    let scene = Scene::new("pass-takes-over");
    let repo = scene.dir.join("alpha");
    let map = repo.join("docs/programmes/p");
    std::fs::create_dir_all(&map).expect("programme");
    std::fs::write(
        map.join("map.md"),
        "+++\nstatus = \"approved\"\napproved = \"2026-12-06\"\n+++\n## Destination\n\nx\n",
    )
    .expect("map");
    for (id, blocked_by) in [("t1", ""), ("t2", "\"t1\"")] {
        let text = format!(
            "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = [{blocked_by}]\n+++\n# T\n\n## Question\n\nq\n"
        );
        std::fs::write(map.join(format!("{id}.md")), text).expect("ticket");
    }
    let git = |args: &[&str]| {
        let out = greenlift_core::git::git_command(&repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "init"]);
    git(&["remote", "add", "origin", "git@h.invalid:owner/alpha.git"]);
    git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    // An empty commit is no work, and leaves a ticket out of flight.
    std::fs::write(repo.join("work"), "w").expect("work");
    git(&["add", "work"]);
    git(&["commit", "-q", "-m", "work"]);
    for id in ["t1", "t2"] {
        git(&[
            "update-ref",
            &format!("refs/remotes/origin/prog/p/{id}"),
            "HEAD",
        ]);
        scene.launched(id, "homelab", &format!("peer-{id}"));
    }
    git(&["reset", "-q", "--hard", "origin/main"]);
    scene.fake.advance(LAPSE_SECS);

    let mut fleet = scene.fleet("mac", RunBy::Tick);
    fleet.setup.dry_run = true;
    let outcome = drive_under(
        &DriveArgs {
            slug: Some("p"),
            root: None,
            dir: Some(&map),
            fetch: Fetch::LastFetch,
            dry_run: true,
            format: Format::Text,
        },
        &Node::new(&scene.fake, "mac", HostKind::Mac, &[]),
        (&greenlift_core::disk::StatvfsProbe, 0),
        &Green,
        &fleet,
        &StartSwitch::local(&scene.dir),
    )
    .expect("the drive ends");
    assert_eq!(outcome, CliOutcome::Accepted);
    assert_eq!(
        said(&fleet),
        ["greenlift: would take over p t1 from homelab"]
    );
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

/// One node that ticks: its own claim files and sessions, the primary of the
/// others. Its `claim`, `launch` and `release` run the real cores.
struct Node {
    scene: Scene,
    name: &'static str,
    kind: HostKind,
    shared: Arc<dyn SharedState>,
    /// Each launched session's ticket, id and whether it ended.
    sessions: RefCell<Vec<(String, String, bool)>>,
    /// Every cluster launch finds no launcher to spawn.
    unspawnable: bool,
    tickets: &'static [&'static str],
    /// The seats a cluster node's beat offers.
    seats: u32,
}

impl Node {
    fn new(
        fake: &FakeState,
        name: &'static str,
        kind: HostKind,
        tickets: &'static [&'static str],
    ) -> Self {
        let mut scene = Scene::new(&format!("node-{name}"));
        scene.fake = fake.clone();
        scene.programme.open = tickets
            .iter()
            .map(|id| (id.to_string(), id.to_string()))
            .collect();
        Self {
            shared: Arc::new(fake.clone()),
            scene,
            name,
            kind,
            sessions: RefCell::new(Vec::new()),
            unspawnable: false,
            tickets,
            seats: 1,
        }
    }

    fn fleet(&self) -> Fleet {
        let mut fleet = self.scene.fleet(self.name, RunBy::Tick);
        fleet.setup.host = self.kind;
        if self.kind == HostKind::Cluster {
            fleet.setup.repos = vec!["alpha".into()];
            let seats = self.seats;
            fleet.setup.seats = Box::new(move || seats);
        }
        fleet
    }

    fn site(&self) -> ClaimSite<'_> {
        ClaimSite {
            shared: &self.shared,
            store: &self.scene.store,
            state: &self.scene.programme,
            node: self.name,
        }
    }

    /// One pass of this node's map and its walk: what the fleet said.
    fn tick(&self) -> Vec<String> {
        self.tick_seeing(|_| ()).1
    }

    /// [`Self::tick`], and what `see` reads of the pass after the walk.
    fn tick_seeing<R>(&self, see: impl FnOnce(&Pass<'_>) -> R) -> (R, Vec<String>) {
        let fleet = self.fleet();
        assert!(fleet.alive());
        let (failures, seen) = self.walk(&fleet, self, see);
        assert!(failures.is_empty());
        (seen, said(&fleet))
    }

    /// One pass of this node's map and its walk, its commands answered by
    /// `greenlift`: the walk's failures, and what `see` reads of the pass.
    fn walk<R>(
        &self,
        fleet: &Fleet,
        greenlift: &dyn Greenlift,
        see: impl FnOnce(&Pass<'_>) -> R,
    ) -> (Vec<String>, R) {
        self.scene.pass(fleet, greenlift, self.tickets, |pass| {
            (self.prepare_and_start(pass), see(pass))
        })
    }

    /// Prepares `pass` and walks it: the walk's failures.
    fn prepare_and_start(&self, pass: &mut Pass<'_>) -> Vec<String> {
        pass.cluster = cluster_of(self.tickets);
        pass.disk.repo_dir = self.scene.dir.to_path_buf();
        pass.prepare(&self.scene.dir).expect("prepares");
        let switch = StartSwitch::local(&pass.state_dir);
        let walked = queue::start_in_order(&mut [pass], &[], &switch);
        walked
            .failures
            .into_iter()
            .flatten()
            .map(|failure| failure.to_string())
            .collect()
    }

    fn launched(&self) -> Vec<String> {
        let sessions = self.sessions.borrow();
        sessions.iter().map(|(id, ..)| id.clone()).collect()
    }

    /// Every session ends, unfolded: its claim and hold are given back.
    fn end_sessions(&self) {
        for (id, session, ended) in self.sessions.borrow_mut().iter_mut() {
            release_claim(&self.site(), id, session, RowChange::Keep, now_unix());
            *ended = true;
        }
    }

    fn claim(&self, id: &str, session: &str) -> Ran {
        let taken = take_ticket(&self.site(), id, session, Contest::Refuse, now_unix())
            .expect("answered")
            .expect("claim store");
        let refused = matches!(
            taken.taken,
            greenlift_programme::programme::claim::Taken::Refused { .. }
        );
        Ran {
            code: i32::from(refused),
            stdout: String::new(),
            stderr: taken.took_over.map_or_else(String::new, |from| {
                taken_over_line(&self.scene.programme.slug, id, &from)
            }),
        }
    }

    fn launch(&self, id: &str, driver: &str, in_cluster: bool) -> Ran {
        let session = format!("{}-{id}", self.name);
        let moved = hand_over_core(
            &self.site(),
            id,
            driver,
            &session,
            Launched::Tick,
            now_unix(),
        )
        .expect("answered");
        let ran = |code, stdout: String, stderr: String| Ran {
            code,
            stdout,
            stderr,
        };
        if !matches!(moved, Moved::Session) {
            return ran(10, String::new(), "held".into());
        }
        if in_cluster && self.unspawnable {
            let change = unspawned_change(true, false);
            release_claim(&self.site(), id, &session, change, now_unix());
            let why = format!("no launcher as session {session};");
            return ran(record::UNSTARTED_EXIT, String::new(), why);
        }
        let started = format!("started {session}");
        self.sessions
            .borrow_mut()
            .push((id.to_string(), session, false));
        ran(0, started, String::new())
    }

    fn launch_rows(&self) -> String {
        let rows: Vec<_> = self
            .sessions
            .borrow()
            .iter()
            .map(|(ticket, session, ended)| {
                let state = if *ended { "ended" } else { "running" };
                json!({"ticket": ticket, "session": session, "state": state})
            })
            .collect();
        json!(rows).to_string()
    }
}

impl Greenlift for Node {
    fn run(&self, args: &[String]) -> std::io::Result<Ran> {
        let after = |flag: &str| {
            let at = args.iter().position(|arg| arg == flag).expect("the flag");
            args[at + 1].as_str()
        };
        let answer = |stdout: String| Ran {
            code: 0,
            stdout,
            stderr: String::new(),
        };
        Ok(match args[1].as_str() {
            "launches" => answer(self.launch_rows()),
            "frontier" => {
                let rows: Vec<_> = self.tickets.iter().map(|id| json!({"id": id})).collect();
                answer(json!(rows).to_string())
            }
            "capacity" => answer(
                json!({
                    "free": 4, "demand": 0, "cushion": 0, "yielded_to": [],
                    "host": {"cap": 4, "sessions": 0, "headroom": 4, "free": 4},
                    "load_gate": "open", "load_shut": null, "cluster": {"free": 1},
                })
                .to_string(),
            ),
            "claim" => self.claim(&args[3], after("--session")),
            "launch" => self.launch(
                &args[3],
                after("--driver"),
                args.iter().any(|arg| arg == "--cluster"),
            ),
            // As the command does: the claim file goes, and a hold the
            // primary does not take back is one warning beside exit 0.
            "release" => {
                let session = after("--session");
                let now = now_unix();
                self.scene
                    .store
                    .lock(&self.scene.programme.key, LOCK_WAIT, now)
                    .and_then(|lock| lock.release(&args[3], session, now))
                    .expect("claim store");
                let warning = give_back_shared(
                    &self.site(),
                    &args[3],
                    session,
                    RowChange::Keep,
                    Duration::from_secs(5),
                );
                Ran {
                    stderr: warning.map_or_else(String::new, |warning| format!("{warning}\n")),
                    ..answer(String::new())
                }
            }
            _ => answer(String::new()),
        })
    }
}

fn cluster_of(tickets: &[&str]) -> PassCluster {
    let launcher = ClusterLauncher {
        launcher: PathBuf::from("/launch.sh"),
        resume: None,
        fork: "bot/alpha".to_string(),
    };
    PassCluster {
        launchers: BTreeMap::from([("alpha".to_string(), launcher)]),
        tickets: tickets
            .iter()
            .map(|id| (id.to_string(), TicketPlace::default()))
            .collect(),
        ..PassCluster::default()
    }
}

#[test]
fn the_mac_leaves_a_ticket_to_a_fresh_peer_and_each_is_launched_once() {
    let fake = FakeState::new();
    let both = &["t1", "t2"];
    let mac = Node::new(&fake, "mac", HostKind::Mac, both);
    let homelab = Node::new(&fake, "homelab", HostKind::Cluster, both);
    assert!(homelab.fleet().alive(), "the peer's beat offers one seat");

    let said_by_mac = mac.tick();
    assert_eq!(said_by_mac, ["greenlift: p left t1 to homelab"]);
    assert_eq!(mac.launched(), ["t2"]);
    homelab.tick();
    assert_eq!(homelab.launched(), ["t1"]);

    mac.end_sessions();
    homelab.end_sessions();
    mac.tick();
    homelab.tick();
    assert_eq!(mac.launched(), ["t2"]);
    assert_eq!(homelab.launched(), ["t1"]);
}

#[test]
fn a_takeover_says_the_node_and_session_it_took_the_ticket_from() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    mac.scene.launched("t1", "homelab", "peer");
    fake.advance(LAPSE_SECS);
    let said = mac.tick();
    assert_eq!(mac.launched(), ["t1"]);
    assert_eq!(
        said,
        ["greenlift: p t1 taken over from homelab (peer): its lease lapsed"]
    );
}

#[test]
fn a_real_pass_says_a_parked_start_never_ran() {
    let mac = mac_took_over_t1();
    release_claim(&mac.site(), "t1", "driver", RowChange::Keep, now_unix());
    let fleet = mac.fleet();
    assert!(fleet.alive());
    let failures = mac.scene.pass(&fleet, &mac, &["t1"], |pass| {
        pass.parked = vec![RefHead {
            ticket: "t1".into(),
            tip: "abc".into(),
            committed_unix: 1,
            merged: false,
        }];
        mac.prepare_and_start(pass)
    });
    assert_eq!(failures, Vec::<String>::new());
    assert_eq!(mac.launched(), ["t1"]);
    assert_eq!(
        said(&fleet),
        ["greenlift: p t1: its recorded start never ran, starting from its branch"]
    );
}

/// A node whose `claim` child reaches its wall after `reached` did to the
/// primary what the child got to.
struct LostClaim<'a> {
    node: &'a Node,
    reached: &'a dyn Fn(&str),
}

impl Greenlift for LostClaim<'_> {
    fn run(&self, args: &[String]) -> std::io::Result<Ran> {
        if args[1] != "claim" {
            return self.node.run(args);
        }
        (self.reached)(&args[3]);
        Err(std::io::ErrorKind::TimedOut.into())
    }
}

/// The Mac's walk over a lapsed ticket of `homelab`'s, its claim lost at the
/// wall: what the fleet said, and whether the primary was left unread.
fn lost_claim(mac: &Node, reached: &dyn Fn(&str)) -> (Vec<String>, bool) {
    let (said, down, _) = lost_claim_released(mac, reached);
    (said, down)
}

/// [`lost_claim`], and whether the pass is to release the claim.
fn lost_claim_released(mac: &Node, reached: &dyn Fn(&str)) -> (Vec<String>, bool, bool) {
    let (said, down, released, _) = lost_claim_failing(mac, reached);
    (said, down, released)
}

/// [`lost_claim_released`], and the claim's error.
fn lost_claim_failing(mac: &Node, reached: &dyn Fn(&str)) -> (Vec<String>, bool, bool, String) {
    mac.scene.launched("t1", "homelab", "peer");
    mac.scene.fake.advance(LAPSE_SECS);
    let fleet = mac.fleet();
    assert!(fleet.alive());
    let lost = LostClaim { node: mac, reached };
    let (failures, released) = mac.walk(&fleet, &lost, |pass| pass.unlaunched.contains("t1"));
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].contains("programme claim t1"), "{failures:?}");
    let failure = failures[0].clone();
    (said(&fleet), fleet.is_down(), released, failure)
}

#[test]
fn a_claim_granted_then_lost_says_the_takeover() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let (said, down) = lost_claim(&mac, &|id| {
        mac.claim(id, "pass");
    });
    assert_eq!(
        said,
        ["greenlift: p t1 taken over from homelab (peer): its lease lapsed"]
    );
    assert!(!down);
}

#[test]
fn a_claim_lost_before_its_grant_says_nothing() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let (said, _) = lost_claim(&mac, &|_| {});
    assert_eq!(said, Vec::<String>::new());
}

#[test]
fn a_peers_takeover_before_the_lost_claim_leaves_nothing_to_say() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let desk = Node::new(&fake, "desk", HostKind::Mac, &["t1"]);
    let read_at = std::cell::Cell::new(0);
    let (said, _) = lost_claim(&mac, &|id| {
        read_at.set(mac.scene.row(id).expect("a row").epoch);
        desk.claim(id, "desk-session");
        release_claim(
            &desk.site(),
            id,
            "desk-session",
            RowChange::Keep,
            now_unix(),
        );
        mac.claim(id, "pass");
    });
    let row = mac.scene.row("t1").expect("a row");
    assert_eq!(row.epoch, read_at.get() + 2);
    assert_eq!(
        row.hold.map(|hold| hold.holder),
        Some(Principal::operator("pass"))
    );
    assert_eq!(said, Vec::<String>::new());
}

#[test]
fn a_peers_live_takeover_is_not_said_as_this_nodes() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let desk = Node::new(&fake, "desk", HostKind::Mac, &["t1"]);
    let read_at = std::cell::Cell::new(0);
    let (said, _) = lost_claim(&mac, &|id| {
        read_at.set(mac.scene.row(id).expect("a row").epoch);
        desk.claim(id, "desk-session");
    });
    let row = mac.scene.row("t1").expect("a row");
    assert_eq!(row.epoch, read_at.get() + 1, "only the holder tells");
    assert_eq!(said, Vec::<String>::new());
}

/// The release the pass makes of a claim lost at its wall, when it finishes.
fn release_lost_claim(mac: &Node) {
    release_claim(&mac.site(), "t1", "pass", RowChange::Keep, now_unix());
}

/// A claim granted on a lapsed lease of `homelab`'s, killed before it cleared
/// the old session from the row.
fn grant_only(mac: &Node) -> impl Fn(&str) + '_ {
    move |id| {
        let request = mac.scene.request(id, "pass");
        let granted = mac.scene.fake.claim_ticket(&request).expect("claim");
        assert!(matches!(granted, TicketAnswer::Granted(_)));
    }
}

#[test]
fn a_claim_lost_before_the_clear_has_the_pass_finish_it() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let (said, _, released) = lost_claim_released(&mac, &grant_only(&mac));
    assert!(released, "the pass releases a finished takeover");
    release_lost_claim(&mac);
    assert_eq!(
        said,
        ["greenlift: p t1 taken over from homelab (peer): its lease lapsed"]
    );
    let row = mac.scene.row("t1").expect("a row");
    assert_eq!(row.hold, None, "the pass released its claim");
    let record = row.written.expect("written").record;
    assert_eq!((record.node.as_str(), record.session), ("homelab", None));
}

#[test]
fn a_claim_lost_before_the_clear_leaves_the_ticket_startable() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let desk = Node::new(&fake, "desk", HostKind::Mac, &["t1"]);
    lost_claim(&mac, &grant_only(&mac));
    release_lost_claim(&mac);
    desk.tick();
    assert_eq!(
        desk.launched(),
        ["t1"],
        "no node is barred by the old session"
    );
}

#[test]
fn a_clear_the_pass_cannot_finish_keeps_the_hold_until_it_lapses() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let desk = Node::new(&fake, "desk", HostKind::Mac, &["t1"]);
    let (said, down, released) = lost_claim_released(&mac, &|id| {
        grant_only(&mac)(id);
        fake.set_resumes_fail(Some("no resume"));
    });
    fake.set_resumes_fail(None);
    assert_eq!(
        said,
        [
            "greenlift: p t1 was not taken over: the row still names homelab (peer): \
             the clear could not be finished: refused: no resume",
            "next: after the hold lapses, greenlift programme drive p",
        ]
    );
    assert!(!down, "a refused clear is no outage");
    assert!(!released, "released, the row would bar the ticket for good");
    let row = mac.scene.row("t1").expect("a row");
    assert_eq!(
        row.hold.map(|hold| hold.holder),
        Some(Principal::operator("pass"))
    );
    assert_eq!(
        row.written.expect("written").record.session.as_deref(),
        Some("peer")
    );
    fake.advance(LAPSE_SECS);
    desk.tick();
    assert_eq!(
        desk.launched(),
        ["t1"],
        "the lapsed hold opens the row again"
    );
}

#[test]
fn a_clear_that_does_not_answer_says_it_may_have_taken_over() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let (said, down, released) = lost_claim_released(&mac, &|id| {
        grant_only(&mac)(id);
        fake.before_next_resume(|fake| fake.set_degraded(Some("primary down")));
    });
    assert_eq!(
        said,
        [
            "greenlift: p t1 may have been taken over from homelab (peer): \
             the clear did not answer",
            "next: check the primary, then greenlift programme holders",
        ]
    );
    assert!(down);
    assert!(!released);
}

#[test]
fn a_row_taken_before_the_clear_leaves_nothing_to_say() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let (said, down, released) = lost_claim_released(&mac, &|id| {
        grant_only(&mac)(id);
        let other = mac.scene.request(id, "other");
        fake.before_next_resume(move |fake| {
            fake.advance(LAPSE_SECS);
            let taken = fake.claim_ticket(&other).expect("claim");
            assert!(matches!(taken, TicketAnswer::Granted(_)));
        });
    });
    assert_eq!(said, Vec::<String>::new());
    assert!(!down);
    assert!(
        released,
        "the release finds another holder and changes nothing"
    );
    let row = mac.scene.row("t1").expect("a row");
    assert_eq!(
        row.hold.map(|hold| hold.holder),
        Some(Principal::operator("other"))
    );
    assert_eq!(
        row.written.expect("written").record.session.as_deref(),
        Some("peer")
    );
}

#[test]
fn a_row_taken_between_the_resume_and_the_clear_leaves_nothing_to_say() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let (said, down, released) = lost_claim_released(&mac, &|id| {
        grant_only(&mac)(id);
        let other = mac.scene.request(id, "other");
        fake.before_next_fleet_write(move |fake| {
            fake.advance(LAPSE_SECS);
            let taken = fake.claim_ticket(&other).expect("claim");
            assert!(matches!(taken, TicketAnswer::Granted(_)));
        });
    });
    assert_eq!(said, Vec::<String>::new());
    assert!(!down, "a lost lease is no outage");
    assert!(released);
    let row = mac.scene.row("t1").expect("a row");
    assert_eq!(
        row.hold.map(|hold| hold.holder),
        Some(Principal::operator("other"))
    );
}

#[test]
fn a_clear_the_killed_claim_lands_late_is_a_takeover() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let (said, _, released) = lost_claim_released(&mac, &|id| {
        grant_only(&mac)(id);
        let ticket = mac.scene.request(id, "pass");
        fake.before_next_resume(move |fake| {
            let Ok(greenlift::shared_state::Shared::Shared(rows)) =
                fake.fleet_rows(&ticket.repo_key, &ticket.slug)
            else {
                panic!("rows");
            };
            let row = rows.rows.into_iter().next().expect("a row");
            let hold = row.hold.expect("held");
            let lease = greenlift::shared_state::LeaseToken {
                resource: row.resource,
                holder: hold.holder,
                epoch: row.epoch,
                expires_at: Some(hold.expires_at),
            };
            let mut record = row.written.expect("written").record;
            record.session = None;
            fake.write_fleet_row(&lease, &record).expect("late clear");
        });
    });
    assert_eq!(
        said,
        ["greenlift: p t1 taken over from homelab (peer): its lease lapsed"]
    );
    assert!(released);
}

#[test]
fn a_takeover_claim_whose_own_clear_fails_keeps_its_hold() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let desk = Node::new(&fake, "desk", HostKind::Mac, &["t1"]);
    mac.scene.launched("t1", "homelab", "peer");
    fake.advance(LAPSE_SECS);
    fake.before_next_fleet_write(|fake| fake.set_degraded(Some("blip")));
    fake.after_next_fleet_write(|fake| fake.set_degraded(None));
    let answer = take_ticket(&mac.site(), "t1", "pass", Contest::Refuse, now_unix());
    assert!(
        !matches!(answer, Ok(Ok(_))),
        "the clear's failure is the answer"
    );
    let row = mac.scene.row("t1").expect("a row");
    assert_eq!(
        row.hold.map(|hold| hold.holder),
        Some(Principal::operator("pass"))
    );
    assert_eq!(
        row.written.expect("written").record.session.as_deref(),
        Some("peer")
    );
    fake.advance(LAPSE_SECS);
    desk.tick();
    assert_eq!(
        desk.launched(),
        ["t1"],
        "the lapsed hold opens the row again"
    );
}

#[test]
fn a_lost_claim_under_an_unread_primary_says_it_may_have_taken_over() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let (said, down) = lost_claim(&mac, &|id| {
        mac.claim(id, "pass");
        fake.set_degraded(Some("primary down"));
    });
    assert_eq!(
        said,
        [
            "greenlift: p t1 may have been taken over from homelab (peer): \
             the claim did not answer and the primary was not read",
            "next: check the primary, then greenlift programme holders",
        ]
    );
    assert!(down);
}

/// Whether the pass's session still has a claim file.
fn has_claim_file(mac: &Node) -> bool {
    let claims = mac
        .scene
        .store
        .claims_of("pass", now_unix())
        .expect("claim store");
    !claims.live.is_empty()
}

fn holder(mac: &Node) -> Option<Principal> {
    mac.scene.row("t1").expect("a row").hold.map(|h| h.holder)
}

#[test]
fn an_unread_takeover_keeps_its_hold_until_it_lapses() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let desk = Node::new(&fake, "desk", HostKind::Mac, &["t1"]);
    let (_, _, released) = lost_claim_released(&mac, &|id| {
        grant_only(&mac)(id);
        fake.set_degraded(Some("primary down"));
    });
    fake.set_degraded(None);
    // The test walk never releases what the pass would when it finishes.
    if released {
        release_lost_claim(&mac);
    }
    fake.advance(LAPSE_SECS);
    desk.tick();
    assert_eq!(
        desk.launched(),
        ["t1"],
        "the lapsed hold opens the row again"
    );
}

#[test]
fn an_unread_takeover_drops_only_the_passes_claim_file() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let (_, _, released, failure) = lost_claim_failing(&mac, &|id| {
        mac.claim(id, "pass");
        fake.set_degraded(Some("primary down"));
    });
    fake.set_degraded(None);
    assert!(!released);
    assert!(!has_claim_file(&mac));
    assert_eq!(holder(&mac), Some(Principal::operator("pass")));
    assert!(
        failure.ends_with(
            "; a pass tries again, after any hold it took lapses \
             (30 minutes, or 8 hours for a hand launch)"
        ),
        "{failure}"
    );
}

#[test]
fn a_claim_file_that_cannot_be_deleted_is_warned_and_the_hold_kept() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    mac.scene.launched("t1", "homelab", "peer");
    fake.advance(LAPSE_SECS);
    let fleet = mac.fleet();
    assert!(fleet.alive());
    let reached = |id: &str| {
        mac.claim(id, "pass");
        let lock = mac.scene.dir.join("claims/path-key/p/.lock");
        std::fs::remove_file(&lock).expect("the lock file");
        std::fs::create_dir(&lock).expect("a directory in its place");
        fake.set_degraded(Some("primary down"));
    };
    let lost = LostClaim {
        node: &mac,
        reached: &reached,
    };
    let (_, lines) = mac.walk(&fleet, &lost, |pass| pass.report.lines.clone());
    fake.set_degraded(None);
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("could not delete the claim file of t1: ")),
        "{lines:?}"
    );
    assert_eq!(holder(&mac), Some(Principal::operator("pass")));
}

#[test]
fn a_refused_clear_drops_the_passes_claim_file_and_keeps_the_hold() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    lost_claim(&mac, &|id| {
        grant_only(&mac)(id);
        let now = now_unix();
        mac.scene
            .store
            .lock(&mac.scene.programme.key, LOCK_WAIT, now)
            .and_then(|lock| lock.claim_work(id, "pass", "alpha", Contest::Refuse, now))
            .expect("claim store");
        assert!(has_claim_file(&mac));
        fake.set_resumes_fail(Some("no resume"));
    });
    assert!(!has_claim_file(&mac));
    assert_eq!(holder(&mac), Some(Principal::operator("pass")));
}

#[test]
fn a_failed_cluster_start_is_skipped_there_and_taken_by_the_mac_at_once() {
    let fake = FakeState::new();
    let one = &["t1"];
    let mac = Node::new(&fake, "mac", HostKind::Mac, one);
    let mut homelab = Node::new(&fake, "homelab", HostKind::Cluster, one);
    homelab.unspawnable = true;

    homelab.tick();
    let row = homelab.scene.row("t1").expect("a row");
    assert_eq!(row.hold, None);
    let record = row.written.expect("written").record;
    assert_eq!(record.session, None);
    assert!(record.cluster_failed_on.is_some());

    homelab.unspawnable = false;
    homelab.tick();
    assert!(homelab.launched().is_empty(), "not again today");
    assert_eq!(
        mac.tick(),
        Vec::<String>::new(),
        "the Mac does not leave it"
    );
    mac.tick();
    assert_eq!(mac.launched(), ["t1"]);
}

#[test]
fn a_pass_writes_the_failed_day_its_launch_could_not() {
    let fake = FakeState::new();
    let homelab = Node::new(&fake, "homelab", HostKind::Cluster, &["t1"]);
    homelab.scene.launched("t1", "homelab", "lost");
    let fleet = homelab.fleet();
    let day = orchestrator::today();
    homelab.scene.pass(&fleet, &homelab, &["t1"], |pass| {
        pass.budget.day = day.clone();
        pass.events.cluster.failed.insert("t1".into(), day.clone());
        pass.join_elsewhere();
        pass.write_unwritten_days();
        assert!(!pass.running.contains("t1"), "no longer held");
    });
    let row = homelab.scene.row("t1").expect("a row");
    assert_eq!(row.hold, None);
    let record = row.written.expect("written").record;
    assert_eq!(record.session, None);
    assert!(record.cluster_failed_on.is_some());
}

#[test]
fn a_launch_that_started_no_actor_leaves_the_day_on_the_row() {
    let fake = FakeState::new();
    let homelab = Node::new(&fake, "homelab", HostKind::Cluster, &["t1"]);
    homelab.scene.launched("t1", "homelab", "s1");
    let launches = json!([{
        "ticket": "t1", "session": "s1", "state": "ended", "cluster": true,
        "unstarted": true, "claim_held": true, "launched_at": now_unix(),
    }]);
    let greenlift = Calls {
        launches: launches.to_string(),
        ..Calls::default()
    };
    let fleet = homelab.fleet();
    homelab.scene.pass(&fleet, &greenlift, &["t1"], |pass| {
        pass.read_launches().expect("reads");
    });
    let row = homelab.scene.row("t1").expect("a row");
    assert_eq!(row.hold, None);
    let record = row.written.expect("written").record;
    assert_eq!(record.session, None);
    assert!(record.cluster_failed_on.is_some());
}

#[test]
fn a_dry_run_says_the_ticket_it_leaves_and_claims_nothing() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    let homelab = Node::new(&fake, "homelab", HostKind::Cluster, &["t1"]);
    assert!(homelab.fleet().alive());
    let mut fleet = mac.fleet();
    fleet.setup.dry_run = true;
    mac.scene.pass(&fleet, &mac, &["t1"], |pass| {
        pass.cluster = cluster_of(&["t1"]);
        pass.read_frontier().expect("reads");
        let switch = StartSwitch::local(&pass.state_dir);
        queue::start_in_order(&mut [pass], &[], &switch);
        assert!(pass.report.starts.is_empty());
    });
    assert_eq!(said(&fleet), ["greenlift: p left t1 to homelab"]);
    assert_eq!(mac.scene.row("t1"), None);
}

/// What a pass over `t1` made of the end of `s1`.
#[derive(Debug)]
struct AfterEnd {
    running: bool,
    held: bool,
    events: usize,
    lines: Vec<String>,
    failures: usize,
}

fn after_end(pass: &Pass<'_>) -> AfterEnd {
    AfterEnd {
        running: pass.running.contains("t1"),
        held: pass.holds_row("t1", "s1"),
        events: pass
            .pending
            .iter()
            .filter(|event| event.key == "s1")
            .count(),
        lines: pass
            .report
            .lines
            .iter()
            .filter(|line| line.starts_with("could not release"))
            .cloned()
            .collect(),
        failures: pass.report.failures,
    }
}

/// The launches are read with `s1` ended and `release` answering as given.
fn read_the_end(scene: &Scene, fleet: &Fleet, claim_held: bool, release: (i32, &str)) -> AfterEnd {
    let launches =
        json!([{"ticket": "t1", "session": "s1", "state": "ended", "claim_held": claim_held}]);
    let greenlift = Calls {
        launches: launches.to_string(),
        release: Some((release.0, release.1.to_string())),
        ..Calls::default()
    };
    scene.pass(fleet, &greenlift, &["t1"], |pass| {
        pass.join_elsewhere();
        pass.read_launches().expect("reads");
        after_end(pass)
    })
}

/// `mac` holds `t1` for `s1` with no claim file.
fn ended_holding(tag: &str) -> Scene {
    let scene = Scene::new(tag);
    scene.launched("t1", "mac", "s1");
    scene
}

#[track_caller]
fn assert_kept(scene: &Scene, after: &AfterEnd, line: &str) {
    assert_eq!(after.lines, [line]);
    assert_eq!(after.failures, 1);
    assert!(after.running, "{after:?}");
    assert!(after.held, "{after:?}");
    assert_eq!(after.events, 0);
    let hold = scene.row("t1").and_then(|row| row.hold).expect("held");
    assert_eq!(hold.holder, Principal::operator("s1"));
}

#[test]
fn a_release_that_exits_1_keeps_the_hold_and_says_so_once() {
    let scene = ended_holding("kept-exit");
    let fleet = scene.fleet("mac", RunBy::Tick);
    let after = read_the_end(&scene, &fleet, false, (1, "greenlift: no\nmore\n"));
    assert_kept(&scene, &after, "could not release t1: greenlift: no");
}

/// What `give_back_shared` answers when the primary refuses `s1`'s give-back.
fn refused_give_back(scene: &Scene) -> String {
    let shared: Arc<dyn SharedState> = Arc::new(scene.fake.clone());
    let site = ClaimSite {
        shared: &shared,
        store: &scene.store,
        state: &scene.programme,
        node: "mac",
    };
    scene.fake.set_releases_fail(Some("no release today"));
    give_back_shared(&site, "t1", "s1", RowChange::Keep, Duration::from_secs(5)).expect("a warning")
}

#[test]
fn a_release_that_warns_of_either_give_back_keeps_the_hold() {
    let scene = ended_holding("kept-warned");
    let no_client = crate::cli::ctx::node_error(
        "claiming the ticket",
        NodeError::Shared(SharedStateError::Refused {
            reason: "no client".into(),
        }),
    );
    for warning in [refused_give_back(&scene), no_state_warning(&no_client)] {
        let why = warning
            .strip_prefix("greenlift: warning: ")
            .expect("a warning");
        assert!(why.starts_with("could not give back the shared hold"));
        let stderr = format!("greenlift: something else\n{warning}\n");
        let fleet = scene.fleet("mac", RunBy::Tick);
        let after = read_the_end(&scene, &fleet, false, (0, &stderr));
        assert_kept(&scene, &after, &format!("could not release t1: {why}"));
    }
}

#[test]
fn an_unrelated_warning_of_a_release_is_no_failure() {
    let scene = ended_holding("unrelated");
    let fleet = scene.fleet("mac", RunBy::Tick);
    let stderr = "greenlift: warning: something else\n";
    let after = read_the_end(&scene, &fleet, false, (0, stderr));
    assert_eq!(after.lines, Vec::<String>::new());
    assert_eq!(after.failures, 0);
    assert!(!after.held && !after.running, "{after:?}");
    assert_eq!(after.events, 1);
}

#[test]
fn a_failed_release_with_no_live_hold_makes_the_event_as_before() {
    let scene = Scene::new("local");
    let fleet = Fleet::new(Setup {
        shared: Arc::new(LocalState::new()),
        node: "mac".to_string(),
        host: HostKind::Mac,
        repos: Vec::new(),
        seats: Box::new(|| 0),
        by: RunBy::Tick,
        dry_run: false,
        state_dir: scene.dir.to_path_buf(),
    });
    let after = read_the_end(&scene, &fleet, true, (1, "greenlift: no\n"));
    assert_eq!(after.lines, ["could not release t1: greenlift: no"]);
    assert!(!after.running, "{after:?}");
    assert_eq!(after.events, 1);
}

/// `mac` with its ended session `s1` on `t1`, and a primary that takes no
/// hold back.
fn mac_that_cannot_give_back() -> Node {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    mac.scene.launched("t1", "mac", "s1");
    mac.sessions
        .borrow_mut()
        .push(("t1".to_string(), "s1".to_string(), true));
    fake.set_releases_fail(Some("no release today"));
    mac
}

fn expiry(node: &Node) -> Option<i64> {
    let hold = node.scene.row("t1").expect("a row").hold;
    hold.map(|hold| hold.expires_at)
}

#[test]
fn a_kept_hold_bars_the_walk_until_the_release_works() {
    let mac = mac_that_cannot_give_back();
    assert_eq!(mac.claim("t1", "s1").code, 0);
    let claims = || {
        mac.scene
            .store
            .holds(&mac.scene.programme.key, now_unix())
            .expect("holds")
    };
    assert!(!claims().is_empty(), "the claim file is there at the read");

    let (after, _) = mac.tick_seeing(after_end);
    assert_eq!(after.lines.len(), 1, "{after:?}");
    assert!(after.running && after.held, "{after:?}");
    assert_eq!(after.events, 0);
    assert_eq!(mac.sessions.borrow().len(), 1, "nothing is launched");
    assert!(claims().is_empty(), "nothing is claimed");

    mac.scene.fake.set_releases_fail(None);
    let (after, _) = mac.tick_seeing(after_end);
    assert_eq!(after.lines, Vec::<String>::new());
    assert_eq!(after.events, 1);
    assert_eq!(expiry(&mac), None);
    assert_eq!(mac.sessions.borrow().len(), 1);
}

#[test]
fn failed_give_backs_do_not_postpone_the_lapse() {
    let mac = mac_that_cannot_give_back();
    let first = expiry(&mac).expect("held");
    for _ in 0..2 {
        mac.scene.fake.advance(10 * 60);
        let (after, _) = mac.tick_seeing(after_end);
        assert_eq!(after.lines.len(), 1, "{after:?}");
        assert!(after.running, "{after:?}");
        assert_eq!(after.events, 0);
        assert_eq!(expiry(&mac), Some(first));
        assert_eq!(mac.sessions.borrow().len(), 1);
    }
    mac.scene.fake.advance(LAPSE_SECS);
    let (after, _) = mac.tick_seeing(after_end);
    // The lapsed hold is still the ended session's: the pass tries to give it
    // back, says it could not, and makes the event, since the hold is no
    // longer live.
    assert_eq!(after.lines.len(), 1, "{after:?}");
    assert!(
        after.lines[0].starts_with("could not release t1: "),
        "{after:?}"
    );
    assert_eq!(after.events, 1);
    assert_eq!(expiry(&mac), Some(first), "not revived");
    assert_eq!(mac.sessions.borrow().len(), 1);
}

#[test]
fn a_release_under_a_task_scope_clears_the_passs_hold() {
    let fake = FakeState::new();
    fake.set_task_scope(Some("scope-1"));
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    assert_eq!(mac.claim("t1", "driver").code, 0);
    assert_eq!(mac.launch("t1", "driver", false).code, 0);
    mac.end_sessions();
    let fleet = mac.fleet();
    mac.scene.pass(&fleet, &mac, &["t1"], |pass| {
        assert!(pass.holds_row("t1", "mac-t1"));
        pass.join_elsewhere();
        pass.read_launches().expect("reads");
        assert!(!pass.holds_row("t1", "mac-t1"), "cleared for this pass");
        assert!(!pass.running.contains("t1"));
        assert_eq!(pass.report.failures, 0);
    });
    let hold = mac.scene.row("t1").and_then(|row| row.hold).expect("held");
    assert_eq!(hold.holder, Principal::task("scope-1"));
}

/// A node whose commands are recorded and run as the node runs them.
struct Recorded<'a> {
    node: &'a Node,
    made: RefCell<Vec<Vec<String>>>,
}

impl Greenlift for Recorded<'_> {
    fn run(&self, args: &[String]) -> std::io::Result<Ran> {
        self.made.borrow_mut().push(args.to_vec());
        self.node.run(args)
    }
}

/// The real pass gives an ended session's hold back and starts the salvaged
/// ticket: a dry run says the same, and writes nothing.
#[test]
fn a_dry_run_starts_a_salvaged_ticket_whose_ended_session_holds_it() {
    let fake = FakeState::new();
    let mac = Node::new(&fake, "mac", HostKind::Mac, &["t1"]);
    assert_eq!(mac.claim("t1", "s1").code, 0);
    mac.sessions
        .borrow_mut()
        .push(("t1".to_string(), "s1".to_string(), true));
    let mut fleet = mac.fleet();
    fleet.setup.dry_run = true;
    let recorded = Recorded {
        node: &mac,
        made: RefCell::new(Vec::new()),
    };

    let (lines, summary, events_written) = mac.scene.pass(&fleet, &recorded, &["t1"], |pass| {
        pass.parked = vec![RefHead {
            ticket: "t1".into(),
            tip: "abc".into(),
            committed_unix: 1,
            merged: false,
        }];
        assert!(mac.prepare_and_start(pass).is_empty());
        (
            pass.report.lines.clone(),
            pass.report.summary(),
            pass.store_path.exists(),
        )
    });

    assert!(
        lines.iter().any(|line| line.starts_with("salvage t1:")),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.starts_with("would launch t1")),
        "{lines:?}"
    );
    assert!(!summary.contains("held on the primary"), "{summary}");
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("held on the primary")),
        "{lines:?}"
    );
    let made = recorded.made.borrow();
    assert!(
        !made.iter().any(|args| args[1] == "release"),
        "no release: {made:?}"
    );
    let hold = mac.scene.row("t1").and_then(|row| row.hold).expect("held");
    assert_eq!(hold.holder, Principal::operator("s1"));
    let claims = mac
        .scene
        .store
        .holds(&mac.scene.programme.key, now_unix())
        .expect("holds");
    assert!(
        claims.contains_key("t1"),
        "the claim file of s1 remains: {claims:?}"
    );
    assert!(!events_written, "no events.json");
}

/// A walk of the Mac's map over the frontier alone, with its first ticket
/// bumped: the summary, and what the bump says it waits for.
fn walked_summary(mac: &Node, tickets: &[&str]) -> (String, Vec<String>) {
    let fleet = mac.fleet();
    let mut said = (String::new(), Vec::new());
    mac.scene.pass(&fleet, mac, tickets, |pass| {
        pass.cluster = cluster_of(tickets);
        pass.read_frontier().expect("reads");
        let ticket = BumpRef::parse(&pass.queue_key(tickets[0])).expect("ticket");
        Bumps::in_state_dir(&pass.state_dir)
            .add(&ticket, "person", "first", 7)
            .expect("bump");
        pass.ranks.bumped.insert(tickets[0].to_string(), 7);
        let switch = StartSwitch::local(&pass.state_dir);
        queue::start_in_order(&mut [&mut *pass], &[], &switch);
        pass.judge_bumps();
        let log = std::fs::read_to_string(pass.own_dir.join("pass.log")).unwrap_or_default();
        let waits = log
            .lines()
            .filter_map(|line| line.find("bump waits ").map(|at| line[at..].to_string()));
        said = (pass.report.summary(), waits.collect());
    });
    said
}

#[test]
fn tickets_left_to_one_node_are_one_reason_and_a_bump_names_no_sibling() {
    let fake = FakeState::new();
    let both = &["t1", "t2"];
    let mac = Node::new(&fake, "mac", HostKind::Mac, both);
    let mut homelab = Node::new(&fake, "homelab", HostKind::Cluster, both);
    homelab.seats = 2;
    assert!(homelab.fleet().alive(), "the peer's beat offers two seats");

    let (summary, waits) = walked_summary(&mac, both);
    assert_eq!(summary, "idle: 2 ready, left to homelab");
    assert_eq!(waits, ["bump waits t1: left to homelab"]);
}

#[test]
fn tickets_on_one_node_are_one_reason_and_a_bump_names_no_sibling() {
    let fake = FakeState::new();
    let both = &["t1", "t2"];
    let mac = Node::new(&fake, "mac", HostKind::Mac, both);
    let homelab = Node::new(&fake, "homelab", HostKind::Cluster, both);
    homelab.scene.launched("t1", "homelab", "s1");
    homelab.scene.launched("t2", "homelab", "s2");

    let (summary, waits) = walked_summary(&mac, both);
    assert_eq!(summary, "idle: 2 ready, already on homelab");
    assert_eq!(waits, ["bump waits t1: already on homelab"]);
}

const REFUSED_ON_HOMELAB: &str = "greenlift: report of s1 refused: t1 is on homelab; this checkout holds no local branch for it, so nothing is left unpushed here";

/// One pass that finds `s1` of `t1` ended: what it said, and its report's
/// lines. It makes no event.
fn refusing_pass(scene: &Scene, fleet: &Fleet) -> (Vec<String>, Vec<String>) {
    let greenlift = Calls {
        launches: json!([{"ticket": "t1", "session": "s1", "state": "ended"}]).to_string(),
        ..Calls::default()
    };
    let lines = scene.pass(fleet, &greenlift, &["t1"], |pass| {
        pass.read_launches().expect("reads");
        assert!(pass.pending.is_empty(), "no event");
        assert!(pass.over.is_empty(), "the report is refused");
        pass.report.lines.clone()
    });
    (said(fleet), lines)
}

fn refused_said(scene: &Scene, by: RunBy) -> Vec<String> {
    refusing_pass(scene, &scene.fleet("mac", by)).0
}

fn would_refuse_said(scene: &Scene) -> Vec<String> {
    let mut fleet = scene.fleet("mac", RunBy::Tick);
    fleet.setup.dry_run = true;
    refusing_pass(scene, &fleet).0
}

fn refused_marker(scene: &Scene) -> Option<String> {
    std::fs::read_to_string(scene.dir.join("own").join("refused-s1")).ok()
}

/// The row of `t1` passes from `from` to `session` of `node`.
fn relaunched(scene: &Scene, from: &str, node: &str, session: &str) {
    scene
        .fake
        .release_tickets(&Principal::operator(from))
        .expect("release");
    scene.launched("t1", node, session);
}

/// Fences `s1`, so that its report is refused whatever the row names.
fn fenced(scene: &Scene) {
    std::fs::create_dir_all(scene.dir.join("own")).expect("own dir");
    std::fs::write(scene.dir.join("own").join("fenced-s1"), "t1\n").expect("fence");
}

#[test]
fn a_refused_report_names_the_local_branch_only_when_the_checkout_holds_it() {
    let scene = Scene::new("refused-branch");
    scene.launched("t1", "homelab", "peer");
    let repo = scene.dir.join("alpha");
    std::fs::create_dir_all(&repo).expect("repo");
    let git = |args: &[&str]| {
        let out = greenlift_core::git::git_command(&repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "init"]);
    let said_now = || {
        let fleet = scene.fleet("mac", RunBy::Hand);
        let greenlift = Calls {
            launches: json!([{"ticket": "t1", "session": "s1", "state": "ended"}]).to_string(),
            ..Calls::default()
        };
        scene.pass(&fleet, &greenlift, &["t1"], |pass| {
            pass.disk.repo_dir = repo.clone();
            pass.read_launches().expect("reads");
        });
        said(&fleet)
    };
    assert_eq!(said_now(), [REFUSED_ON_HOMELAB]);
    let unread = scene.dir.join("no-such-checkout");
    let fleet = scene.fleet("mac", RunBy::Hand);
    scene.pass(&fleet, &Calls::default(), &["t1"], |pass| {
        pass.disk.repo_dir = unread.clone();
        pass.say_refused("t1", "other", Some("homelab"));
    });
    let lines = said(&fleet);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("this checkout could not be read")
            && lines[0].contains("may stay unpushed"),
        "{lines:?}"
    );
    std::fs::remove_dir_all(scene.dir.join("own")).expect("forget the said marker");
    git(&["branch", "prog/p/t1"]);
    assert_eq!(
        said_now(),
        ["greenlift: report of s1 refused: t1 is on homelab; its commits stay unpushed on local branch prog/p/t1"]
    );
}

#[test]
fn a_tick_says_a_refused_report_once() {
    let scene = Scene::new("refused-once");
    scene.launched("t1", "homelab", "peer");
    assert_eq!(refused_said(&scene, RunBy::Tick), [REFUSED_ON_HOMELAB]);
    assert!(refused_said(&scene, RunBy::Tick).is_empty());
    assert_eq!(refused_marker(&scene).as_deref(), Some("homelab"));
    assert_eq!(refused_said(&scene, RunBy::Hand), [REFUSED_ON_HOMELAB]);
    assert!(refused_said(&scene, RunBy::Hand).is_empty());
    assert_eq!(
        would_refuse_said(&scene),
        ["greenlift: would refuse report of s1: t1 is on homelab; this checkout holds no local branch for it, so nothing is left unpushed here"]
    );
}

#[test]
fn a_hand_drive_marks_a_refused_report_and_a_dry_run_does_not() {
    let scene = Scene::new("refused-hand");
    scene.launched("t1", "homelab", "peer");
    assert_eq!(would_refuse_said(&scene).len(), 1);
    assert_eq!(refused_marker(&scene), None);
    assert_eq!(refused_said(&scene, RunBy::Hand), [REFUSED_ON_HOMELAB]);
    assert!(refused_said(&scene, RunBy::Tick).is_empty());
    assert!(refused_said(&scene, RunBy::Hand).is_empty());
}

#[test]
fn a_refused_report_that_named_no_other_node_is_said_again_with_it() {
    // Fenced with no row, then with a row naming this node.
    for (tag, own_row) in [("refused-unnamed", false), ("refused-own", true)] {
        let scene = Scene::new(tag);
        fenced(&scene);
        if own_row {
            scene.launched("t1", "mac", "s2");
        }
        assert_eq!(refused_said(&scene, RunBy::Tick).len(), 1, "{tag}");
        assert_eq!(refused_marker(&scene).as_deref(), Some(""), "{tag}");
        assert!(refused_said(&scene, RunBy::Tick).is_empty(), "{tag}");

        relaunched(&scene, "s2", "homelab", "peer");
        assert_eq!(refused_said(&scene, RunBy::Tick), [REFUSED_ON_HOMELAB]);
        assert!(refused_said(&scene, RunBy::Tick).is_empty(), "{tag}");
        relaunched(&scene, "peer", "third", "later");
        assert!(refused_said(&scene, RunBy::Tick).is_empty(), "{tag}");

        relaunched(&scene, "later", "mac", "s3");
        assert_eq!(refused_said(&scene, RunBy::Hand).len(), 1, "{tag}");
        assert_eq!(refused_marker(&scene).as_deref(), Some("homelab"), "{tag}");
        assert!(refused_said(&scene, RunBy::Hand).is_empty(), "{tag}");
        // Each audience is told the node first named after its own line.
        relaunched(&scene, "s3", "homelab", "back");
        assert_eq!(
            refused_said(&scene, RunBy::Hand),
            [REFUSED_ON_HOMELAB],
            "{tag}"
        );
        assert!(refused_said(&scene, RunBy::Hand).is_empty(), "{tag}");
    }
}

#[test]
fn a_refused_marker_that_fails_warns_and_the_line_is_said_again() {
    for (tag, verb) in [("refused-ro", "write"), ("refused-unread", "read")] {
        let scene = Scene::new(tag);
        scene.launched("t1", "homelab", "peer");
        let own = scene.dir.join("own");
        if verb == "write" {
            // A directory where the marker is prepared.
            std::fs::create_dir_all(own.join(".refused-s1.partial")).expect("dir");
        } else {
            // The marker is a directory: it is there, and cannot be read.
            std::fs::create_dir_all(own.join("refused-s1")).expect("dir");
        }
        let warning = format!("could not {verb} {}: ", own.join("refused-s1").display());
        for _ in 0..2 {
            let (said, lines) = refusing_pass(&scene, &scene.fleet("mac", RunBy::Tick));
            assert_eq!(said, [REFUSED_ON_HOMELAB]);
            assert!(
                lines.iter().any(|line| line.starts_with(&warning)),
                "{lines:?}"
            );
        }
    }
}

/// `b` launched `t1` as `s1`, and the session ended: its hold was given back.
fn ended_on_b(fake: &FakeState) -> Node {
    let b = Node::new(fake, "b", HostKind::Mac, &["t1"]);
    b.scene.launched("t1", "b", "s1");
    release_claim(&b.site(), "t1", "s1", RowChange::Keep, now_unix());
    b
}

/// One pass of `b` that settles, its events as `seed` leaves them.
fn settling_pass(b: &Node, seed: impl FnOnce(&mut Pass<'_>)) {
    let fleet = b.fleet();
    b.scene.pass(&fleet, &Calls::default(), &["t1"], |pass| {
        seed(pass);
        pass.settle().expect("settles");
    });
}

/// The event entry of `s1`'s hold, its run over.
fn held_entry(emitted: bool) -> drive::Entry {
    drive::Entry {
        state: drive::RunState::Started,
        emitted,
        ..drive::Entry::pending("run".into(), EventKind::Held, Some("t1".into()), now_unix())
    }
}

fn state_of_t1(node: &Node) -> RowState {
    let row = node.scene.row("t1").expect("a row");
    row.written.expect("written").record.state
}

const HELD_ON_B: [&str; 2] = [
    "greenlift: p t1 is held on b",
    "next: on b, fix what held it, then greenlift programme rearm p --held --ticket t1",
];

#[test]
fn a_ticket_held_on_a_gone_node_is_said_held_there_and_not_started() {
    for pushed in [false, true] {
        let fake = FakeState::new();
        let b = ended_on_b(&fake);
        settling_pass(&b, |pass| {
            pass.events.events.insert("s1".into(), held_entry(false));
        });
        assert_eq!(b.scene.events(), ["ticket_held"]);
        fake.advance(LAPSE_SECS);

        let a = Node::new(&fake, "a", HostKind::Mac, &["t1"]);
        if pushed {
            let fleet = a.fleet();
            let calls = Calls {
                frontier: "[]".to_string(),
                ..Calls::default()
            };
            a.scene.pass(&fleet, &calls, &["t1"], |pass| {
                pass.parked = vec![RefHead {
                    ticket: "t1".into(),
                    tip: "abc".into(),
                    committed_unix: 1,
                    merged: false,
                }];
                pass.join_elsewhere();
                pass.read_stranded();
                pass.read_frontier().expect("reads");
                assert!(pass.ready.is_empty() && pass.pending.is_empty());
            });
            assert_eq!(said(&fleet), HELD_ON_B, "pushed");
        } else {
            assert_eq!(a.tick(), HELD_ON_B, "not pushed");
        }
        assert!(a.launched().is_empty());
    }
}

#[test]
fn a_hold_already_on_record_is_written_by_the_next_pass() {
    let fake = FakeState::new();
    let b = ended_on_b(&fake);
    assert_eq!(state_of_t1(&b), RowState::Running);
    settling_pass(&b, |pass| {
        pass.events.events.insert("s1".into(), held_entry(true));
    });
    assert_eq!(state_of_t1(&b), RowState::Held);
    assert_eq!(b.scene.row("t1").expect("a row").hold, None);
}

/// A stranded run of the ticket holds it: its key names no session.
#[test]
fn a_hold_of_a_later_run_of_the_ticket_marks_the_row() {
    for (started, state) in [(100, RowState::Running), (300, RowState::Held)] {
        let fake = FakeState::new();
        let b = ended_on_b(&fake);
        settling_pass(&b, |pass| {
            pass.over.push(("s1".into(), "t1".into(), 200));
            let entry = drive::Entry {
                started_at: started,
                ..held_entry(true)
            };
            pass.events
                .events
                .insert(drive::stranded_key("t1", "abc"), entry);
        });
        assert_eq!(state_of_t1(&b), state, "a run started at {started}");
    }
}

#[test]
fn a_dirty_held_marker_alone_marks_the_row() {
    let fake = FakeState::new();
    let b = ended_on_b(&fake);
    let markers = b.scene.dir.join("own").join("dirty-held");
    std::fs::create_dir_all(&markers).expect("markers");
    std::fs::write(markers.join("s1"), "HELD dirty worktree").expect("marker");
    settling_pass(&b, |pass| {
        // The known limit: `rearm --held` refuses a ticket with neither, and
        // a fold's dirty hold leaves neither.
        assert!(!pass.events.holds_ticket("t1") && !pass.events.holds.contains_key("t1"));
    });
    assert_eq!(state_of_t1(&b), RowState::Held);
}
