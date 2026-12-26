//! One kill switch and one spend ceiling for two nodes: two state directories
//! over one `FakeState`.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use greenlift::shared_state::fake::FakeState;
use greenlift::shared_state::switch::{
    FleetSwitch, Mark, Mirror, NewCeiling, StartRequest, Started, SwitchError, Trip,
};
use greenlift::shared_state::{LocalState, Shared, SharedState};
use greenlift_core::money::MicroUsd;
use greenlift_core::test_support::{temp_dir, TempDir};
use greenlift_programme::programme::orchestrator::{self as orch, Source, Stop};

const USD: i64 = 1_000_000;

struct Node {
    switch: FleetSwitch,
    dir: TempDir,
}

impl Node {
    fn new(primary: &FakeState, name: &str) -> Self {
        Self::over(Arc::new(primary.clone()), name)
    }

    fn over(state: Arc<dyn SharedState>, name: &str) -> Self {
        Self {
            switch: FleetSwitch::new(state, Some(name.to_string())),
            dir: temp_dir(&format!("fleet-ceiling-{name}")),
        }
    }

    fn with_deadline(mut self, deadline: Duration) -> Self {
        self.switch = self.switch.with_deadline(deadline);
        self
    }

    fn gate(&self) -> Option<Stop> {
        self.switch.stopped(&self.dir, Mirror::Write)
    }

    /// The local half of a person's `stop`.
    fn stop_locally(&self, reason: &str) -> Stop {
        write_person_stop(&self.dir, reason)
    }

    fn stop(&self, reason: &str) {
        let stop = self.stop_locally(reason);
        assert_eq!(
            self.switch.share_stop(&self.dir, &stop).expect("shared"),
            Mark::Marked
        );
    }

    fn start(&self, spend: i64, ceiling: NewCeiling) -> Result<Started, SwitchError> {
        start(&self.switch, &self.dir, spend, ceiling)
    }

    fn spend(&self, own: i64) -> i64 {
        match self
            .switch
            .day_spend(&orch::today(), MicroUsd::from_micros(own))
            .expect("spend")
        {
            Shared::Shared(spend) => spend.sum.to_micros(),
            Shared::NodeDecides => panic!("a shared primary answers"),
        }
    }

    fn trip(&self, sum: i64, limit: i64) -> Result<Trip, SwitchError> {
        self.switch.trip(&self.dir, sum, limit, &orch::today())
    }

    fn events(&self) -> usize {
        std::fs::read_to_string(orch::events_path(&self.dir))
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains("kill_switch_tripped"))
            .count()
    }

    fn file(&self) -> Option<Stop> {
        orch::stopped(&self.dir)
    }
}

fn write_person_stop(dir: &Path, reason: &str) -> Stop {
    write_stop_of(dir, reason, orch::now_rfc3339())
}

/// A stop made a minute ago: stops are told apart to the second, so two a
/// test makes apart need distinct times.
fn write_earlier_stop(dir: &Path, reason: &str) -> Stop {
    let at = chrono::Utc::now() - chrono::Duration::seconds(60);
    write_stop_of(dir, reason, at.to_rfc3339())
}

fn write_stop_of(dir: &Path, reason: &str, at: String) -> Stop {
    let stop = Stop {
        source: Source::Person,
        reason: reason.to_string(),
        at,
        day: orch::today(),
        spend_micros: None,
        ceiling_micros: None,
        shared: false,
    };
    let _lock = orch::lock(dir).expect("lock");
    orch::write_stop(dir, &stop).expect("write");
    stop
}

fn start(
    switch: &FleetSwitch,
    dir: &Path,
    spend: i64,
    ceiling: NewCeiling,
) -> Result<Started, SwitchError> {
    let day = orch::today();
    switch.lift(
        dir,
        StartRequest {
            day: &day,
            spend_micros: spend,
            ceiling,
        },
    )
}

fn fleet() -> (FakeState, Node, Node) {
    let primary = FakeState::new();
    let mac = Node::new(&primary, "mac");
    let homelab = Node::new(&primary, "homelab");
    (primary, mac, homelab)
}

#[test]
fn two_nodes_under_the_ceiling_alone_and_over_it_together_both_stop_with_one_event() {
    let (_, mac, homelab) = fleet();
    assert_eq!(mac.spend(15 * USD), 15 * USD);
    assert_eq!(mac.trip(15 * USD, 25 * USD).expect("trip"), Trip::Under);
    let sum = homelab.spend(15 * USD);
    assert_eq!(sum, 30 * USD);
    assert!(matches!(
        homelab.trip(sum, 25 * USD).expect("trip"),
        Trip::Tripped(_)
    ));
    let seen = mac.gate().expect("stopped");
    assert_eq!(seen.source, Source::Ceiling);
    assert_eq!(
        seen.hint(),
        "lift on every node with: greenlift orchestrator start"
    );
    assert!(matches!(
        mac.trip(sum, 25 * USD).expect("trip"),
        Trip::AlreadyStopped(_)
    ));
    assert_eq!(homelab.gate().expect("stopped").source, Source::Ceiling);
    assert_eq!(mac.events() + homelab.events(), 1);
}

#[test]
fn a_stop_on_one_node_stops_the_other_and_a_start_on_one_lifts_both() {
    let (_, mac, homelab) = fleet();
    mac.stop("maintenance");
    assert_eq!(homelab.gate().expect("stopped").reason, "maintenance");
    let started = homelab.start(0, NewCeiling::Keep).expect("start");
    assert_eq!(started.lifted.expect("lifted").reason, "maintenance");
    assert_eq!(started.still_stopped, None);
    assert_eq!(homelab.gate(), None);
    assert_eq!(mac.gate(), None);
    assert_eq!(mac.file(), None);
}

#[test]
fn a_peers_stop_not_yet_mirrored_is_named_and_lifted_by_start() {
    let (_, mac, homelab) = fleet();
    mac.stop("peer");
    let started = homelab.start(0, NewCeiling::Keep).expect("start");
    assert_eq!(started.lifted.expect("lifted").reason, "peer");
    assert_eq!(mac.gate(), None);
}

#[test]
fn a_node_stopped_alone_stays_stopped() {
    let (_, mac, homelab) = fleet();
    write_earlier_stop(&mac.dir, "this node only");
    assert_eq!(homelab.gate(), None);
    let stop = mac.gate().expect("still stopped");
    assert_eq!(stop.hint(), "lift with: greenlift orchestrator start");
    homelab.stop("fleet");
    assert_eq!(mac.gate().expect("stopped").reason, "this node only");
    homelab.start(0, NewCeiling::Keep).expect("start");
    assert_eq!(mac.gate().expect("stopped").reason, "this node only");
}

#[test]
fn a_dry_run_reads_the_row_and_writes_no_file() {
    let (_, mac, homelab) = fleet();
    mac.stop("x");
    let seen = homelab.switch.stopped(&homelab.dir, Mirror::ReadOnly);
    assert_eq!(seen.expect("stopped").source, Source::Person);
    assert_eq!(homelab.file(), None);
}

#[test]
fn a_lower_second_figure_does_not_lower_the_sum_and_a_silent_node_counts() {
    let (_, mac, homelab) = fleet();
    assert_eq!(mac.spend(18 * USD), 18 * USD);
    assert_eq!(homelab.spend(12 * USD), 30 * USD);
    assert_eq!(homelab.spend(2 * USD), 30 * USD);
}

#[test]
fn a_primary_that_is_down_stops_the_gate_and_leaves_no_file() {
    let (primary, mac, _) = fleet();
    primary.set_degraded(Some("cable pulled"));
    let stop = mac.gate().expect("stopped");
    assert_eq!(stop.source, Source::Unread);
    assert_eq!(stop.source.word(), "shared switch unread");
    assert_eq!(stop.hint(), "starts again when the primary answers");
    assert!(stop.reason.contains("cable pulled"), "{}", stop.reason);
    assert_eq!(mac.file(), None);
    assert!(matches!(
        mac.start(0, NewCeiling::Keep),
        Err(SwitchError::NotTaken(_))
    ));
}

#[test]
fn a_primary_slower_than_the_deadline_stops_the_gate_and_leaves_no_file() {
    let primary = FakeState::new();
    let mac = Node::new(&primary, "mac").with_deadline(Duration::from_millis(100));
    primary.set_slow(Some(Duration::from_secs(2)));
    assert_eq!(mac.gate().expect("stopped").source, Source::Unread);
    assert_eq!(mac.file(), None);
    assert!(mac
        .switch
        .day_spend(&orch::today(), MicroUsd::ZERO)
        .is_err());
}

#[test]
fn an_external_state_on_a_host_with_no_name_is_unread() {
    let switch = FleetSwitch::new(Arc::new(FakeState::new()), Some("localhost".into()));
    let dir = temp_dir("fleet-ceiling-nameless");
    let stop = switch.stopped(&dir, Mirror::Write).expect("stopped");
    assert_eq!(stop.source, Source::Unread);
}

#[test]
fn a_local_node_uses_its_files_alone() {
    let node = Node::over(Arc::new(LocalState::new()), "solo");
    assert_eq!(node.gate(), None);
    assert_eq!(
        node.switch.ceiling(Some(USD)).expect("ceiling"),
        Shared::NodeDecides
    );
    let Trip::Tripped(stop) = node.trip(30 * USD, 25 * USD).expect("trip") else {
        panic!("over the limit");
    };
    assert!(!stop.shared);
    assert_eq!(node.gate(), Some(stop.clone()));
    assert_eq!(
        node.switch.share_stop(&node.dir, &stop).expect("share"),
        Mark::NodeDecides
    );
    node.start(0, NewCeiling::Keep).expect("start");
    assert_eq!(node.gate(), None);
    let lift = orch::read_lift(&node.dir, &orch::today()).expect("lift");
    assert_eq!(lift.spend_micros, 30 * USD);
    assert!(node.start(0, NewCeiling::EveryDay(USD)).is_err());
}

#[test]
fn a_start_between_a_trips_read_and_its_swap_writes_no_stop() {
    let (primary, mac, homelab) = fleet();
    let switch = FleetSwitch::new(Arc::new(primary.clone()), Some("homelab".into()));
    let dir = homelab.dir.to_path_buf();
    primary.before_next_swap(move || {
        start(&switch, &dir, 0, NewCeiling::Today(40 * USD)).expect("start");
    });
    assert_eq!(mac.trip(30 * USD, 25 * USD).expect("trip"), Trip::Under);
    assert_eq!(mac.file(), None);
    assert_eq!(homelab.gate(), None);
}

#[test]
fn a_trip_whose_answer_is_lost_still_has_its_event() {
    let (primary, mac, homelab) = fleet();
    primary.lose_next_swap_answer();
    assert!(matches!(
        mac.trip(30 * USD, 25 * USD).expect("trip"),
        Trip::Tripped(_)
    ));
    assert_eq!(mac.events(), 1);
    assert_eq!(homelab.gate().expect("stopped").source, Source::Ceiling);
}

#[test]
fn a_trip_whose_swap_lands_later_has_its_event() {
    let primary = FakeState::new();
    let mac = Node::new(&primary, "mac").with_deadline(Duration::from_secs(1));
    // The swap, and the re-read after it, both outlast the deadline: each
    // waits until the test drops its sender.
    let (swap_may_land, swap_waits) = std::sync::mpsc::channel::<()>();
    let (read_may_answer, read_waits) = std::sync::mpsc::channel::<()>();
    let again = primary.clone();
    primary.before_next_swap(move || {
        again.after_next_control_read(move || {
            let _ = read_waits.recv(); // the dropped sender's error is the signal
        });
        let _ = swap_waits.recv(); // the dropped sender's error is the signal
    });
    assert!(matches!(
        mac.trip(30 * USD, 25 * USD),
        Err(SwitchError::OutcomeUnknown(_))
    ));
    assert_eq!(mac.events(), 1);
    assert_eq!(mac.file(), None);
    drop((swap_may_land, read_may_answer));
    let homelab = Node::new(&primary, "homelab");
    let landed_by = Instant::now() + Duration::from_secs(10);
    while homelab.gate().is_none() {
        assert!(Instant::now() < landed_by, "the late swap never landed");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_start_never_clears_a_stop_newer_than_the_one_it_read() {
    let (primary, mac, homelab) = fleet();
    let first = write_earlier_stop(&mac.dir, "first");
    mac.switch.share_stop(&mac.dir, &first).expect("shared");
    let peer = Node::new(&primary, "peer");
    primary.before_next_swap(move || {
        peer.stop("newer");
    });
    let started = homelab.start(0, NewCeiling::Keep).expect("start");
    assert_eq!(started.still_stopped.expect("kept").reason, "newer");
    assert_eq!(mac.gate().expect("stopped").reason, "newer");
}

#[test]
fn a_stop_whose_time_no_node_can_read_is_lifted_by_start() {
    let (primary, mac, _) = fleet();
    mac.stop("x");
    let Ok(Shared::Shared(row)) = primary.fleet_control() else {
        panic!("the fake shares its control row");
    };
    let mut settings = row.settings;
    settings.stop.as_mut().expect("the stop").at = i64::MAX;
    primary
        .swap_fleet_control(row.revision, &settings)
        .expect("swapped");
    let started = mac.start(0, NewCeiling::Keep).expect("start");
    assert_eq!(started.still_stopped, None);
    assert_eq!(mac.gate(), None);
}

#[test]
fn a_newer_local_stop_made_while_start_swaps_stays() {
    let (primary, mac, _) = fleet();
    let first = write_earlier_stop(&mac.dir, "first");
    mac.switch.share_stop(&mac.dir, &first).expect("shared");
    let dir = mac.dir.to_path_buf();
    primary.before_next_swap(move || {
        write_person_stop(&dir, "newer");
    });
    let started = mac.start(0, NewCeiling::Keep).expect("start");
    assert_eq!(started.still_stopped.expect("kept").reason, "newer");
    assert_eq!(mac.file().expect("file").reason, "newer");
}

#[test]
fn a_gate_that_mirrors_the_stop_while_start_lifts_it_leaves_no_stop() {
    let (primary, mac, homelab) = fleet();
    mac.stop("x");
    let dir = homelab.dir.to_path_buf();
    let gate = FleetSwitch::new(Arc::new(primary.clone()), Some("homelab".into()));
    primary.before_next_swap(move || {
        gate.stopped(&dir, Mirror::Write);
    });
    let started = homelab.start(0, NewCeiling::Keep).expect("start");
    assert_eq!(started.lifted.expect("lifted").reason, "x");
    assert_eq!(started.still_stopped, None);
    assert_eq!(homelab.file(), None);
}

#[test]
fn a_swap_the_primary_did_not_take_is_said_and_the_stop_stays_alone() {
    let (primary, mac, _) = fleet();
    let stop = mac.stop_locally("x");
    primary.set_degraded(Some("down"));
    assert!(matches!(
        mac.switch.share_stop(&mac.dir, &stop),
        Err(SwitchError::NotTaken(_))
    ));
    assert!(!mac.file().expect("stays").shared);
}

/// Changes the row again before every swap a caller tries.
fn keep_changing(primary: &FakeState, ceiling: i64) {
    let again = primary.clone();
    primary.before_next_swap(move || {
        let peer = FleetSwitch::new(Arc::new(again.clone()), Some("peer".into()));
        let dir = temp_dir("fleet-ceiling-busy");
        start(&peer, &dir, 0, NewCeiling::Today(ceiling)).expect("peer");
        keep_changing(&again, ceiling + 1);
    });
}

#[test]
fn a_row_that_changes_under_every_attempt_is_said() {
    let (primary, mac, _) = fleet();
    let stop = mac.stop_locally("x");
    keep_changing(&primary, 50 * USD);
    assert!(matches!(
        mac.switch.share_stop(&mac.dir, &stop),
        Err(SwitchError::KeptChanging)
    ));
    assert!(!mac.file().expect("stays").shared);
}

#[test]
fn two_budgets_and_no_standing_ceiling_give_one_figure() {
    let (_, mac, homelab) = fleet();
    assert_eq!(
        mac.switch.ceiling(None).expect("none stated"),
        Shared::Shared(None)
    );
    assert_eq!(
        mac.switch.ceiling(Some(25 * USD)).expect("seed"),
        Shared::Shared(Some(25 * USD))
    );
    // The other node reads 25 where it states 100: its caller says so.
    assert_eq!(
        homelab.switch.ceiling(Some(100 * USD)).expect("read"),
        Shared::Shared(Some(25 * USD))
    );
    assert!(matches!(
        homelab.trip(30 * USD, 100 * USD).expect("trip"),
        Trip::Tripped(_)
    ));
}

#[test]
fn a_start_keeps_the_raised_ceiling_and_every_day_replaces_it() {
    let (_, mac, homelab) = fleet();
    mac.start(0, NewCeiling::Today(40 * USD)).expect("raise");
    mac.stop("pause");
    homelab.start(0, NewCeiling::Keep).expect("start");
    homelab.gate();
    let lift = orch::read_lift(&homelab.dir, &orch::today()).expect("mirrored");
    assert_eq!(lift.ceiling_micros, Some(40 * USD));
    mac.start(0, NewCeiling::EveryDay(60 * USD))
        .expect("standing");
    homelab.gate();
    let lift = orch::read_lift(&homelab.dir, &orch::today()).expect("mirrored");
    assert_eq!(lift.ceiling_micros, None);
    assert_eq!(
        homelab.switch.ceiling(Some(USD)).expect("standing"),
        Shared::Shared(Some(60 * USD))
    );
}

#[test]
fn a_local_lift_the_row_does_not_have_is_removed() {
    let (_, mac, _) = fleet();
    let lift = orch::Lift {
        day: orch::today(),
        spend_micros: USD,
        ceiling_micros: None,
    };
    orch::write_lift(&mac.dir, &lift).expect("write");
    mac.gate();
    assert_eq!(orch::read_lift(&mac.dir, &orch::today()), None);
}

#[test]
fn a_stop_while_a_refresh_waits_is_written_at_once_and_stays() {
    let (primary, mac, _) = fleet();
    let old = write_earlier_stop(&mac.dir, "old");
    mac.switch.share_stop(&mac.dir, &old).expect("shared");
    let dir = mac.dir.to_path_buf();
    // Runs while the refresh waits for its read, and takes the lock: held
    // there, it would fail.
    primary.after_next_control_read(move || {
        write_person_stop(&dir, "new");
    });
    assert_eq!(mac.gate().expect("stopped").reason, "new");
    assert_eq!(mac.file().expect("file").reason, "new");
}

#[test]
fn a_stop_whose_mark_was_lost_is_lifted_on_both_by_a_peers_start() {
    let (_, mac, homelab) = fleet();
    let stop = mac.stop_locally("killed after the swap");
    mac.switch.share_stop(&mac.dir, &stop).expect("swapped");
    // The mark is lost: the file is as `stop` first wrote it.
    orch::write_stop(&mac.dir, &stop).expect("unmark");
    assert!(mac.gate().expect("stopped").shared, "a refresh marks it");
    homelab.start(0, NewCeiling::Keep).expect("start");
    assert_eq!(homelab.gate(), None);
    assert_eq!(mac.gate(), None);
}
