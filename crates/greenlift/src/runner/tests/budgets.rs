// -- the four budgets (ADR-0010, SPEC §9-§11, §23) ---------------------------
//
// work, admission wait, disk wait and total; each ends the run under its own
// name, and a wait never spends work. The clock arithmetic is tested on
// `Budgets` itself with a clock the test moves (`policy::budgets`); these
// tests drive whole runs.

use super::engine::budget_limits;
use super::*;
use greenlift_routing::route::BudgetCause;

/// A gate whose only agent seat another tab holds, so this run queues.
fn gate_with_the_seat_taken() -> greenlift_admission::admission::LocalGate {
    let gate = greenlift_admission::admission::LocalGate::new(
        ConcurrencyLimits {
            max_active_agents: Some(1),
            ..ConcurrencyLimits::default()
        },
        greenlift_ledger::now_rfc3339,
    );
    gate.register_run(&RunRegistration {
        run_id: "other-run".into(),
        session_id: "other-tab".into(),
        budget_micros: None,
        max_agents: None,
        max_depth: None,
    })
    .expect("register");
    assert_eq!(
        gate.admit(&DispatchRequest {
            disk: None,
            dispatch_id: "other-dispatch".into(),
            run_id: "other-run".into(),
            session_id: "other-tab".into(),
            parent_dispatch: None,
            depth: 0,
            resource: ResourceClass::ModelWork,
            reserve_micros: 0,
            source: DispatchSource::ManagedRun,
            caller_agent_id: None,
            weight: 1,
        })
        .expect("admit"),
        Decision::Granted
    );
    gate
}

/// A worker that edits nothing and takes `millis` doing it: its check
/// fails, so the machine wants a repair, and the work budget is what
/// stops it.
fn slow_idle_worker(millis: u64) -> MockBackend {
    MockBackend::new(move |spec| {
        if spec.prompt.contains("semantic reviewer") {
            return MockOutcome {
                result_text: Some("FINDINGS: none".into()),
                exit_code: Some(0),
                ..Default::default()
            };
        }
        std::thread::sleep(Duration::from_millis(millis));
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    })
}

#[test]
fn a_queue_that_outlasts_the_admission_wait_blocks_with_its_own_name() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let mut machine = fixture.machine_for(&repo);
    machine.resources.admission_wait_seconds = Some(1);
    let gate = gate_with_the_seat_taken();
    let outcome = fixture.execute_managed(
        &fixture.contract(Review::Off),
        &repo,
        &machine,
        &conditional_worker(""),
        &gate,
    );
    assert!(
        matches!(
            &outcome.terminal,
            Terminal::BlockedBy {
                reason: Reason::AdmissionWaitExhausted,
                ..
            }
        ),
        "{outcome:?}"
    );
    assert_eq!(outcome.state(), State::Blocked);
}

#[test]
fn a_queue_does_not_spend_the_work_budget() {
    // The work budget (one second) is shorter than the wait, yet the run
    // ends on the wait budget: the queue was never charged to work.
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let mut machine = fixture.machine_for(&repo);
    machine.resources.admission_wait_seconds = Some(2);
    let gate = gate_with_the_seat_taken();
    let mut contract = fixture.contract(Review::Off);
    contract.limits.wall_seconds = Some(1);
    let outcome =
        fixture.execute_managed(&contract, &repo, &machine, &conditional_worker(""), &gate);
    assert!(
        matches!(
            &outcome.terminal,
            Terminal::BlockedBy {
                reason: Reason::AdmissionWaitExhausted,
                ..
            }
        ),
        "a one second work budget outlived by a two second queue: {outcome:?}"
    );
}

#[test]
fn the_total_ends_a_queued_run_before_its_wait_budget_does() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let mut machine = fixture.machine_for(&repo);
    machine.resources.admission_wait_seconds = Some(600);
    let gate = gate_with_the_seat_taken();
    let mut contract = fixture.contract(Review::Off);
    contract.limits.total_seconds = Some(1);
    let outcome =
        fixture.execute_managed(&contract, &repo, &machine, &conditional_worker(""), &gate);
    assert!(
        matches!(&outcome.terminal, Terminal::BudgetExhausted { detail, .. } if detail.contains("total")),
        "{outcome:?}"
    );
}

#[test]
fn wall_seconds_caps_the_work_and_nothing_else() {
    // A worker that takes longer than `wall_seconds` and leaves its check
    // red: the repair is refused because the work budget is spent, while
    // the total (the default) has hours left.
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let mut contract = fixture.contract(Review::Off);
    contract.limits.wall_seconds = Some(1);
    // The repair floor is what would extend it; off, the refusal stays.
    let mut repo = repo;
    repo.execution.min_repair_seconds = 0;
    let outcome = fixture.execute(&contract, &repo, &slow_idle_worker(1_200));
    assert!(
        matches!(&outcome.terminal, Terminal::BudgetExhausted { detail, .. } if detail.contains("work budget")),
        "{outcome:?}"
    );
    let events = std::fs::read_to_string(
        fixture
            .artifacts
            .join(outcome.run_id.as_str())
            .join("events.jsonl"),
    )
    .unwrap_or_default();
    assert!(!events.contains("\"limit\":\"total\""), "{events}");
}

// The wall-time floor of a repair or an escalation.
//
// These runs move a scripted ledger clock instead of sleeping: the budgets
// read the ledger's clock (`LedgerBudgetClock`), so a worker that "takes 80
// seconds" only adds 80 to the skew and the test spends no real time.

/// A ledger clock the test moves: by `skew` seconds, and by a further number
/// of seconds once a marker file exists (a check creates it, so time passes
/// while the check runs, which no in-process call can do).
struct SkewClock {
    skew: Arc<std::sync::atomic::AtomicI64>,
    after_marker: Option<(PathBuf, i64)>,
}

impl greenlift_ledger::Clock for SkewClock {
    fn now_rfc3339(&self) -> String {
        let base = chrono::DateTime::parse_from_rfc3339("2026-09-20T12:00:00+00:00")
            .expect("a fixed instant");
        let marked = self
            .after_marker
            .as_ref()
            .filter(|(marker, _)| marker.exists())
            .map_or(0, |(_, seconds)| *seconds);
        (base + chrono::Duration::seconds(self.skew.load(Ordering::SeqCst) + marked)).to_rfc3339()
    }
}

/// A fixture on a skewable clock.
fn skewed_fixture() -> (Fixture, Arc<std::sync::atomic::AtomicI64>) {
    let skew = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let fixture = Fixture::with_clock(Box::new(SkewClock {
        skew: Arc::clone(&skew),
        after_marker: None,
    }));
    (fixture, skew)
}

/// A worker that moves the clock by `steps[n]` seconds on its nth launch,
/// records the wall time it was launched with, and fixes the tree on launch
/// number `fixes_on` (counted from 1).
fn skewing_worker(
    skew: Arc<std::sync::atomic::AtomicI64>,
    steps: Vec<i64>,
    fixes_on: usize,
) -> (MockBackend, Arc<std::sync::Mutex<Vec<Duration>>>) {
    let walls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = Arc::clone(&walls);
    let launches = std::sync::atomic::AtomicUsize::new(0);
    let backend = MockBackend::new(move |spec| {
        let nth = launches.fetch_add(1, Ordering::SeqCst);
        record
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(spec.wall_timeout);
        skew.fetch_add(steps.get(nth).copied().unwrap_or(0), Ordering::SeqCst);
        if nth + 1 == fixes_on {
            std::fs::remove_file(spec.work_dir.join("src/main.rs"))
                .expect("the worker removes the file its check fails on");
        } else {
            // A different change each time, or the machine ends the run on
            // the same failure over an unchanged candidate.
            std::fs::write(spec.work_dir.join(format!("src/try-{nth}.txt")), "try\n")
                .expect("the worker writes its attempt's change");
        }
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    (backend, walls)
}

/// The `worker_dispatched` details of a run, in order.
fn dispatched_details(fixture: &Fixture, outcome: &RunOutcome) -> Vec<serde_json::Value> {
    fixture
        .ledger
        .transitions(&outcome.run_id)
        .expect("transitions")
        .into_iter()
        .filter(|t| t.reason == Reason::WorkerDispatched.as_str())
        .map(|t| t.detail.unwrap_or_default())
        .collect()
}

fn extension_of(detail: &serde_json::Value) -> Option<u64> {
    detail.get("work_extended_s").and_then(|v| v.as_u64())
}

/// A repo policy with a 100 s work budget, floors of 60 s (repair) and 70 s
/// (escalation).
fn floored_repo(fixture: &Fixture) -> RepoPolicy {
    floored_repo_checking(fixture, main_gone_check())
}

fn floored_repo_checking(fixture: &Fixture, check: CommandSpec) -> RepoPolicy {
    let mut repo = fixture.repo_policy(vec![check], 3);
    repo.execution.max_wall_seconds = 100;
    repo.execution.min_repair_seconds = 60;
    repo.execution.min_escalation_seconds = 70;
    repo
}

/// A ledger clock on which the host can sleep: `skew` moves every scale,
/// `asleep` is the part of it the awake scale does not count.
struct SleepingClock {
    skew: Arc<std::sync::atomic::AtomicI64>,
    asleep: Arc<std::sync::atomic::AtomicI64>,
}

impl greenlift_ledger::Clock for SleepingClock {
    fn now_rfc3339(&self) -> String {
        let base = chrono::DateTime::parse_from_rfc3339("2026-09-20T12:00:00+00:00")
            .expect("a fixed instant");
        (base + chrono::Duration::seconds(self.skew.load(Ordering::SeqCst))).to_rfc3339()
    }

    fn awake_millis(&self) -> i64 {
        (self.skew.load(Ordering::SeqCst) - self.asleep.load(Ordering::SeqCst)) * 1000
    }

    fn continuous_millis(&self) -> i64 {
        self.skew.load(Ordering::SeqCst) * 1000
    }
}

/// A run whose one worker takes `elapsed` seconds on the ledger's clock, of
/// which the host slept `slept`, against a 100 s work budget and no repair
/// floor; the check stays red, so the work budget refuses the repair.
fn work_stop_after(elapsed: i64, slept: i64) -> RunOutcome {
    let skew = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let asleep = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let fixture = Fixture::with_clock(Box::new(SleepingClock {
        skew: Arc::clone(&skew),
        asleep: Arc::clone(&asleep),
    }));
    let mut repo = floored_repo(&fixture);
    repo.execution.min_repair_seconds = 0;
    let backend = MockBackend::new(move |spec| {
        skew.fetch_add(elapsed, Ordering::SeqCst);
        asleep.fetch_add(slept, Ordering::SeqCst);
        std::fs::write(spec.work_dir.join("src/try.txt"), "try\n")
            .expect("the worker writes its attempt's change");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    fixture.execute(&fixture.contract(Review::Off), &repo, &backend)
}

#[test]
fn a_work_stop_after_a_host_suspend_names_the_suspend() {
    // 120 s awake, over the 100 s budget, and 120 s of sleep besides.
    let outcome = work_stop_after(240, 120);
    let Terminal::BudgetExhausted { detail, cause } = &outcome.terminal else {
        panic!("{outcome:?}");
    };
    let BudgetCause::Work { suspended_ms } = cause else {
        panic!("{outcome:?}");
    };
    assert!(*suspended_ms >= 60_000, "{suspended_ms}");
    assert!(detail.contains("host suspended 2 min"), "{detail}");
}

#[test]
fn a_host_suspend_alone_is_not_a_work_stop() {
    // 120 s of wall time, all of it asleep: the work budget is untouched, so
    // the run ends on its red check, not on `wall_clock`.
    let outcome = work_stop_after(120, 120);
    assert!(
        matches!(&outcome.terminal, Terminal::Failed { .. }),
        "{outcome:?}"
    );
}

#[test]
fn a_work_stop_with_no_suspend_reports_none() {
    let outcome = work_stop_after(120, 0);
    assert!(
        matches!(
            &outcome.terminal,
            Terminal::BudgetExhausted {
                cause: BudgetCause::Work { suspended_ms: 0 },
                ..
            }
        ),
        "{outcome:?}"
    );
}

#[test]
fn a_skew_clock_work_stop_reports_no_suspend() {
    let (fixture, skew) = skewed_fixture();
    let mut repo = floored_repo(&fixture);
    repo.execution.min_repair_seconds = 0;
    let (backend, _walls) = skewing_worker(skew, vec![120, 0], 99);
    let outcome = fixture.execute(&fixture.contract(Review::Off), &repo, &backend);
    assert!(
        matches!(
            &outcome.terminal,
            Terminal::BudgetExhausted {
                cause: BudgetCause::Work { suspended_ms: 0 },
                ..
            }
        ),
        "{outcome:?}"
    );
}

/// A decomposed run of packages `a` and `b` on a clock the host can sleep
/// on: package `a`'s worker takes `a_secs` (of which `a_slept` asleep),
/// package `b`'s takes `b_secs` and sleeps not at all.
fn decomposed_run_on_a_sleeping_clock(
    contract_limits: impl FnOnce(&mut TaskContract),
    a_secs: i64,
    a_slept: i64,
    b_secs: i64,
) -> RunOutcome {
    let skew = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let asleep = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let fixture = Fixture::with_clock(Box::new(SleepingClock {
        skew: Arc::clone(&skew),
        asleep: Arc::clone(&asleep),
    }));
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = MockBackend::new(move |spec| {
        let (name, secs, slept) = if spec.prompt.contains("work package `a`") {
            ("a", a_secs, a_slept)
        } else {
            ("b", b_secs, 0)
        };
        skew.fetch_add(secs, Ordering::SeqCst);
        asleep.fetch_add(slept, Ordering::SeqCst);
        std::fs::create_dir_all(spec.work_dir.join(format!("src/{name}"))).expect("mkdir");
        std::fs::write(spec.work_dir.join(format!("src/{name}/lib.rs")), "").expect("write");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let mut contract = decomposed_contract(&fixture, plan_json(false));
    contract_limits(&mut contract);
    fixture.execute(&contract, &repo, &backend)
}

#[test]
fn a_package_stop_under_the_roots_total_is_a_total_stop_not_the_arms_work() {
    let outcome = decomposed_run_on_a_sleeping_clock(
        |contract| contract.limits.total_seconds = Some(100),
        200,
        0,
        0,
    );
    assert!(
        matches!(
            &outcome.terminal,
            Terminal::BudgetExhausted {
                cause: BudgetCause::Total,
                ..
            }
        ),
        "{outcome:?}"
    );
}

#[test]
fn a_total_stop_after_a_host_suspend_names_the_suspend() {
    // 50 s awake and 150 s asleep: the work budget is untouched, the total is not.
    let outcome = decomposed_run_on_a_sleeping_clock(
        |contract| contract.limits.total_seconds = Some(100),
        200,
        150,
        0,
    );
    let Terminal::BudgetExhausted { detail, cause } = &outcome.terminal else {
        panic!("{outcome:?}");
    };
    assert_eq!(*cause, BudgetCause::Total, "{outcome:?}");
    assert!(detail.contains("host suspended 2 min"), "{detail}");
}

#[test]
fn a_total_spent_by_one_package_stops_the_next_as_a_total_stop() {
    let outcome = decomposed_run_on_a_sleeping_clock(
        |contract| contract.limits.total_seconds = Some(100),
        100,
        0,
        0,
    );
    assert!(
        matches!(
            &outcome.terminal,
            Terminal::BudgetExhausted {
                cause: BudgetCause::Total,
                ..
            }
        ),
        "{outcome:?}"
    );
}

#[test]
fn a_package_run_out_of_the_roots_work_budget_is_the_arms_work_stop() {
    let outcome = decomposed_run_on_a_sleeping_clock(
        |contract| contract.limits.wall_seconds = Some(100),
        10,
        0,
        200,
    );
    assert!(
        matches!(
            &outcome.terminal,
            Terminal::BudgetExhausted {
                cause: BudgetCause::Work { suspended_ms: 0 },
                detail,
            } if detail.contains("spent by this package: ")
        ),
        "{outcome:?}"
    );
}

#[test]
fn a_package_inherits_the_roots_suspend_so_far() {
    let outcome = decomposed_run_on_a_sleeping_clock(|_| {}, 150, 150, 3000);
    let Terminal::BudgetExhausted {
        cause: BudgetCause::Work { suspended_ms },
        ..
    } = &outcome.terminal
    else {
        panic!("{outcome:?}");
    };
    assert!(
        *suspended_ms >= 150_000,
        "package b slept not at all, the root's {suspended_ms} ms of sleep carries"
    );
}

#[test]
fn a_repair_after_a_slow_first_attempt_is_extended_to_its_floor() {
    let (fixture, skew) = skewed_fixture();
    let repo = floored_repo(&fixture);
    let (backend, walls) = skewing_worker(skew, vec![80, 0], 2);
    let outcome = fixture.execute(&fixture.contract(Review::Off), &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    let walls = walls.lock().unwrap().clone();
    assert_eq!(walls.len(), 2);
    assert!(
        walls[1] >= Duration::from_secs(60),
        "20 s of work were left, the floor is 60 s: {:?}",
        walls[1]
    );
    let details = dispatched_details(&fixture, &outcome);
    assert_eq!(
        extension_of(&details[0]),
        None,
        "the initial attempt is never extended"
    );
    assert_eq!(extension_of(&details[1]), Some(40));
    let sentence = details[1]["detail"].as_str().expect("a detail sentence");
    assert!(sentence.contains("min_repair_seconds"), "{sentence}");
}

#[test]
fn a_repair_whose_floor_exceeds_the_total_is_not_launched() {
    let (fixture, skew) = skewed_fixture();
    let repo = floored_repo(&fixture);
    let (backend, walls) = skewing_worker(skew, vec![80, 0], 99);
    let mut contract = fixture.contract(Review::Off);
    contract.limits.total_seconds = Some(90);
    let outcome = fixture.execute(&contract, &repo, &backend);
    let Terminal::BudgetExhausted { detail, .. } = &outcome.terminal else {
        panic!("{outcome:?}");
    };
    assert!(detail.contains("limits.total_seconds"), "{detail}");
    assert!(detail.contains("min_repair_seconds"), "{detail}");
    assert_eq!(walls.lock().unwrap().len(), 1, "no repair worker ran");
    assert_eq!(dispatched_details(&fixture, &outcome).len(), 1);
    assert_eq!(
        fixture
            .ledger
            .dispatch_count(&outcome.run_id)
            .expect("count"),
        1
    );
    assert_eq!(
        fixture
            .ledger
            .attempt_count(&outcome.run_id)
            .expect("count"),
        1,
        "the refused repair left no attempt row"
    );
    let refusal = fixture
        .ledger
        .transitions(&outcome.run_id)
        .expect("transitions")
        .into_iter()
        .find(|t| t.reason == Reason::LimitReached.as_str())
        .and_then(|t| t.detail)
        .expect("the refusal is recorded");
    assert_eq!(refusal["limit"], "total");
    assert_eq!(refusal["cause"], "repair_floor_exceeds_total");
}

#[test]
fn a_floor_of_zero_leaves_the_repair_the_remainder() {
    let (fixture, skew) = skewed_fixture();
    let mut repo = floored_repo(&fixture);
    repo.execution.min_repair_seconds = 0;
    let (backend, walls) = skewing_worker(skew, vec![80, 0], 2);
    let outcome = fixture.execute(&fixture.contract(Review::Off), &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    assert_eq!(walls.lock().unwrap()[1], Duration::from_secs(20));
    assert!(dispatched_details(&fixture, &outcome)
        .iter()
        .all(|detail| extension_of(detail).is_none()));
}

#[test]
fn an_initial_attempt_is_never_extended() {
    let (fixture, skew) = skewed_fixture();
    let mut repo = floored_repo(&fixture);
    repo.execution.min_repair_seconds = 100;
    repo.execution.min_escalation_seconds = 100;
    let (backend, walls) = skewing_worker(skew, vec![0], 1);
    let outcome = fixture.execute(&fixture.contract(Review::Off), &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    assert_eq!(
        walls.lock().unwrap().clone(),
        vec![Duration::from_secs(100)]
    );
    let details = dispatched_details(&fixture, &outcome);
    assert_eq!(details.len(), 1);
    assert_eq!(extension_of(&details[0]), None);
}

#[test]
fn an_escalation_is_extended_to_its_own_floor() {
    let (fixture, skew) = skewed_fixture();
    let mut repo = floored_repo(&fixture);
    repo.execution.min_repair_seconds = 10;
    let (backend, walls) = skewing_worker(skew, vec![50, 30, 0], 3);
    let outcome = fixture.execute(&fixture.contract(Review::Off), &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    let details = dispatched_details(&fixture, &outcome);
    assert_eq!(details.len(), 3);
    assert_eq!(details[2]["kind"], "escalation");
    assert_eq!(
        extension_of(&details[1]),
        None,
        "50 s left cover the 10 s repair floor"
    );
    assert_eq!(extension_of(&details[2]), Some(50));
    let sentence = details[2]["detail"].as_str().expect("a detail sentence");
    assert!(sentence.contains("min_escalation_seconds"), "{sentence}");
    assert!(walls.lock().unwrap()[2] >= Duration::from_secs(70));
}

/// A gate that leaves the first model-work request queued once, then grants
/// it after the ledger clock has moved `jump_seconds`: the queue wait is
/// charged only when the grant lands, so it spends the admission budget
/// without the queue loop ending the run first.
struct LateGrantGate {
    inner: greenlift_admission::admission::LocalGate,
    skew: Arc<std::sync::atomic::AtomicI64>,
    jump_seconds: i64,
    /// The model-work request (from 0) at which the clock jumps.
    jump_on: usize,
    model_work_requests: std::sync::atomic::AtomicUsize,
}

impl Gate for LateGrantGate {
    fn register_run(&self, registration: &RunRegistration) -> Result<(), GateError> {
        self.inner.register_run(registration)
    }
    fn admit(&self, request: &DispatchRequest) -> Result<Decision, GateError> {
        if request.resource == ResourceClass::ModelWork {
            let nth = self.model_work_requests.fetch_add(1, Ordering::SeqCst);
            if nth == self.jump_on {
                self.skew.fetch_add(self.jump_seconds, Ordering::SeqCst);
            }
            if nth == 0 {
                return Ok(Decision::Queued { position: 1 });
            }
        }
        self.inner.admit(request)
    }
    fn bind(
        &self,
        dispatch_id: &str,
        agent_id: Option<&str>,
        pid: Option<u32>,
    ) -> Result<greenlift_admission::admission::BindOutcome, GateError> {
        self.inner.bind(dispatch_id, agent_id, pid)
    }
    fn bind_group(
        &self,
        dispatch_id: &str,
        runner: u32,
        pgid: u32,
    ) -> Result<greenlift_admission::admission::BindOutcome, GateError> {
        self.inner.bind_group(dispatch_id, runner, pgid)
    }
    fn heartbeat(
        &self,
        dispatch_id: &str,
    ) -> Result<greenlift_admission::admission::HeartbeatStatus, GateError> {
        self.inner.heartbeat(dispatch_id)
    }
    fn mark_waiting(
        &self,
        dispatch_id: &str,
    ) -> Result<greenlift_admission::admission::WaitOutcome, GateError> {
        self.inner.mark_waiting(dispatch_id)
    }
    fn resume(
        &self,
        dispatch_id: &str,
    ) -> Result<greenlift_admission::admission::ResumeOutcome, GateError> {
        self.inner.resume(dispatch_id)
    }
    fn release(
        &self,
        dispatch_id: &str,
    ) -> Result<greenlift_admission::admission::LifecycleOutcome, GateError> {
        self.inner.release(dispatch_id)
    }
    fn settle(
        &self,
        dispatch_id: &str,
        spent_micros: Option<i64>,
    ) -> Result<greenlift_admission::admission::LifecycleOutcome, GateError> {
        self.inner.settle(dispatch_id, spent_micros)
    }
    fn withdraw(
        &self,
        dispatch_id: &str,
    ) -> Result<greenlift_admission::admission::WithdrawOutcome, GateError> {
        self.inner.withdraw(dispatch_id)
    }
    fn acquire_write(
        &self,
        dispatch_id: &str,
        worktree: &str,
    ) -> Result<WriteLeaseOutcome, GateError> {
        self.inner.acquire_write(dispatch_id, worktree)
    }
    fn release_write(
        &self,
        dispatch_id: &str,
        worktree: &str,
    ) -> Result<ReleaseWriteOutcome, GateError> {
        self.inner.release_write(dispatch_id, worktree)
    }
    fn write_lease_holder(&self, worktree: &str) -> Result<Option<String>, GateError> {
        self.inner.write_lease_holder(worktree)
    }
    fn run_cancelled(&self, run_id: &str) -> Result<bool, GateError> {
        self.inner.run_cancelled(run_id)
    }
    fn enforcement(&self) -> greenlift_admission::admission::Enforcement {
        self.inner.enforcement()
    }
}

#[test]
fn a_queued_worker_is_launched_with_no_more_than_the_total_has_left() {
    let (fixture, skew) = skewed_fixture();
    let repo = floored_repo(&fixture);
    let machine = fixture.machine_for(&repo);
    let gate = LateGrantGate {
        inner: greenlift_admission::admission::LocalGate::new(
            ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        ),
        skew: Arc::clone(&skew),
        jump_seconds: 80,
        jump_on: 1,
        model_work_requests: std::sync::atomic::AtomicUsize::new(0),
    };
    let (backend, walls) = skewing_worker(skew, vec![0], 1);
    let mut contract = fixture.contract(Review::Off);
    contract.limits.total_seconds = Some(150);
    let outcome = fixture.execute_managed(&contract, &repo, &machine, &backend, &gate);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    let walls = walls.lock().unwrap().clone();
    assert_eq!(
        walls,
        vec![Duration::from_secs(70)],
        "the 80 s queue left 70 s of the 150 s total; the work budget alone says 100 s"
    );
}

/// The queue cut applies to workers only: a reviewer launched through the
/// gate with less of the total left than `REVIEW_MIN_WALL` still gets that
/// floor (review/engine.rs), as it did before the cut existed.
#[test]
fn a_gated_reviewer_keeps_its_own_floor_when_the_total_is_low() {
    let (fixture, skew) = skewed_fixture();
    let repo = floored_repo(&fixture);
    let machine = fixture.machine_for(&repo);
    let gate = greenlift_admission::admission::LocalGate::new(
        ConcurrencyLimits::default(),
        greenlift_ledger::now_rfc3339,
    );
    let review_walls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = Arc::clone(&review_walls);
    let backend = MockBackend::new(move |spec| {
        if spec.prompt.contains("semantic reviewer") {
            record
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(spec.wall_timeout);
            return MockOutcome {
                result_text: Some("FINDINGS: none".into()),
                exit_code: Some(0),
                usage: Some(usage(100)),
                ..Default::default()
            };
        }
        // The worker fixes the tree and takes 90 s of the 150 s total.
        skew.fetch_add(90, Ordering::SeqCst);
        std::fs::remove_file(spec.work_dir.join("src/main.rs"))
            .expect("the worker removes the file its check fails on");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let mut contract = fixture.contract(Review::Required);
    contract.limits.total_seconds = Some(150);
    let outcome = fixture.execute_managed(&contract, &repo, &machine, &backend, &gate);
    let walls = review_walls.lock().unwrap().clone();
    assert!(!walls.is_empty(), "a reviewer was launched: {outcome:?}");
    assert!(
        walls
            .iter()
            .all(|wall| *wall >= super::super::review::REVIEW_MIN_WALL),
        "the reviewer keeps its floor although the total had under 60 s left: {walls:?}"
    );
}

#[test]
fn a_spent_admission_wait_blocks_the_repair_even_though_the_total_covers_its_floor() {
    // The first attempt queued 100 s (budget 60 s) and then worked 120 s
    // (budget 100 s): work and the admission wait are both spent, the total
    // (baseline + work + waits, thousands of seconds) covers the 60 s floor.
    // The floor must not turn the spent wait budget into a launch.
    // Work is spent while the first check runs (the marker file moves the
    // clock): a worker that spent it would leave the check no time, and a
    // timed-out check ends the run on the budget before any repair is asked.
    // Real time: only the queue loop's own poll sleep.
    let skew = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let marker = greenlift_core::test_support::temp_dir("floor-marker").join("check-ran");
    let fixture = Fixture::with_clock(Box::new(SkewClock {
        skew: Arc::clone(&skew),
        after_marker: Some((marker.clone(), 120)),
    }));
    let repo = floored_repo_checking(
        &fixture,
        CommandSpec {
            argv: vec![
                "sh".into(),
                "-c".into(),
                format!("touch '{}'; test ! -f src/main.rs", marker.display()),
            ],
            ..main_gone_check()
        },
    );
    let mut machine = fixture.machine_for(&repo);
    machine.resources.admission_wait_seconds = Some(60);
    let gate = LateGrantGate {
        inner: greenlift_admission::admission::LocalGate::new(
            ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        ),
        skew: Arc::clone(&skew),
        jump_seconds: 100,
        jump_on: 1,
        model_work_requests: std::sync::atomic::AtomicUsize::new(0),
    };
    let (backend, walls) = skewing_worker(skew, vec![0], 99);
    let outcome = fixture.execute_managed(
        &fixture.contract(Review::Off),
        &repo,
        &machine,
        &backend,
        &gate,
    );
    assert!(
        matches!(
            &outcome.terminal,
            Terminal::BlockedBy {
                reason: Reason::AdmissionWaitExhausted,
                ..
            }
        ),
        "{outcome:?}"
    );
    assert_eq!(walls.lock().unwrap().len(), 1, "no repair worker ran");
    assert_eq!(dispatched_details(&fixture, &outcome).len(), 1);
}

#[test]
fn the_verification_of_an_extended_repair_is_clipped_to_what_the_budgets_have_left() {
    // Work 100 s: the first attempt takes 80, the repair is extended by 40
    // (work 140 s) and takes 50, so 10 s are left for its verification, which
    // the 30 s check is clipped to.
    let (fixture, skew) = skewed_fixture();
    let repo = floored_repo(&fixture);
    let (backend, _walls) = skewing_worker(skew, vec![80, 50], 2);
    let outcome = fixture.execute(&fixture.contract(Review::Off), &repo, &backend);
    let Terminal::Accepted(receipt) = &outcome.terminal else {
        panic!("{outcome:?}");
    };
    let receipt = serde_json::to_value(receipt).expect("receipt json");
    let check = &receipt["verification"]["checks"][0];
    assert_eq!(check["applied_limit_ms"], 10_000, "{check}");
    assert_eq!(check["clipped"], true, "{check}");
}

#[test]
fn a_short_wall_still_extends_a_repair_to_its_floor() {
    // The sibling of `wall_seconds_caps_the_work_and_nothing_else`: with the
    // floor on (default), `limits.wall_seconds = 2` caps the floor at 2 s; 1 s
    // is left after the first attempt, so the repair is extended by 1 s
    // instead of being refused.
    let (fixture, skew) = skewed_fixture();
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let mut contract = fixture.contract(Review::Off);
    contract.limits.wall_seconds = Some(2);
    let (backend, walls) = skewing_worker(skew, vec![1, 0], 2);
    let outcome = fixture.execute(&contract, &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    let details = dispatched_details(&fixture, &outcome);
    assert_eq!(extension_of(&details[1]), Some(1), "{details:?}");
    assert!(walls.lock().unwrap()[1] >= Duration::from_secs(1));
}

#[test]
fn total_seconds_caps_the_run_end_to_end() {
    // The same worker with a generous work budget and a one second total:
    // the run ends on the total, not on work.
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let mut contract = fixture.contract(Review::Off);
    contract.limits.total_seconds = Some(1);
    let outcome = fixture.execute(&contract, &repo, &slow_idle_worker(1_200));
    assert!(
        matches!(&outcome.terminal, Terminal::BudgetExhausted { detail, .. } if detail.contains("total")),
        "{outcome:?}"
    );
}

#[test]
fn a_base_check_cut_off_by_the_total_ends_on_the_total() {
    // The check's own limit is far away; the one second total clips it.
    // The total ended it, so the run ends on the total, not as a base
    // that gave no verdict (#329). A check cut off by its own limit stays
    // `baseline_unrunnable`
    // (`a_baseline_check_the_wall_clock_kills_is_unrunnable_not_failed`).
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(
        vec![CommandSpec {
            argv: vec!["sh".into(), "-c".into(), "sleep 5".into()],
            ..passing_check()
        }],
        3,
    );
    let mut contract = fixture.contract(Review::Off);
    contract.limits.total_seconds = Some(1);
    let outcome = fixture.execute(&contract, &repo, &conditional_worker(""));
    assert!(
        matches!(&outcome.terminal, Terminal::BudgetExhausted { detail, .. } if detail.contains("total")),
        "{outcome:?}"
    );
}

/// A setup that sleeps past any total on its `slow_from`th run (1-based) and
/// is instant before that, counting its runs in `counter`.
fn setup_slow_from(counter: &std::path::Path, slow_from: u32) -> CommandSpec {
    sh(&format!(
        "echo run >> '{p}'; if [ \"$(wc -l < '{p}')\" -ge {slow_from} ]; then sleep 60; fi",
        p = counter.display()
    ))
}

#[test]
fn a_base_setup_step_cut_off_by_the_total_ends_on_the_total() {
    // The setup runs three times: the task tree's, the candidate's, then the
    // base's on demand, which is the one that sleeps; the total is long enough
    // for the first two to finish, so only the base's setup is clipped.
    let fixture = Fixture::new();
    let runs = fixture.artifacts.join("setup-runs");
    let mut repo =
        fixture.repo_policy_with_setup(vec![setup_slow_from(&runs, 3)], vec![sh("exit 1")], 3);
    repo.execution.min_repair_seconds = 0;
    let mut contract = fixture.contract(Review::Off);
    contract.limits.total_seconds = Some(8);
    let launches = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let outcome = fixture.execute(&contract, &repo, &changing_worker(launches));
    assert!(
        matches!(&outcome.terminal, Terminal::BudgetExhausted { detail, .. } if detail.contains("total")),
        "{outcome:?}"
    );
    let logs = fixture.artifacts.join(outcome.run_id.as_str()).join("logs");
    assert!(
        logs.join("base-setup0.log").exists(),
        "the base's setup was the cut step"
    );
    assert!(
        logs.join("attempt1-setup0.log").exists(),
        "the candidate's setup finished"
    );
}

#[test]
fn a_task_worktree_setup_step_cut_off_by_the_total_ends_on_the_total() {
    let fixture = Fixture::new();
    let runs = fixture.artifacts.join("setup-runs");
    let repo =
        fixture.repo_policy_with_setup(vec![setup_slow_from(&runs, 1)], vec![main_gone_check()], 3);
    let mut contract = fixture.contract(Review::Off);
    contract.limits.total_seconds = Some(1);
    let outcome = fixture.execute(&contract, &repo, &conditional_worker(""));
    assert!(
        matches!(&outcome.terminal, Terminal::BudgetExhausted { detail, .. } if detail.contains("total")),
        "{outcome:?}"
    );
    assert_eq!(
        fixture
            .ledger
            .dispatch_count(&outcome.run_id)
            .expect("count"),
        0,
        "no worker launched"
    );
}

#[test]
fn a_candidate_setup_step_cut_off_by_the_total_ends_on_the_total() {
    // Fast at the task tree, slow at the candidate.
    let fixture = Fixture::new();
    let runs = fixture.artifacts.join("setup-runs");
    let repo =
        fixture.repo_policy_with_setup(vec![setup_slow_from(&runs, 2)], vec![main_gone_check()], 3);
    let mut contract = fixture.contract(Review::Off);
    contract.limits.total_seconds = Some(8);
    let outcome = fixture.execute(&contract, &repo, &conditional_worker(""));
    assert!(
        matches!(&outcome.terminal, Terminal::BudgetExhausted { detail, .. } if detail.contains("total")),
        "{outcome:?}"
    );
    // The attempt closes blocked with its candidate kept.
    let endings = fixture
        .ledger
        .attempt_endings(&outcome.run_id)
        .expect("attempts");
    let (index, ended, sha) = endings.first().cloned().expect("an attempt ran");
    assert_eq!(
        (index, ended.as_str()),
        (1, State::Blocked.as_str()),
        "{endings:?}"
    );
    assert!(sha.is_some(), "the candidate is kept: {endings:?}");
}

/// An engine for a run already on record and `running`, handed to `then`.
fn with_running_engine<R>(fixture: &Fixture, then: impl FnOnce(&mut RunEngine<'_>) -> R) -> R {
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let machine = fixture.machine_for(&repo);
    let contract = fixture.contract(Review::Off);
    let backend = conditional_worker("");
    let resolver = |_: &str, _: Option<&str>| GreentopoVerdict::Active {
        adr: "ADR-0001".into(),
        choice: None,
        reason: None,
    };
    let config = RunConfig {
        workspace: greenlift_admission::workspace::reuse::Workspace::Isolated,
        tier_cap: None,
        repo_dir: &fixture.repo,
        contract: &contract,
        repo_policy: &repo,
        machine: &machine,
        ledger: &fixture.ledger,
        ids: &fixture.ids,
        home: &fixture.home,
        backend: &backend,
        git: &greenlift_admission::workspace::SystemGit,
        hooks: &greenlift_verify::verify::FixedInventory(None),
        attest: &greenlift_verify::verify::FixedAttest::default(),
        artifacts_dir: fixture.artifacts.clone(),
        greentopo_resolver: &resolver,
        predictor: None,
        gate: None,
        session_id: "test-session".into(),
        heartbeat_every: Duration::from_millis(50),
        settle_retry_pause: Duration::ZERO,
        task_override: None,
        purpose: None,
        run_id: None,
        wire: Wire::process(),
        design: DesignSource::Contract,
        declarations: &greenlift_routing::trust::NoHistory,
        shared_state: &crate::shared_state::LocalState::new(),
        node_host: Some("test-node".into()),
        host_marker: &greenlift_verify::verify::HostMarker::absent(),
        bypass_session: false,
    };
    let mut engine = RunEngine::new(&config, None).expect("engine");
    fixture
        .ledger
        .insert_run(
            &engine.run_id,
            "/repo",
            None,
            &greenlift_core::ids::TaskId::from_stored("t"),
            "rk",
        )
        .expect("insert");
    engine
        .transition(
            State::Running,
            Reason::WorkerDispatched,
            serde_json::json!({}),
        )
        .expect("running");
    then(&mut engine)
}

/// An engine for a run already on record and `running`, to end on a budget.
fn ended_on(fixture: &Fixture, exhausted: Exhausted) -> RunOutcome {
    with_running_engine(fixture, |engine| {
        let budget = Budget {
            attempts_used: 1,
            max_attempts: 3,
            repairs_used: 0,
            max_repairs: 1,
            review_repairs_used: 0,
            tier: Tier::Implementation,
            rung: RungIndex::INITIAL,
            escalation_tier: None,
        };
        engine
            .end_on_exhausted(exhausted, &budget, None)
            .expect("the run ends")
    })
}

/// ADR-0015, amended 2026-11-28 (t33): the engine hands a run's host-slot
/// wait the run's `admission_wait_seconds` as its stall window (at least
/// 300 s), not the crate's 300 s. Through `heavy_with_stall` with no
/// `GREENHARNESS_SLOT_STALL_S` text, so a variable set in the environment
/// (the rollback, the pilot) cannot make it pass without checking (t36).
#[test]
fn a_runs_host_slot_stall_window_is_its_admission_budget() {
    let fixture = Fixture::new();
    let window = |admission_wait_seconds: u64, setting: Option<&str>| {
        with_running_engine(&fixture, |engine| {
            let budgets = Budgets::start(
                Arc::new(greenlift_policy::policy::WallClock),
                BudgetLimits::resolve(600, admission_wait_seconds, 60, Some(7200), 0),
            );
            engine
                .heavy_with_stall(&budgets, setting.map(std::ffi::OsStr::new))
                .stall_window
        })
    };
    assert_eq!(window(1800, None), Duration::from_secs(1800));
    assert_eq!(window(60, None), Duration::from_secs(300));
    assert_eq!(
        window(1800, Some("5")),
        Duration::from_secs(5),
        "the setting given reaches the wait"
    );
}

#[test]
fn each_exhausted_budget_ends_the_run_under_its_own_name() {
    let fixture = Fixture::new();

    let work = ended_on(&fixture, Exhausted::Work);
    assert_eq!(work.state(), State::BudgetExhausted);
    assert!(
        matches!(&work.terminal, Terminal::BudgetExhausted { detail, .. } if detail.contains("work budget")),
        "{work:?}"
    );

    let total = ended_on(&fixture, Exhausted::Total);
    assert_eq!(total.state(), State::BudgetExhausted);
    assert!(
        matches!(&total.terminal, Terminal::BudgetExhausted { detail, .. } if detail.contains("total")),
        "{total:?}"
    );

    let admission = ended_on(&fixture, Exhausted::AdmissionWait);
    assert_eq!(admission.state(), State::Blocked);
    assert!(
        matches!(
            &admission.terminal,
            Terminal::BlockedBy {
                reason: Reason::AdmissionWaitExhausted,
                ..
            }
        ),
        "{admission:?}"
    );
    assert_eq!(
        admission.terminal.named_reason().0.as_deref(),
        Some("admission_wait_exhausted")
    );

    let disk = ended_on(&fixture, Exhausted::DiskWait);
    assert_eq!(disk.state(), State::Blocked);
    assert!(
        matches!(
            &disk.terminal,
            Terminal::BlockedBy {
                reason: Reason::DiskLow,
                ..
            }
        ),
        "{disk:?}"
    );
    assert_eq!(disk.terminal.named_reason().0.as_deref(), Some("disk_low"));
}

#[test]
fn the_limits_of_a_run_come_from_the_repository_the_machine_and_the_contract() {
    let mut contract = TaskContract::from_json_str(
        &serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "o",
            "base_ref": "HEAD",
            "write_scope": ["src/**"],
            "acceptance": ["a"],
            "verification_profile": "p",
        })
        .to_string(),
    )
    .expect("contract");
    let resources = greenlift_policy::policy::ResourceSettings::default();
    let mut authority = greenlift_policy::policy::EffectiveAuthority {
        models: BTreeMap::new(),
        max_attempts: 3,
        max_wall_seconds: 2700,
        min_repair_seconds: 600,
        min_escalation_seconds: 900,
        max_repairs_before_escalation: 1,
        allow_nested_agents: false,
        max_agent_depth: 1,
        max_agents_total: 24,
        loop_guard: greenlift_policy::policy::LoopGuardMode::Shadow,
        verification_profile: VerificationProfile::default(),
        review_floor: Review::Off,
        disallowed_tools: Vec::new(),
        authority_hash: "hash".into(),
        grant_key: "key".into(),
        trust_status: greenlift_policy::policy::TrustStatus::Repository,
        blockers: Vec::new(),
    };
    authority.verification_profile.commands = vec![main_gone_check()];
    let limits = budget_limits(&authority, &contract.limits, &resources);
    assert_eq!(limits.work, Duration::from_secs(2700));
    assert_eq!(limits.admission_wait, Duration::from_secs(1800));
    assert_eq!(limits.disk_wait, Duration::from_secs(600));
    assert_eq!(
        limits.total,
        Duration::from_secs(30 + 2700 + 1800 + 600),
        "the baseline's command timeouts, work and both waits"
    );
    contract.limits.total_seconds = Some(90);
    assert_eq!(
        budget_limits(&authority, &contract.limits, &resources).total,
        Duration::from_secs(90)
    );
}

/// A capped run holds its ticket on the budget only once its escalation
/// also failed; uncapped, unclimbed or interrupted runs never do
/// (fleet-orchestrator t28).
#[test]
fn a_capped_run_holds_only_once_its_escalation_also_failed() {
    use crate::runner::{holds_on_budget, Escalation};
    let cap = Some(Tier::Implementation);
    let failed = Terminal::Failed {
        detail: "verification failed".into(),
    };
    assert!(holds_on_budget(cap, Escalation::Attempted, &failed));
    assert!(!holds_on_budget(cap, Escalation::NotAttempted, &failed));
    assert!(!holds_on_budget(None, Escalation::Attempted, &failed));
    let interrupted = Terminal::Interrupted {
        detail: "signal".into(),
    };
    assert!(!holds_on_budget(cap, Escalation::Attempted, &interrupted));
}

/// A programme's budget cap reaches the route through `RunConfig`: a task
/// whose risk floor is above the cap blocks before any model is called,
/// rather than start below its floor (fleet-orchestrator t28).
#[test]
fn a_floor_above_the_budget_cap_blocks_the_run_before_any_model() {
    let fixture = Fixture::new();
    let mut repo = fixture.repo_policy(vec![main_gone_check()], 3);
    repo.risk.push(RiskRule {
        paths: vec!["src/**".into()],
        minimum_tier: Tier::Escalation,
        review: None,
        minimum_effort: None,
    });
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let backend = MockBackend::new(move |_| {
        seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        MockOutcome::default()
    });
    let outcome = fixture.execute_capped(
        Wire::process(),
        None,
        &fixture.contract(Review::Off),
        &repo,
        &backend,
        Some(Tier::Implementation),
    );
    let Terminal::Blocked { code, detail } = &outcome.terminal else {
        panic!("expected a block, got {outcome:?}");
    };
    assert_eq!(*code, BlockCode::ModelUnavailable, "{detail}");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// An inspection whose check criterion is cut by the total: the report was
/// written, so the ending says where it is, in the terminal and the ledger.
#[test]
fn an_inspection_out_of_budget_names_the_report() {
    let fixture = Fixture::new();
    let slow = CommandSpec {
        name: Some("gate".into()),
        argv: vec!["sh".into(), "-c".into(), "sleep 90".into()],
        timeout_seconds: 120,
        ..passing_check()
    };
    let repo = fixture.repo_policy(vec![slow], 3);
    let mut contract = inspect_contract_accepting(reading_gate(
        "the layout is listed",
        GateCriterion::Mandatory,
    ));
    contract.limits.total_seconds = Some(16);
    let (backend, _) = inspecting_backend("DONE: the layout is src/", "unused");
    let outcome = fixture.execute(&contract, &repo, &backend);
    let Terminal::BudgetExhausted { detail, .. } = &outcome.terminal else {
        panic!("expected budget_exhausted, got {outcome:?}");
    };
    let report = fixture
        .artifacts
        .join(outcome.run_id.as_str())
        .join("attempt-1-result.txt");
    let named = format!("; the worker's report is kept at {}", report.display());
    assert!(detail.contains(&named), "{detail}");
    let transitions = fixture
        .ledger
        .transitions(&outcome.run_id)
        .expect("history");
    let recorded = ending(&transitions).detail.as_ref().expect("detail")["detail"].to_string();
    assert!(
        recorded.contains("the worker's report is kept at"),
        "{recorded}"
    );
    let kept = std::fs::read_to_string(report).expect("the report is kept");
    assert!(kept.contains("the layout is src/"), "{kept}");
}

#[test]
fn a_change_out_of_budget_names_no_report() {
    let fixture = Fixture::new();
    let slow = CommandSpec {
        argv: vec!["sh".into(), "-c".into(), "sleep 90".into()],
        timeout_seconds: 120,
        ..passing_check()
    };
    let repo = fixture.repo_policy(vec![slow], 3);
    let mut contract = fixture.contract(Review::Off);
    contract.limits.total_seconds = Some(16);
    let outcome = fixture.execute(&contract, &repo, &conditional_worker(""));
    let Terminal::BudgetExhausted { detail, .. } = &outcome.terminal else {
        panic!("expected budget_exhausted, got {outcome:?}");
    };
    assert!(!detail.contains("report is kept"), "{detail}");
}

/// A clock that moves `per_line` seconds for each line of `log`: a check
/// that appends one line takes that long on it.
struct LineClock {
    skew: Arc<std::sync::atomic::AtomicI64>,
    log: PathBuf,
    per_line: i64,
}

impl greenlift_ledger::Clock for LineClock {
    fn now_rfc3339(&self) -> String {
        let lines = std::fs::read_to_string(&self.log).map_or(0, |text| text.lines().count());
        let base = chrono::DateTime::parse_from_rfc3339("2026-09-20T12:00:00+00:00")
            .expect("a fixed instant");
        let seconds = self.skew.load(Ordering::SeqCst)
            + i64::try_from(lines).expect("few lines") * self.per_line;
        (base + chrono::Duration::seconds(seconds)).to_rfc3339()
    }
}

/// The `limit_reached` evidence of a run that ended on the work budget.
fn work_stop_evidence(fixture: &Fixture, outcome: &RunOutcome) -> serde_json::Value {
    fixture
        .ledger
        .transitions(&outcome.run_id)
        .expect("transitions")
        .into_iter()
        .find(|t| t.reason == Reason::LimitReached.as_str())
        .and_then(|t| t.detail)
        .unwrap_or_else(|| panic!("no limit_reached: {outcome:?}"))
}

#[test]
fn a_work_stop_names_the_checks_the_workers_and_the_longest_check_on_one_line() {
    let skew = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let dir = greenlift_core::test_support::temp_dir("spend-check");
    let log = dir.join("runs");
    let fixture = Fixture::with_clock(Box::new(LineClock {
        skew: Arc::clone(&skew),
        log: log.clone(),
        per_line: 120,
    }));
    // The baseline runs the check once before work begins; the candidate's
    // run is the one that counts.
    let check = CommandSpec {
        argv: vec![
            "sh".into(),
            "-c".into(),
            format!(
                "echo x >> '{}'\ntest ! -f src/try.txt # {}",
                log.display(),
                "padding ".repeat(10)
            ),
        ],
        ..main_gone_check()
    };
    // A setup step takes 120 s too: it is work, and no check.
    let setup = CommandSpec {
        argv: vec![
            "sh".into(),
            "-c".into(),
            format!("echo x >> '{}'", log.display()),
        ],
        ..main_gone_check()
    };
    let mut repo = fixture.repo_policy_with_setup(vec![setup], vec![check], 3);
    // Two setup steps, the worker and the check: 420 s.
    repo.execution.max_wall_seconds = 400;
    repo.execution.min_repair_seconds = 0;
    let backend = MockBackend::new(move |spec| {
        skew.fetch_add(60, Ordering::SeqCst);
        std::fs::write(spec.work_dir.join("src/try.txt"), "try\n")
            .expect("the worker writes the file its check fails on");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let outcome = fixture.execute(&fixture.contract(Review::Off), &repo, &backend);
    let Terminal::BudgetExhausted { detail, .. } = &outcome.terminal else {
        panic!("{outcome:?}");
    };
    assert!(
        detail.contains(
            "checks 2 min, workers 1 min, review 0 min, other 4 min; longest check `sh -c echo"
        ),
        "{detail}"
    );
    assert!(!detail.contains('\n'), "{detail}");
    let spent = &work_stop_evidence(&fixture, &outcome)["spent"];
    assert_eq!(spent["checks_ms"], 120_000, "{spent}");
    assert_eq!(spent["workers_ms"], 60_000, "{spent}");
    assert_eq!(spent["other_ms"], 240_000, "{spent}");
    let command = spent["longest_check"]["command"]
        .as_str()
        .expect("a command");
    assert_eq!(command.chars().count(), 60, "{command}");
    assert!(command.ends_with('\u{2026}'), "{command}");
}

#[test]
fn a_work_stop_counts_the_reviewers_time_under_review() {
    let (fixture, skew) = skewed_fixture();
    let mut repo = floored_repo(&fixture);
    repo.execution.min_repair_seconds = 0;
    let backend = MockBackend::new(move |spec| {
        let text = if spec.prompt.contains("semantic reviewer") {
            skew.fetch_add(180, Ordering::SeqCst);
            "FINDINGS:\n1. [low] src/lib.rs:1 stale comment. Fix.\n"
        } else {
            std::fs::remove_file(spec.work_dir.join("src/main.rs"))
                .expect("the worker removes the file its check fails on");
            "DONE"
        };
        MockOutcome {
            result_text: Some(text.into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let outcome = fixture.execute(&fixture.contract(Review::Required), &repo, &backend);
    let spent = &work_stop_evidence(&fixture, &outcome)["spent"];
    assert_eq!(spent["review_ms"], 180_000, "{spent} {outcome:?}");
}

#[test]
fn a_work_stop_counts_a_gated_workers_time_under_workers() {
    let (fixture, skew) = skewed_fixture();
    let mut repo = floored_repo(&fixture);
    repo.execution.min_repair_seconds = 0;
    let machine = fixture.machine_for(&repo);
    let gate = greenlift_admission::admission::LocalGate::new(
        ConcurrencyLimits::default(),
        greenlift_ledger::now_rfc3339,
    );
    let backend = MockBackend::new(move |spec| {
        skew.fetch_add(180, Ordering::SeqCst);
        std::fs::remove_file(spec.work_dir.join("src/main.rs"))
            .expect("the worker removes the file its check fails on");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let outcome = fixture.execute_managed(
        &fixture.contract(Review::Off),
        &repo,
        &machine,
        &backend,
        &gate,
    );
    let spent = &work_stop_evidence(&fixture, &outcome)["spent"];
    assert_eq!(spent["workers_ms"], 180_000, "{spent} {outcome:?}");
}

#[test]
fn a_worker_queued_with_the_work_budget_spent_says_so() {
    let (fixture, skew) = skewed_fixture();
    let repo = floored_repo(&fixture);
    let machine = fixture.machine_for(&repo);
    let gate = LateGrantGate {
        inner: greenlift_admission::admission::LocalGate::new(
            ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        ),
        skew: Arc::clone(&skew),
        jump_seconds: 200,
        jump_on: 0,
        model_work_requests: std::sync::atomic::AtomicUsize::new(0),
    };
    let (backend, walls) = skewing_worker(skew, vec![0], 1);
    let outcome = fixture.execute_managed(
        &fixture.contract(Review::Off),
        &repo,
        &machine,
        &backend,
        &gate,
    );
    assert!(walls.lock().unwrap().is_empty(), "{outcome:?}");
    let events = std::fs::read_to_string(
        fixture
            .artifacts
            .join(outcome.run_id.as_str())
            .join("events.jsonl"),
    )
    .expect("events");
    assert!(
        events.contains(
            "the work budget is already spent (this wait is not charged to it); still queued \
             for model_work at position 1"
        ),
        "{events}"
    );
}
