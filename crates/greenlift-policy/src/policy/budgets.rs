//! The four budgets a run consumes (greenlift ADR-0010, SPEC §9, §10, §11, §23).
//!
//! * `work` — attempts, candidate verification and review after the
//!   baseline (the repository's `max_wall_seconds`, narrowed by
//!   `limits.wall_seconds`);
//! * `admission_wait` — cumulative time queued for a lease;
//! * `disk_wait` — cumulative time waiting for the disk floor;
//! * `total` — end to end from the start of the run.
//!
//! A wait consumes its own budget and `total`, never `work`: the time a
//! queue held a run is not time its worker had. Every command starts with
//! the smaller of its own timeout and what is left of each budget that
//! applies to it.
//!
//! [`Budgets`] holds no clock of its own. It reads the one it is given
//! ([`BudgetClock`]); the runner hands it the ledger's, so a test that
//! scripts the ledger's clock scripts the budgets too.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Where the budgets read the time: milliseconds on any one fixed scale.
pub trait BudgetClock: Send + Sync {
    fn now_millis(&self) -> i64;

    /// A monotonic reading that stops while the host sleeps. The default
    /// is a constant: no suspend is ever read from it.
    fn awake_millis(&self) -> i64 {
        0
    }

    /// A monotonic reading that counts the host's sleep. Only its
    /// difference to [`BudgetClock::awake_millis`] over a window means
    /// anything: that difference is the sleep inside the window. The wall
    /// clock is never used for it, so a clock step is never a suspend.
    fn continuous_millis(&self) -> i64 {
        0
    }
}

/// The wall clock.
pub struct WallClock;

impl BudgetClock for WallClock {
    fn now_millis(&self) -> i64 {
        chrono::Utc::now().timestamp_millis()
    }
}

/// Which budget ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exhausted {
    /// `work_seconds`, charged on the awake clock (a host sleep is not
    /// work): ends `budget_exhausted (wall_clock)`; the identifier keeps
    /// its name.
    Work,
    /// `admission_wait_seconds`: ends `blocked (admission_wait_exhausted)`.
    AdmissionWait,
    /// `disk_wait_seconds`: ends `blocked (disk_low)`.
    DiskWait,
    /// `total_seconds`: ends `budget_exhausted (total)`.
    Total,
}

/// Which wait is being charged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitKind {
    Admission,
    Disk,
}

/// What ends a wait that charges the admission budget (ADR-0015).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// The spent budget: the coordinator's queue, and every wait before.
    Budget,
    /// A stalled line: a host-slot wait goes on past the budget while the
    /// line moves, and the time past it is the overrun.
    Stall,
}

/// The size of each budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetLimits {
    pub work: Duration,
    pub admission_wait: Duration,
    pub disk_wait: Duration,
    pub total: Duration,
}

/// `[resources] admission_wait_seconds` when machine.toml does not say.
pub const DEFAULT_ADMISSION_WAIT_SECONDS: u64 = 1800;
/// `[resources] disk_wait_seconds` when machine.toml does not say.
pub const DEFAULT_DISK_WAIT_SECONDS: u64 = 600;

impl BudgetLimits {
    /// The limits of one run. `total` is the contract's
    /// `limits.total_seconds`; absent, it is everything the run may
    /// legitimately spend: the baseline's own command timeouts, the work
    /// budget and both wait budgets.
    pub fn resolve(
        work_seconds: u64,
        admission_wait_seconds: u64,
        disk_wait_seconds: u64,
        total_seconds: Option<u64>,
        baseline_command_seconds: u64,
    ) -> Self {
        let total = total_seconds.unwrap_or_else(|| {
            baseline_command_seconds
                .saturating_add(work_seconds)
                .saturating_add(admission_wait_seconds)
                .saturating_add(disk_wait_seconds)
        });
        Self {
            work: Duration::from_secs(work_seconds),
            admission_wait: Duration::from_secs(admission_wait_seconds),
            disk_wait: Duration::from_secs(disk_wait_seconds),
            total: Duration::from_secs(total),
        }
    }

    /// No budget binds: for a caller with no run around it.
    pub fn unbounded() -> Self {
        let forever = Duration::from_secs(u64::MAX / 4);
        Self {
            work: forever,
            admission_wait: forever,
            disk_wait: forever,
            total: forever,
        }
    }
}

/// What has been spent. Milliseconds on the clock's scale.
#[derive(Debug)]
struct Spent {
    run_started: i64,
    /// When work began, on both scales: `None` until the baseline ends.
    work_started: Option<Mark>,
    admission_waited: i64,
    /// Host-slot wait past `admission_wait`, while the line moved (ADR-0015):
    /// outside `admission_waited`, so it never exhausts; it extends the total.
    admission_overrun: i64,
    disk_waited: i64,
    /// Waits charged since `work_started`: excluded from the work budget.
    waited_in_work: i64,
    /// Of `waited_in_work`, the time an on-demand base run took after work
    /// began (ADR-0013): kept apart so it is never read as a queue wait.
    base_in_work: i64,
    /// Time added to the work budget at launch (a repair's floor).
    work_extension: i64,
    /// Of the sleep since work began, what fell inside a charged wait or a
    /// base run: already outside the work budget.
    gap_in_waits: i64,
    /// What the work was spent on: reporting only, no budget reads it.
    ledger: SpendLedger,
}

/// What a stretch of work is spent on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spender {
    Worker,
    Review,
    /// One try of a check; `None` for a check that is never named (a
    /// holdout).
    Check(Option<NamedCheck>),
}

/// A check the spend can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedCheck {
    /// The command's identity, which sums its tries.
    pub label: String,
    /// The command as a person reads it, on one line and already cut.
    pub command: String,
}

/// Where the work went, in awake time. Spenders that overlap are counted
/// once, to the first one open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkSpend {
    pub checks: Duration,
    pub workers: Duration,
    pub review: Duration,
    /// Work in no part: setup, package child runs, runner overhead.
    pub other: Duration,
    pub longest_check: Option<LongestCheck>,
    /// The parts are one package's: earlier packages spent the root's
    /// budget too and are not among them.
    pub package_only: bool,
}

/// The named check with the most awake time over its tries, each try
/// counted by its own time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LongestCheck {
    pub command: String,
    pub time: Duration,
    pub tries: u32,
}

#[derive(Debug, Default)]
struct SpendLedger {
    /// The spenders running now, in the order they opened: the first one
    /// owns the time.
    open: Vec<(u64, Part)>,
    /// Up to where the time of the open spenders is counted.
    since: Option<Mark>,
    next_id: u64,
    checks: i64,
    workers: i64,
    review: i64,
    named: BTreeMap<String, NamedTotal>,
}

#[derive(Debug, Clone, Copy)]
enum Part {
    Checks,
    Workers,
    Review,
}

#[derive(Debug)]
struct NamedTotal {
    command: String,
    millis: i64,
    tries: u32,
}

impl SpendLedger {
    /// Count the time up to `now` for the first spender open.
    fn settle(&mut self, now: Mark) {
        if let (Some(&(_, part)), Some(since)) = (self.open.first(), self.since) {
            let elapsed = awake_between(since, now);
            match part {
                Part::Checks => self.checks += elapsed,
                Part::Workers => self.workers += elapsed,
                Part::Review => self.review += elapsed,
            }
        }
        self.since = Some(now);
    }
}

/// Milliseconds from `from` to `to`, less the host sleep between them.
fn awake_between(from: Mark, to: Mark) -> i64 {
    (to.at - from.at - (to.gap - from.gap).max(0)).max(0)
}

/// A moment on both scales: the budget clock's reading and the host-sleep
/// gap there. A wait is charged from one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    at: i64,
    gap: i64,
}

/// Which budgets a command draws on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Draws {
    /// Before work begins the total alone; after, work and the total.
    WorkAndTotal,
    /// The total alone, whenever it runs: an on-demand base run
    /// (ADR-0010, ADR-0013).
    TotalOnly,
}

/// One run's budgets, shared by everything that spends them. Cloning
/// shares the account.
#[derive(Clone)]
pub struct Budgets {
    clock: Arc<dyn BudgetClock>,
    limits: BudgetLimits,
    spent: Arc<Mutex<Spent>>,
    /// What this view's commands draw on: a [`Draws::TotalOnly`] view
    /// clips by the total and never names `work` spent.
    draws: Draws,
}

impl std::fmt::Debug for Budgets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Budgets")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

fn from_millis(millis: i64) -> Duration {
    Duration::from_millis(u64::try_from(millis.max(0)).unwrap_or(0))
}

impl Budgets {
    /// Budgets for a run that began at `run_started` on `clock`'s scale.
    pub fn started_at(clock: Arc<dyn BudgetClock>, limits: BudgetLimits, run_started: i64) -> Self {
        Self {
            clock,
            limits,
            spent: Arc::new(Mutex::new(Spent {
                run_started,
                work_started: None,
                admission_waited: 0,
                admission_overrun: 0,
                disk_waited: 0,
                waited_in_work: 0,
                base_in_work: 0,
                work_extension: 0,
                gap_in_waits: 0,
                ledger: SpendLedger::default(),
            })),
            draws: Draws::WorkAndTotal,
        }
    }

    /// Budgets that begin now.
    pub fn start(clock: Arc<dyn BudgetClock>, limits: BudgetLimits) -> Self {
        let now = clock.now_millis();
        Self::started_at(clock, limits, now)
    }

    /// Budgets no run can exhaust, for a caller outside a run.
    pub fn unbounded() -> Self {
        Self::start(Arc::new(WallClock), BudgetLimits::unbounded())
    }

    pub fn limits(&self) -> BudgetLimits {
        self.limits
    }

    /// The clock's reading, for a caller timing a wait.
    pub fn now(&self) -> i64 {
        self.clock.now_millis()
    }

    fn gap(&self) -> i64 {
        self.clock.continuous_millis() - self.clock.awake_millis()
    }

    fn mark(&self) -> Mark {
        Mark {
            at: self.now(),
            gap: self.gap(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Spent> {
        // A poisoned account is still an account: the panic that
        // poisoned it is its thrower's to report.
        self.spent
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The baseline is over: work begins now. Time spent so far counts
    /// against `total` only.
    pub fn begin_work(&self) {
        let at = self.mark();
        let mut spent = self.lock();
        if spent.work_started.is_none() {
            spent.work_started = Some(at);
            spent.waited_in_work = 0;
            spent.gap_in_waits = 0;
        }
    }

    /// Charge `from..now` to a wait budget, and return the new mark.
    /// A wait consumes its own budget and `total` (which reads the clock
    /// and so needs no charge), and is taken out of `work`.
    fn charge_wait(&self, kind: WaitKind, from: Mark, bound: Bound) -> Mark {
        let now = self.mark();
        let waited = (now.at - from.at).max(0);
        // The wait's own budget is charged on the awake clock: the host
        // sleep inside the wait consumes `total` only. The whole wait still
        // leaves `work` (`waited_in_work`), and its sleep is recorded in
        // `gap_in_waits`, so work does not subtract the sleep twice.
        let slept = (now.gap - from.gap).max(0);
        let charged = (waited - slept).max(0);
        let mut spent = self.lock();
        match kind {
            WaitKind::Admission
                if bound == Bound::Stall && !self.limits.admission_wait.is_zero() =>
            {
                // A line that still moves keeps `admission_waited` one
                // millisecond under its limit, so `exhausted()` never ends
                // the run after a grant; the rest is the overrun.
                let limit =
                    i64::try_from(self.limits.admission_wait.as_millis()).unwrap_or(i64::MAX);
                let room = (limit - 1 - spent.admission_waited).max(0);
                let within = charged.min(room);
                spent.admission_waited += within;
                spent.admission_overrun += charged - within;
            }
            WaitKind::Admission => spent.admission_waited += charged,
            WaitKind::Disk => spent.disk_waited += charged,
        }
        if spent.work_started.is_some() {
            spent.waited_in_work += waited;
            spent.gap_in_waits += slept;
        }
        now
    }

    /// Start timing a wait. [`Wait::tick`] charges what has passed and
    /// says whether a budget ran out; dropping the guard charges the rest.
    pub fn wait(&self, kind: WaitKind) -> Wait {
        Wait {
            budgets: self.clone(),
            kind,
            mark: self.mark(),
            bound: Bound::Budget,
        }
    }

    /// Start timing a host-slot wait whose end is a stalled line, not the
    /// spent admission budget (ADR-0015): time past `admission_wait` is the
    /// overrun, which extends the total.
    pub fn moving_wait(&self) -> Wait {
        Wait {
            budgets: self.clone(),
            kind: WaitKind::Admission,
            mark: self.mark(),
            bound: Bound::Stall,
        }
    }

    /// Host-slot wait past `admission_wait`; it extends the total.
    pub fn overrun(&self) -> Duration {
        from_millis(self.lock().admission_overrun)
    }

    /// What remains of the total. A host-slot wait past `admission_wait`
    /// while its line moves (the overrun) extends the total instead of
    /// using it (ADR-0015, amended 2026-12-19).
    /// The overrun is accrued at each tick of the wait and on drop, so a read
    /// between ticks sees it at most one poll late (too small, never too large).
    pub fn total_remaining(&self) -> Duration {
        let now = self.now();
        let spent = self.lock();
        self.limits
            .total
            .saturating_add(from_millis(spent.admission_overrun))
            .saturating_sub(from_millis(now - spent.run_started))
    }

    /// Awake time worked since `started`: the clock's elapsed time, less
    /// the waits and base runs charged since, less the host sleep outside
    /// them. One mark carries both readings, so a sleep landing between two
    /// reads cannot split them; `suspended_ms` reads the same sleep.
    fn awake_worked(spent: &Spent, started: Mark, now: Mark) -> i64 {
        (now.at - started.at - spent.waited_in_work - Self::asleep(spent, started, now)).max(0)
    }

    /// Host sleep since `started`, outside the waits and base runs charged
    /// since: the one reading `awake_worked` and `suspended_ms` share.
    fn asleep(spent: &Spent, started: Mark, now: Mark) -> i64 {
        (now.gap - started.gap - spent.gap_in_waits).max(0)
    }

    /// What remains of the work budget, charged on the awake clock; all of
    /// it before work begins.
    pub fn work_remaining(&self) -> Duration {
        let spent = self.lock();
        let now = self.mark();
        match spent.work_started {
            None => self.limits.work,
            Some(started) => {
                let worked = Self::awake_worked(&spent, started, now);
                let allowed = self
                    .limits
                    .work
                    .saturating_add(from_millis(spent.work_extension));
                allowed.saturating_sub(from_millis(worked))
            }
        }
    }

    /// Lengthen the work budget by `by`; the total is untouched.
    pub fn extend_work(&self, by: Duration) {
        let millis = i64::try_from(by.as_millis()).unwrap_or(i64::MAX);
        let mut spent = self.lock();
        spent.work_extension = spent.work_extension.saturating_add(millis);
    }

    /// Time `spender` until the guard drops. Take it once the slot or lease
    /// is granted, so no wait is inside it: the guard reads its own awake
    /// time, which another thread's wait cannot shrink. Nothing is recorded
    /// before work begins, or on a view that draws on the total alone.
    #[must_use = "dropping the guard ends the spender's timing"]
    pub fn spending(&self, spender: Spender) -> Spending {
        let mut spent = self.lock();
        // Read under the lock, so the ledger's marks never go backwards
        // between two spenders.
        let from = self.mark();
        if spent.work_started.is_none() || self.draws == Draws::TotalOnly {
            return Spending {
                budgets: self.clone(),
                open: None,
            };
        }
        let part = match spender {
            Spender::Worker => Part::Workers,
            Spender::Review => Part::Review,
            Spender::Check(_) => Part::Checks,
        };
        let ledger = &mut spent.ledger;
        ledger.settle(from);
        let id = ledger.next_id;
        ledger.next_id += 1;
        ledger.open.push((id, part));
        Spending {
            budgets: self.clone(),
            open: Some(OpenSpend { id, from, spender }),
        }
    }

    /// What the work has gone on so far.
    pub fn work_spend(&self) -> WorkSpend {
        let mut spent = self.lock();
        let now = self.mark();
        let Some(started) = spent.work_started else {
            return WorkSpend::default();
        };
        let worked = Self::awake_worked(&spent, started, now);
        spent.ledger.settle(now);
        let ledger = &spent.ledger;
        let parts = ledger.checks + ledger.workers + ledger.review;
        WorkSpend {
            checks: from_millis(ledger.checks),
            workers: from_millis(ledger.workers),
            review: from_millis(ledger.review),
            other: from_millis(worked - parts),
            package_only: false,
            longest_check: ledger
                .named
                .values()
                .max_by_key(|check| check.millis)
                .map(|check| LongestCheck {
                    command: check.command.clone(),
                    time: from_millis(check.millis),
                    tries: check.tries,
                }),
        }
    }

    /// Start an on-demand base run (ADR-0013): the guard's view of the
    /// same account clips its commands by what is left of the total only,
    /// and never names `work` spent (ADR-0010). When the guard drops, the
    /// run's elapsed time, less the queue waits already charged within it,
    /// is taken out of work; the total is charged by the clock, as for a
    /// wait, and the admission budget is not charged again.
    #[must_use = "dropping the guard ends the base run's timing"]
    pub fn base_run(&self) -> BaseRun {
        let at = self.mark();
        let spent = self.lock();
        BaseRun {
            view: Self {
                draws: Draws::TotalOnly,
                ..self.clone()
            },
            at,
            waited_in_work: spent.waited_in_work,
            gap_in_waits: spent.gap_in_waits,
        }
    }

    /// Time on-demand base runs took after work began, excluded from work.
    pub fn base_in_work(&self) -> Duration {
        from_millis(self.lock().base_in_work)
    }

    /// What remains for a command: base-tree setup and baseline commands
    /// draw on `total`; once work has begun, on `work` and `total`, except
    /// for an on-demand base run's ([`Budgets::base_run`], [`Draws::TotalOnly`]).
    pub fn remaining(&self) -> Duration {
        let total = self.total_remaining();
        if self.draws == Draws::TotalOnly {
            return total;
        }
        if self.lock().work_started.is_some() {
            total.min(self.work_remaining())
        } else {
            total
        }
    }

    /// A command's timeout: its own, or what is left of the budgets that
    /// apply to it, whichever is smaller.
    pub fn clip(&self, own: Duration) -> Duration {
        own.min(self.remaining())
    }

    /// The first budget found spent, `total` before the others.
    pub fn exhausted(&self) -> Option<Exhausted> {
        if self.total_remaining().is_zero() {
            return Some(Exhausted::Total);
        }
        let started = self.lock().work_started.is_some();
        if started && self.draws == Draws::WorkAndTotal && self.work_remaining().is_zero() {
            return Some(Exhausted::Work);
        }
        self.exhausted_waits()
    }

    /// Like [`Budgets::exhausted`] but ignoring the work budget: for an
    /// attempt whose floor the total covers.
    pub fn exhausted_except_work(&self) -> Option<Exhausted> {
        if self.total_remaining().is_zero() {
            return Some(Exhausted::Total);
        }
        self.exhausted_waits()
    }

    fn exhausted_waits(&self) -> Option<Exhausted> {
        let spent = self.lock();
        if from_millis(spent.admission_waited) >= self.limits.admission_wait
            && !self.limits.admission_wait.is_zero()
        {
            return Some(Exhausted::AdmissionWait);
        }
        if from_millis(spent.disk_waited) >= self.limits.disk_wait
            && !self.limits.disk_wait.is_zero()
        {
            return Some(Exhausted::DiskWait);
        }
        None
    }

    /// Whether a wait of this kind has a budget left to wait with.
    pub fn wait_exhausted(&self, kind: WaitKind) -> bool {
        let spent = self.lock();
        match kind {
            WaitKind::Admission => {
                from_millis(spent.admission_waited) >= self.limits.admission_wait
            }
            WaitKind::Disk => from_millis(spent.disk_waited) >= self.limits.disk_wait,
        }
    }

    /// Time charged to a wait budget so far.
    pub fn waited(&self, kind: WaitKind) -> Duration {
        let spent = self.lock();
        from_millis(match kind {
            WaitKind::Admission => spent.admission_waited,
            WaitKind::Disk => spent.disk_waited,
        })
    }

    /// Host sleep inside the work window, in milliseconds: the continuous
    /// elapsed minus the awake elapsed since work began, less the sleep
    /// inside charged waits (already outside work), floored at 0. Zero
    /// before work begins.
    pub fn suspended_ms(&self) -> u64 {
        let spent = self.lock();
        let now = self.mark();
        let Some(started) = spent.work_started else {
            return 0;
        };
        u64::try_from(Self::asleep(&spent, started, now)).unwrap_or(0)
    }

    /// The budget that binds a command now: the total when it is the
    /// smaller of what remains (or when no work budget applies), else work.
    pub fn binding(&self) -> Exhausted {
        let total = self.total_remaining();
        let work_applies = self.draws == Draws::WorkAndTotal && self.lock().work_started.is_some();
        if work_applies && self.work_remaining() < total {
            Exhausted::Work
        } else {
            Exhausted::Total
        }
    }

    /// Time spent working, awake (waits and host sleep excluded); zero
    /// before work begins.
    pub fn worked(&self) -> Duration {
        let spent = self.lock();
        let now = self.mark();
        spent.work_started.map_or(Duration::ZERO, |started| {
            from_millis(Self::awake_worked(&spent, started, now))
        })
    }
}

/// A spender being timed. Created by [`Budgets::spending`].
#[must_use = "dropping the guard ends the spender's timing"]
pub struct Spending {
    budgets: Budgets,
    /// `None` when nothing is recorded.
    open: Option<OpenSpend>,
}

struct OpenSpend {
    id: u64,
    from: Mark,
    spender: Spender,
}

impl Drop for Spending {
    fn drop(&mut self) {
        let Some(OpenSpend { id, from, spender }) = self.open.take() else {
            return;
        };
        let mut spent = self.budgets.lock();
        let now = self.budgets.mark();
        let ledger = &mut spent.ledger;
        ledger.settle(now);
        ledger.open.retain(|(open, _)| *open != id);
        if let Spender::Check(Some(check)) = spender {
            let total = ledger.named.entry(check.label).or_insert(NamedTotal {
                command: check.command,
                millis: 0,
                tries: 0,
            });
            total.millis += awake_between(from, now);
            total.tries += 1;
        }
    }
}

/// An on-demand base run being timed. Created by [`Budgets::base_run`];
/// dropping it takes the run's time out of work.
#[must_use = "dropping the guard ends the base run's timing"]
pub struct BaseRun {
    view: Budgets,
    at: Mark,
    waited_in_work: i64,
    gap_in_waits: i64,
}

impl BaseRun {
    /// The budgets the base run's commands draw on: the total only.
    pub fn budgets(&self) -> &Budgets {
        &self.view
    }
}

impl Drop for BaseRun {
    fn drop(&mut self) {
        let now = self.view.mark();
        let mut spent = self.view.lock();
        if spent.work_started.is_none() {
            return;
        }
        let waited_within = spent.waited_in_work - self.waited_in_work;
        let ran = ((now.at - self.at.at) - waited_within).max(0);
        spent.waited_in_work += ran;
        spent.base_in_work += ran;
        let slept_within = spent.gap_in_waits - self.gap_in_waits;
        spent.gap_in_waits += ((now.gap - self.at.gap) - slept_within).max(0);
    }
}

/// A wait being timed. Created by [`Budgets::wait`].
pub struct Wait {
    budgets: Budgets,
    kind: WaitKind,
    mark: Mark,
    bound: Bound,
}

impl Wait {
    /// Charge the time since the last tick, and report the first budget
    /// that is spent, the wait's own included.
    pub fn tick(&mut self) -> Option<Exhausted> {
        self.mark = self.budgets.charge_wait(self.kind, self.mark, self.bound);
        self.budgets.exhausted()
    }
}

/// A wait that starts timing at its first tick, never before. A caller that
/// may be granted at once holds one of these, so a grant charges nothing: an
/// eager [`Wait`] charges on drop whatever the queue did, and after a
/// host-slot overrun (which leaves the admission budget one millisecond
/// short) that charge alone ended the run (t40).
pub struct LazyWait {
    budgets: Budgets,
    kind: WaitKind,
    wait: Option<Wait>,
}

impl LazyWait {
    pub fn new(budgets: &Budgets, kind: WaitKind) -> Self {
        Self {
            budgets: budgets.clone(),
            kind,
            wait: None,
        }
    }

    /// Start timing at the first call, then as [`Wait::tick`].
    pub fn tick(&mut self) -> Option<Exhausted> {
        let (budgets, kind) = (&self.budgets, self.kind);
        self.wait.get_or_insert_with(|| budgets.wait(kind)).tick()
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        self.budgets.charge_wait(self.kind, self.mark, self.bound);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clock a test moves by hand.
    struct ManualClock(std::sync::atomic::AtomicI64);

    impl ManualClock {
        fn new() -> Arc<Self> {
            Arc::new(Self(std::sync::atomic::AtomicI64::new(1_000_000)))
        }

        fn advance(&self, seconds: u64) {
            self.0
                .fetch_add(seconds as i64 * 1000, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl BudgetClock for ManualClock {
        fn now_millis(&self) -> i64 {
            self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
    }
    fn limits(work: u64, admission: u64, disk: u64, total: u64) -> BudgetLimits {
        BudgetLimits::resolve(work, admission, disk, Some(total), 0)
    }

    #[test]
    fn the_default_total_is_the_baseline_plus_work_plus_both_waits() {
        let l = BudgetLimits::resolve(2700, 1800, 600, None, 900);
        assert_eq!(l.total, Duration::from_secs(900 + 2700 + 1800 + 600));
        let l = BudgetLimits::resolve(2700, 1800, 600, Some(100), 900);
        assert_eq!(l.total, Duration::from_secs(100), "a written total wins");
    }

    #[test]
    fn an_admission_wait_consumes_its_budget_and_the_total_but_not_work() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 300));
        budgets.begin_work();
        {
            let mut wait = budgets.wait(WaitKind::Admission);
            clock.advance(30);
            assert_eq!(wait.tick(), None);
        }
        assert_eq!(budgets.waited(WaitKind::Admission), Duration::from_secs(30));
        assert_eq!(budgets.work_remaining(), Duration::from_secs(100));
        assert_eq!(budgets.total_remaining(), Duration::from_secs(270));
        clock.advance(10);
        assert_eq!(budgets.work_remaining(), Duration::from_secs(90));
        assert_eq!(budgets.total_remaining(), Duration::from_secs(260));
    }

    #[test]
    fn each_budget_names_itself_when_spent() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 40, 1000));
        budgets.begin_work();
        let mut wait = budgets.wait(WaitKind::Admission);
        clock.advance(50);
        assert_eq!(wait.tick(), Some(Exhausted::AdmissionWait));
        drop(wait);

        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 40, 1000));
        let mut wait = budgets.wait(WaitKind::Disk);
        clock.advance(40);
        assert_eq!(wait.tick(), Some(Exhausted::DiskWait));
        drop(wait);

        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 40, 1000));
        budgets.begin_work();
        clock.advance(100);
        assert_eq!(budgets.exhausted(), Some(Exhausted::Work));

        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 40, 60));
        budgets.begin_work();
        clock.advance(60);
        assert_eq!(budgets.exhausted(), Some(Exhausted::Total));
    }

    #[test]
    fn a_command_timeout_is_clipped_to_what_is_left() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 500));
        // The baseline draws on total only: work is not started.
        assert_eq!(
            budgets.clip(Duration::from_secs(1000)),
            Duration::from_secs(500)
        );
        clock.advance(20);
        budgets.begin_work();
        clock.advance(70);
        assert_eq!(
            budgets.clip(Duration::from_secs(1000)),
            Duration::from_secs(30),
            "work has 30 s left, total 410"
        );
        assert_eq!(
            budgets.clip(Duration::from_secs(10)),
            Duration::from_secs(10)
        );
    }

    #[test]
    fn an_on_demand_base_draws_on_the_total_and_is_taken_out_of_work() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 500));
        budgets.begin_work();
        clock.advance(80);
        let run = budgets.base_run();
        let base = run.budgets().clone();
        assert_eq!(
            base.clip(Duration::from_secs(1000)),
            Duration::from_secs(420),
            "the base is clipped by the total, not by the 20 s of work left"
        );
        {
            // A queue wait inside the base run is charged once, as a wait.
            let mut wait = base.wait(WaitKind::Admission);
            clock.advance(10);
            assert_eq!(wait.tick(), None);
        }
        clock.advance(60);
        assert_eq!(
            base.exhausted(),
            None,
            "the base view never names work spent"
        );
        drop(run);
        assert_eq!(budgets.base_in_work(), Duration::from_secs(60));
        assert_eq!(budgets.waited(WaitKind::Admission), Duration::from_secs(10));
        assert_eq!(budgets.work_remaining(), Duration::from_secs(20));
        assert_eq!(budgets.exhausted(), None);
        assert_eq!(budgets.total_remaining(), Duration::from_secs(350));
    }

    #[test]
    fn an_extension_lengthens_work_and_leaves_the_total_alone() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 500));
        budgets.begin_work();
        clock.advance(90);
        assert_eq!(budgets.work_remaining(), Duration::from_secs(10));
        let total_before = budgets.total_remaining();
        budgets.extend_work(Duration::from_secs(50));
        assert_eq!(budgets.work_remaining(), Duration::from_secs(60));
        assert_eq!(budgets.total_remaining(), total_before);
    }

    #[test]
    fn work_is_exhausted_only_after_the_extension_is_spent() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 500));
        budgets.begin_work();
        clock.advance(100);
        assert_eq!(budgets.exhausted(), Some(Exhausted::Work));
        budgets.extend_work(Duration::from_secs(30));
        assert_eq!(budgets.exhausted(), None);
        clock.advance(29);
        assert_eq!(budgets.exhausted(), None);
        clock.advance(1);
        assert_eq!(budgets.exhausted(), Some(Exhausted::Work));
    }

    #[test]
    fn exhausted_except_work_ignores_work_but_not_the_waits_or_the_total() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 500));
        budgets.begin_work();
        clock.advance(100);
        assert_eq!(budgets.exhausted(), Some(Exhausted::Work));
        assert_eq!(budgets.exhausted_except_work(), None);
        {
            let mut wait = budgets.wait(WaitKind::Admission);
            clock.advance(50);
            // Work is spent too, so the plain check names work first.
            assert_eq!(wait.tick(), Some(Exhausted::Work));
        }
        assert_eq!(
            budgets.exhausted_except_work(),
            Some(Exhausted::AdmissionWait)
        );
    }

    #[test]
    fn a_huge_extension_saturates() {
        let budgets = Budgets::start(ManualClock::new(), limits(100, 50, 50, 500));
        budgets.begin_work();
        budgets.extend_work(Duration::from_secs(u64::MAX));
        budgets.extend_work(Duration::from_secs(10));
        assert_eq!(
            budgets.work_remaining(),
            Duration::from_millis(9_223_372_036_854_875_807),
            "the extension saturates at i64::MAX ms (9_223_372_036_854_775_807), on top of the 100 s of work"
        );
    }

    #[test]
    fn the_total_clips_when_it_is_the_smaller() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 120));
        clock.advance(60);
        budgets.begin_work();
        assert_eq!(
            budgets.clip(Duration::from_secs(1000)),
            Duration::from_secs(60)
        );
    }

    /// A clock the test moves, with a host that can sleep: the awake scale
    /// lags the continuous one by what `sleep` was told, and the wall clock
    /// can be stepped on its own.
    struct SleepingClock {
        wall: std::sync::atomic::AtomicI64,
        continuous: std::sync::atomic::AtomicI64,
        awake: std::sync::atomic::AtomicI64,
    }

    impl SleepingClock {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                wall: std::sync::atomic::AtomicI64::new(1_000_000),
                continuous: std::sync::atomic::AtomicI64::new(50_000_000),
                awake: std::sync::atomic::AtomicI64::new(7_000),
            })
        }

        /// Time passes awake.
        fn advance(&self, seconds: i64) {
            use std::sync::atomic::Ordering::SeqCst;
            self.wall.fetch_add(seconds * 1000, SeqCst);
            self.continuous.fetch_add(seconds * 1000, SeqCst);
            self.awake.fetch_add(seconds * 1000, SeqCst);
        }

        /// The host sleeps: the wall and continuous scales move, awake does not.
        fn sleep(&self, seconds: i64) {
            use std::sync::atomic::Ordering::SeqCst;
            self.wall.fetch_add(seconds * 1000, SeqCst);
            self.continuous.fetch_add(seconds * 1000, SeqCst);
        }

        /// The awake scale runs ahead of the continuous one (a clock fault).
        fn awake_ahead(&self, seconds: i64) {
            self.awake
                .fetch_add(seconds * 1000, std::sync::atomic::Ordering::SeqCst);
        }

        /// The wall clock is stepped (NTP): nothing else moves.
        fn step_wall(&self, seconds: i64) {
            self.wall
                .fetch_add(seconds * 1000, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl BudgetClock for SleepingClock {
        fn now_millis(&self) -> i64 {
            self.wall.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn awake_millis(&self) -> i64 {
            self.awake.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn continuous_millis(&self) -> i64 {
            self.continuous.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    #[test]
    fn a_host_sleep_inside_work_is_read_as_suspended_time() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 500, 500, 3000));
        clock.sleep(30);
        budgets.begin_work();
        clock.advance(10);
        clock.sleep(120);
        assert_eq!(budgets.suspended_ms(), 120_000);
    }

    #[test]
    fn a_sleep_before_work_began_is_not_suspended_work() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 500, 500, 3000));
        clock.sleep(300);
        assert_eq!(budgets.suspended_ms(), 0, "work has not begun");
        budgets.begin_work();
        clock.advance(5);
        assert_eq!(budgets.suspended_ms(), 0);
    }

    #[test]
    fn a_wall_clock_step_with_no_suspend_reads_zero() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 500, 500, 3000));
        budgets.begin_work();
        clock.advance(10);
        clock.step_wall(120);
        assert_eq!(budgets.suspended_ms(), 0);
    }

    #[test]
    fn a_default_clock_reads_zero_suspend() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 300));
        budgets.begin_work();
        clock.advance(200);
        assert_eq!(budgets.suspended_ms(), 0);
    }

    #[test]
    fn a_sleep_inside_an_admission_wait_is_not_suspended_work() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 500, 500, 3000));
        budgets.begin_work();
        clock.advance(5);
        {
            let mut wait = budgets.wait(WaitKind::Admission);
            clock.sleep(120);
            wait.tick();
        }
        assert_eq!(budgets.suspended_ms(), 0);
        clock.sleep(70);
        assert_eq!(
            budgets.suspended_ms(),
            70_000,
            "a sleep after the wait counts"
        );
    }

    #[test]
    fn a_sleep_inside_a_base_run_is_not_suspended_work() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 500, 500, 3000));
        budgets.begin_work();
        {
            let _base = budgets.base_run();
            clock.sleep(90);
        }
        assert_eq!(budgets.suspended_ms(), 0);
    }

    #[test]
    fn a_host_sleep_does_not_spend_the_work_budget() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 500, 500, 1000));
        budgets.begin_work();
        clock.advance(60);
        clock.sleep(300);
        clock.advance(30);
        assert_eq!(budgets.work_remaining(), Duration::from_secs(10));
        assert_eq!(budgets.worked(), Duration::from_secs(90));
        assert_eq!(budgets.exhausted(), None);
        clock.advance(10);
        assert_eq!(budgets.exhausted(), Some(Exhausted::Work));
    }

    #[test]
    fn a_host_sleep_past_the_total_ends_the_run_on_the_total() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 500, 500, 200));
        budgets.begin_work();
        clock.advance(60);
        clock.sleep(300);
        assert_eq!(budgets.exhausted(), Some(Exhausted::Total));
    }

    #[test]
    fn a_sleep_before_a_wait_in_work_is_taken_out_of_work_once() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 500, 500, 5000));
        budgets.begin_work();
        clock.advance(10);
        clock.sleep(200);
        {
            let mut wait = budgets.wait(WaitKind::Admission);
            clock.advance(20);
            clock.sleep(300);
            wait.tick();
        }
        assert_eq!(budgets.waited(WaitKind::Admission), Duration::from_secs(20));
        assert_eq!(budgets.worked(), Duration::from_secs(10));
        assert_eq!(budgets.suspended_ms(), 200_000);
    }

    #[test]
    fn a_sleep_in_a_wait_before_work_leaves_work_whole() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 500, 500, 5000));
        {
            let mut wait = budgets.wait(WaitKind::Disk);
            clock.advance(5);
            clock.sleep(900);
            wait.tick();
        }
        assert_eq!(budgets.waited(WaitKind::Disk), Duration::from_secs(5));
        budgets.begin_work();
        assert_eq!(budgets.work_remaining(), Duration::from_secs(100));
    }

    #[test]
    fn a_sleep_in_a_base_run_is_not_taken_out_of_work_twice() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 500, 500, 5000));
        budgets.begin_work();
        {
            let _base = budgets.base_run();
            clock.advance(10);
            clock.sleep(90);
        }
        clock.advance(20);
        assert_eq!(budgets.worked(), Duration::from_secs(20));
        assert_eq!(budgets.work_remaining(), Duration::from_secs(80));
    }

    #[test]
    fn a_sleep_in_an_admission_wait_does_not_spend_the_admission_budget() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 100, 500, 5000));
        let mut wait = budgets.wait(WaitKind::Admission);
        clock.sleep(300);
        assert_eq!(wait.tick(), None, "a sleep alone never blocks");
        assert_eq!(budgets.waited(WaitKind::Admission), Duration::ZERO);
        clock.advance(60);
        assert_eq!(wait.tick(), None);
        assert_eq!(budgets.waited(WaitKind::Admission), Duration::from_secs(60));
        clock.advance(40);
        assert_eq!(wait.tick(), Some(Exhausted::AdmissionWait));
    }

    #[test]
    fn a_sleep_in_a_wait_past_the_total_ends_the_run_on_the_total() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 100, 500, 200));
        let mut wait = budgets.wait(WaitKind::Admission);
        clock.advance(10);
        clock.sleep(300);
        assert_eq!(wait.tick(), Some(Exhausted::Total));
        assert_eq!(budgets.waited(WaitKind::Admission), Duration::from_secs(10));
    }

    #[test]
    fn a_sleep_in_a_disk_wait_does_not_spend_the_disk_budget() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 500, 100, 5000));
        let mut wait = budgets.wait(WaitKind::Disk);
        clock.advance(30);
        clock.sleep(900);
        assert_eq!(wait.tick(), None);
        assert_eq!(budgets.waited(WaitKind::Disk), Duration::from_secs(30));
    }

    #[test]
    fn a_sleep_in_a_moving_wait_is_not_an_overrun() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 100, 500, 5000));
        let mut wait = budgets.moving_wait();
        clock.advance(50);
        clock.sleep(900);
        wait.tick();
        assert_eq!(budgets.overrun(), Duration::ZERO);
        assert_eq!(budgets.waited(WaitKind::Admission), Duration::from_secs(50));
    }

    #[test]
    fn a_wait_whose_gap_went_backwards_is_charged_whole() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(1000, 500, 500, 5000));
        let mut wait = budgets.wait(WaitKind::Disk);
        clock.advance(20);
        clock.awake_ahead(5);
        wait.tick();
        assert_eq!(budgets.waited(WaitKind::Disk), Duration::from_secs(20));
    }

    #[test]
    fn a_clock_with_no_awake_reading_charges_as_before() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 300));
        budgets.begin_work();
        clock.advance(100);
        assert_eq!(budgets.exhausted(), Some(Exhausted::Work));
        let waits_clock = ManualClock::new();
        let waits = Budgets::start(waits_clock.clone(), limits(100, 50, 50, 300));
        let mut wait = waits.wait(WaitKind::Admission);
        waits_clock.advance(30);
        wait.tick();
        assert_eq!(waits.waited(WaitKind::Admission), Duration::from_secs(30));
    }

    #[test]
    fn the_total_binds_when_it_is_the_smaller_remainder() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 60));
        assert_eq!(budgets.binding(), Exhausted::Total, "before work: total");
        budgets.begin_work();
        assert_eq!(
            budgets.binding(),
            Exhausted::Total,
            "60 s of total, 100 of work"
        );
        let roomy = Budgets::start(clock, limits(100, 50, 50, 300));
        roomy.begin_work();
        assert_eq!(roomy.binding(), Exhausted::Work);
    }

    #[test]
    fn a_moving_host_slot_wait_outlives_the_admission_budget_without_exhausting_it() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 300));
        budgets.begin_work();
        {
            let mut wait = budgets.moving_wait();
            clock.advance(80);
            assert_eq!(
                wait.tick(),
                None,
                "a moving line is not ended by the budget"
            );
            assert_eq!(
                budgets.exhausted(),
                None,
                "and a grant is not followed by a block"
            );
        }
        assert!(budgets.waited(WaitKind::Admission) < Duration::from_secs(50));
        assert_eq!(
            budgets.waited(WaitKind::Admission) + budgets.overrun(),
            Duration::from_secs(80),
            "every second is charged once"
        );
        assert!(budgets.overrun() >= Duration::from_secs(30));
        assert_eq!(
            budgets.total_remaining(),
            Duration::from_millis(250_001),
            "the overrun extends the total: 300 + 30.001 - 80"
        );
        assert_eq!(budgets.work_remaining(), Duration::from_secs(100));
    }

    #[test]
    fn a_moving_wait_past_the_admission_budget_leaves_the_total_flat() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 300));
        budgets.begin_work();
        let mut wait = budgets.moving_wait();
        clock.advance(60);
        assert_eq!(wait.tick(), None);
        let flat = budgets.total_remaining();
        assert_eq!(flat, Duration::from_millis(250_001), "300 + 10.001 - 60");
        clock.advance(3600);
        assert_eq!(wait.tick(), None, "a moving line of any length goes on");
        assert_eq!(budgets.total_remaining(), flat);
        assert_eq!(budgets.exhausted(), None);
        drop(wait);
        assert_eq!(budgets.work_remaining(), Duration::from_secs(100));
        clock.advance(10);
        assert_eq!(
            budgets.total_remaining(),
            Duration::from_millis(240_001),
            "work after the wait draws on the extended total"
        );
    }

    #[test]
    fn the_total_ends_a_host_slot_wait_only_inside_the_admission_budget() {
        let clock = ManualClock::new();
        // A total smaller than the admission budget is spent before any
        // overrun accrues, so it still ends the wait.
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 40));
        let mut wait = budgets.moving_wait();
        clock.advance(41);
        assert_eq!(wait.tick(), Some(Exhausted::Total));
        drop(wait);

        // Past the admission budget the overrun extends the total: elapsed
        // time beyond `total` is no longer an exhaustion while the line moves.
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 120));
        let mut wait = budgets.moving_wait();
        clock.advance(121);
        assert_eq!(wait.tick(), None, "elapsed past the total, line moving");
        assert_eq!(budgets.exhausted(), None);
        clock.advance(500);
        assert_eq!(wait.tick(), None);
        assert_eq!(
            budgets.total_remaining(),
            Duration::from_millis(70_001),
            "total - admission_wait + 1 ms, however long the wait"
        );
        drop(wait);
        clock.advance(71);
        assert_eq!(
            budgets.exhausted(),
            Some(Exhausted::Total),
            "past total + overrun the total is spent"
        );
    }

    #[test]
    fn a_grant_at_once_after_an_overrun_spends_nothing() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 1000));
        {
            let mut wait = budgets.moving_wait();
            clock.advance(80);
            assert_eq!(wait.tick(), None);
        }
        // A model-work admission granted on its first ask: never ticked.
        {
            let queued = LazyWait::new(&budgets, WaitKind::Admission);
            clock.advance(5);
            drop(queued);
        }
        let mut next = budgets.moving_wait();
        clock.advance(1);
        assert_eq!(
            next.tick(),
            None,
            "a host-slot wait is not ended by a grant that never queued"
        );
        assert_eq!(budgets.exhausted(), None);
        // Queued for real, the coordinator still spends the last millisecond.
        drop(next);
        let mut queued = LazyWait::new(&budgets, WaitKind::Admission);
        assert_eq!(queued.tick(), None);
        clock.advance(1);
        assert_eq!(queued.tick(), Some(Exhausted::AdmissionWait));
    }

    #[test]
    fn the_coordinator_queue_keeps_its_exhaustion_after_an_overrun() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 50, 50, 1000));
        {
            let mut wait = budgets.moving_wait();
            clock.advance(80);
            assert_eq!(wait.tick(), None);
        }
        let mut coordinator = budgets.wait(WaitKind::Admission);
        clock.advance(1);
        assert_eq!(
            coordinator.tick(),
            Some(Exhausted::AdmissionWait),
            "the host-slot overrun left the budget one millisecond short, and the coordinator spends it"
        );
    }

    fn check(label: &str) -> Spender {
        Spender::Check(Some(NamedCheck {
            label: label.to_string(),
            command: format!("run {label}"),
        }))
    }

    const fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_spender_after_a_slot_wait_holds_only_its_awake_work() {
        let clock = SleepingClock::new();
        let budgets = Budgets::start(clock.clone(), limits(10_000, 500, 500, 30_000));
        budgets.begin_work();
        {
            let mut wait = budgets.moving_wait();
            clock.advance(200);
            wait.tick();
        }
        {
            let _spending = budgets.spending(check("a"));
            clock.advance(60);
            clock.sleep(900);
        }
        let spend = budgets.work_spend();
        assert_eq!(spend.checks, secs(60));
        assert_eq!(spend.other, Duration::ZERO);
        assert_eq!(spend.longest_check.expect("named").time, secs(60));
    }

    #[test]
    fn another_threads_wait_leaves_a_spender_unchanged_and_floors_other() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(10_000, 5000, 500, 30_000));
        budgets.begin_work();
        {
            let _spending = budgets.spending(Spender::Worker);
            let mut wait = budgets.wait(WaitKind::Admission);
            clock.advance(100);
            wait.tick();
        }
        let spend = budgets.work_spend();
        assert_eq!(spend.workers, secs(100));
        assert_eq!(spend.other, Duration::ZERO, "parts exceed the work charged");
    }

    #[test]
    fn overlapping_spenders_record_the_union_once() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(10_000, 500, 500, 30_000));
        budgets.begin_work();
        {
            let _first = budgets.spending(check("a"));
            let _second = budgets.spending(check("b"));
            clock.advance(600);
        }
        let spend = budgets.work_spend();
        assert_eq!(spend.checks, secs(600));
    }

    #[test]
    fn the_time_passes_to_the_next_open_spender_and_each_try_ranks_by_its_own() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(10_000, 500, 500, 30_000));
        budgets.begin_work();
        let first = budgets.spending(Spender::Worker);
        clock.advance(10);
        let second = budgets.spending(check("b"));
        clock.advance(20);
        drop(first);
        clock.advance(5);
        drop(second);
        {
            let _again = budgets.spending(check("b"));
            clock.advance(15);
        }
        {
            let _review = budgets.spending(Spender::Review);
            clock.advance(3);
        }
        clock.advance(7);
        let spend = budgets.work_spend();
        assert_eq!(spend.workers, secs(30));
        assert_eq!(spend.checks, secs(20));
        assert_eq!(spend.review, secs(3));
        assert_eq!(spend.other, secs(7));
        assert_eq!(
            spend.longest_check,
            Some(LongestCheck {
                command: "run b".to_string(),
                time: secs(40),
                tries: 2,
            })
        );
    }

    #[test]
    fn nothing_is_recorded_before_work_begins_or_on_a_total_only_view() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(10_000, 500, 500, 30_000));
        {
            let _early = budgets.spending(check("a"));
            clock.advance(10);
        }
        budgets.begin_work();
        {
            let base = budgets.base_run();
            let _baseline = base.budgets().spending(check("a"));
            clock.advance(10);
        }
        assert_eq!(budgets.work_spend(), WorkSpend::default());
    }

    #[test]
    fn a_moving_wait_with_no_admission_limit_is_charged_as_before() {
        let clock = ManualClock::new();
        let budgets = Budgets::start(clock.clone(), limits(100, 0, 50, 1000));
        let mut wait = budgets.moving_wait();
        clock.advance(40);
        assert_eq!(wait.tick(), None);
        drop(wait);
        assert_eq!(budgets.waited(WaitKind::Admission), Duration::from_secs(40));
        assert_eq!(budgets.overrun(), Duration::ZERO);
    }
}
