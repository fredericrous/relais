//! One process-wide bound on the git processes a programme scan runs.
//!
//! A scan reads many repositories, each on threads per linked worktree, per
//! programme slug and per programme; every thread spawns git. Threads cost
//! no file descriptor, the git child does: about [`FDS_PER_GIT`] while it
//! starts. The bound therefore sits at the spawn, where every load, nested
//! scope and `par_map` passes, and not around the loads: a permit is held
//! for one git process only and never while waiting on another permit, so
//! the nested scopes cannot deadlock on it. That holds only while no
//! closure passed to [`Gate::run`] calls `run` or `permit` again: a nested
//! call would wait on its own permit.
//!
//! Gates made by [`Gate::budgeted`] share the permits of the gate they are
//! made from, so the bound holds over all of them.
//!
//! A gate may also hold a budget ([`Gate::budgeted`]): the total time during
//! which at least one of its processes runs. A caller asks [`Gate::wall`] how
//! long its process may run, and a budget that ran out is remembered
//! ([`Gate::was_cut`]) even where the caller's failure is read as an answer.
//!
//! An origin read waits on the disk and not the CPU, so its permit comes from
//! the same pool under a higher ceiling ([`Ceiling::Origin`]), bounded by
//! descriptors and not by cores: a hung one then holds back no other origin
//! read. The pool is one, so ordinary git waits while the processes running,
//! origin reads included, are at the gate's limit: the drive's wide listing
//! ends before its other git starts.
//!
//! A gate also holds the `git remote get-url origin` reads that resolve
//! checkout names ([`OriginReads`]): each checkout's answer, and one wall on
//! their busy time in sum, shared with every gate made from it.

use greenlift_core::procs::ProcessEnd;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The descriptors one `run_with_timeout` spawn holds at its peak: the
/// stdin, stdout and stderr pipes (two ends each while the child starts)
/// and the exec-error pipe.
const FDS_PER_GIT: u64 = 8;

/// Descriptors left for what the scan reads without git (`read_dir`,
/// `read_to_string`), on top of those already open when the gate is sized.
const RESERVE: u64 = 32;

/// How many git processes run at once per core when descriptors allow it.
/// Git calls here wait on process start, not on the CPU.
const PER_CORE: usize = 4;

/// The most origin reads that run at once where the core limit is lower.
// holds-until: fewer than this many checkouts hang at once (fewer under a low
// open-file limit); past that, hung checkouts must be remembered across passes.
const ORIGIN_CEILING: usize = 64;

/// Which limit a caller's permit is counted against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::programme) enum Ceiling {
    /// Ordinary git: the gate's limit.
    Git,
    /// A read of a checkout's origin.
    Origin,
}

/// A counting semaphore over git spawns.
#[derive(Debug)]
pub struct Gate {
    limit: usize,
    /// The ceiling of [`Ceiling::Origin`] permits, never under `limit`.
    origin_limit: usize,
    /// The busy time all its processes share; `None` for no budget.
    budget: Option<Duration>,
    /// Shared with every gate [`Gate::budgeted`] makes from this one.
    permits: Arc<Permits>,
    /// This gate's own processes, busy time and cut.
    state: Mutex<State>,
    /// Whole answers of reads that name git objects by id, which cannot
    /// change, so nothing expires (`load::git_objects` is the one writer
    /// and reader).
    // holds-until: a gate outlives one command; then the memo, which grows
    // with each distinct read, needs a bound.
    /// Shared with every gate [`Gate::budgeted`] makes from this one, so a
    /// pass reads from memory what the round's ordering already read.
    memo: Arc<Mutex<HashMap<ReadKey, ProcessEnd>>>,
    /// The git common directory of each directory asked about, which does
    /// not move while the directory stands (`load::git_common_dir` is the one
    /// writer and reader). Shared as `memo` is.
    // holds-until: a gate outlives one command; then a directory replaced by
    // another repository's needs its entry dropped.
    common_dirs: Arc<Mutex<HashMap<PathBuf, PathBuf>>>,
    /// The origin reads of the command. Shared as `memo` is, so every
    /// resolution of every pass draws on one wall.
    // holds-until: a gate outlives one command; then a checkout's remembered
    // origin, and a spent wall, need an expiry.
    origin_reads: Arc<(Mutex<OriginReads>, Condvar)>,
    /// The arguments of each git process a load started, for tests to count.
    #[cfg(test)]
    spawns: Mutex<Vec<Vec<String>>>,
    /// While set, every git call fails as out of file descriptors, without
    /// starting git.
    #[cfg(test)]
    pub(in crate::programme) out_of_files: Arc<std::sync::atomic::AtomicBool>,
    /// Called before each git process of a load starts.
    #[cfg(test)]
    pub(in crate::programme) on_spawn: Option<tests::OnSpawn>,
}

/// What an answer is remembered under.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(in crate::programme) struct ReadKey {
    pub(in crate::programme) repo: PathBuf,
    pub(in crate::programme) args: Vec<String>,
    pub(in crate::programme) stdin: Option<String>,
}

/// The permits of a gate and of those made from it.
#[derive(Debug, Default)]
struct Permits {
    held: Mutex<Held>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct Held {
    /// Permits held.
    running: usize,
    /// Callers waiting for the permits to drain before their one retry; new
    /// callers wait behind them, so the drain ends.
    draining: usize,
    /// The one permit held is a retry's, which nothing joins.
    alone: bool,
}

impl Permits {
    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, held: MutexGuard<'a, Held>) -> MutexGuard<'a, Held> {
        self.changed
            .wait(held)
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug, Default)]
struct State {
    /// This gate's processes that run, which alone start and stop `busy`.
    running: usize,
    busy: Busy,
    cut: Cut,
}

/// Whether the budget refused or shortened a call to its end, and the step a
/// caller saw it at first.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Cut {
    #[default]
    None,
    /// Cut, and no caller has named the step yet.
    Unnamed,
    At(&'static str),
}

impl State {
    /// One more process runs from `now`.
    fn enter(&mut self, now: Instant) {
        self.running += 1;
        self.busy.start(now);
    }

    /// One of its processes ended at `now`.
    fn leave(&mut self, now: Instant) {
        self.running -= 1;
        if self.running == 0 {
            self.busy.stop(now);
        }
    }

    fn mark_cut(&mut self) {
        if self.cut == Cut::None {
            self.cut = Cut::Unnamed;
        }
    }
}

/// The time a gate has been busy, on the instants its caller read.
#[derive(Debug, Default, Clone, Copy)]
struct Busy {
    spent: Duration,
    /// When the gate last went from idle to busy, while it still is.
    since: Option<Instant>,
}

impl Busy {
    fn start(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    fn stop(&mut self, now: Instant) {
        self.spent = self.used(now);
        self.since = None;
    }

    fn used(&self, now: Instant) -> Duration {
        let running = self.since.map(|since| now.saturating_duration_since(since));
        self.spent.saturating_add(running.unwrap_or_default())
    }
}

/// The wall the `git remote get-url origin` reads of one command share
/// (`load::origins`): one git read's own wall, so that hung checkouts cost
/// what one did, however many names resolve by origin.
const ORIGIN_READS_WALL: Duration = Duration::from_secs(30);

/// The origin reads of one command: each checkout's answer, the busy time
/// they share, and the checkouts left unread by their wall.
#[derive(Debug)]
struct OriginReads {
    wall: Duration,
    running: usize,
    busy: Busy,
    answers: HashMap<PathBuf, ProcessEnd>,
    /// Checkouts whose read is under way: a second caller waits for it.
    asking: BTreeSet<PathBuf>,
    /// Checkouts whose read ran into a wall.
    timed_out: BTreeSet<PathBuf>,
    /// Checkouts not read: the wall was spent before their read started, or
    /// cut its limit short.
    refused: BTreeSet<PathBuf>,
    /// Checkouts the drive pass that started this command could not read:
    /// none is read here. Kept apart from this gate's own two sets.
    inherited: OriginsUnread,
}

impl Default for OriginReads {
    fn default() -> Self {
        Self {
            wall: ORIGIN_READS_WALL,
            running: 0,
            busy: Busy::default(),
            answers: HashMap::new(),
            asking: BTreeSet::new(),
            timed_out: BTreeSet::new(),
            refused: BTreeSet::new(),
            inherited: OriginsUnread::default(),
        }
    }
}

impl OriginReads {
    /// Counts one more read as running from `now` in the shared busy time, and
    /// returns what is left of the wall; `None`, and nothing counted, once it
    /// is spent.
    fn start(&mut self, now: Instant) -> Option<Duration> {
        let left = self.wall.saturating_sub(self.busy.used(now));
        if left.is_zero() {
            return None;
        }
        self.running += 1;
        self.busy.start(now);
        Some(left)
    }

    /// One of the running reads ended at `now`.
    fn end(&mut self, now: Instant) {
        self.running -= 1;
        if self.running == 0 {
            self.busy.stop(now);
        }
    }
}

/// The checkouts the origin reads of a command left unread, each in path
/// order.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OriginsUnread {
    /// Their read ran into its own wall.
    pub timed_out: Vec<PathBuf>,
    /// The shared wall was spent before their read started, or cut it short.
    pub not_read: Vec<PathBuf>,
}

/// What [`Gate::ask_origin`] found for a checkout.
#[derive(Debug)]
pub(in crate::programme) enum OriginAsk<'a> {
    /// Its answer earlier in this command.
    Answered(ProcessEnd),
    /// This caller reads it; others wait until the ticket drops.
    Mine(OriginTicket<'a>),
}

/// The one caller reading a checkout's origin. Dropped without an answer
/// (a spawn failure, a cut), it lets the next caller read again.
#[derive(Debug)]
pub(in crate::programme) struct OriginTicket<'a> {
    gate: &'a Gate,
    checkout: PathBuf,
}

impl OriginTicket<'_> {
    /// Keeps the answer for the rest of the command; one that ran into a
    /// wall leaves the checkout unread: timed out, or not read when it was
    /// `cut_short` (it started with under half the shared wall left).
    pub(in crate::programme) fn answer(self, answer: ProcessEnd, cut_short: bool) {
        let mut reads = self.gate.origin_reads();
        if matches!(answer.ended, greenlift_core::procs::Ended::TimedOut) {
            if cut_short {
                reads.refused.insert(self.checkout.clone());
            } else {
                reads.timed_out.insert(self.checkout.clone());
            }
        }
        reads.answers.insert(self.checkout.clone(), answer);
    }
}

impl Drop for OriginTicket<'_> {
    fn drop(&mut self) {
        self.gate.origin_reads().asking.remove(&self.checkout);
        self.gate.origin_reads.1.notify_all();
    }
}

/// One origin read under way, counted in the shared busy time until it
/// drops.
#[derive(Debug)]
pub(in crate::programme) struct OriginRead<'a> {
    gate: &'a Gate,
    /// What was left of the shared wall when it started.
    pub(in crate::programme) left: Duration,
}

impl Drop for OriginRead<'_> {
    fn drop(&mut self) {
        self.gate.origin_reads().end(Instant::now());
    }
}

/// How long one process of a gate may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowance {
    pub limit: Duration,
    /// The budget left is less than the call's own limit, so running into
    /// `limit` is a cut.
    pub shortened: bool,
}

/// What a call with its `own` limit may take when `left` of the budget
/// remains; `None` when nothing does.
fn allowance(own: Duration, left: Duration) -> Option<Allowance> {
    (!left.is_zero()).then(|| Allowance {
        limit: own.min(left),
        shortened: left < own,
    })
}

impl Gate {
    /// A gate that lets `limit` processes run at once (at least one).
    pub fn new(limit: usize) -> Self {
        Self {
            limit: limit.max(1),
            origin_limit: limit.max(1),
            budget: None,
            permits: Arc::new(Permits::default()),
            state: Mutex::new(State::default()),
            memo: Arc::new(Mutex::new(HashMap::new())),
            common_dirs: Arc::new(Mutex::new(HashMap::new())),
            origin_reads: Arc::default(),
            #[cfg(test)]
            spawns: Mutex::new(Vec::new()),
            #[cfg(test)]
            out_of_files: Arc::default(),
            #[cfg(test)]
            on_spawn: None,
        }
    }

    /// A new gate of the same limit whose processes share `wall` of busy
    /// time. It shares this one's permits and what it remembers: the reads by
    /// object id and the git common directories.
    pub fn budgeted(&self, wall: Duration) -> Self {
        Self {
            budget: Some(wall),
            origin_limit: self.origin_limit,
            permits: Arc::clone(&self.permits),
            memo: Arc::clone(&self.memo),
            common_dirs: Arc::clone(&self.common_dirs),
            origin_reads: Arc::clone(&self.origin_reads),
            #[cfg(test)]
            out_of_files: Arc::clone(&self.out_of_files),
            #[cfg(test)]
            on_spawn: self.on_spawn.clone(),
            ..Self::new(self.limit)
        }
    }

    /// The budget, when the gate holds one.
    pub fn budget(&self) -> Option<Duration> {
        self.budget
    }

    /// How long a process with its `own` limit may run now, asked under its
    /// permit; `None`, which is a cut, when the budget is spent.
    pub fn wall(&self, own: Duration) -> Option<Allowance> {
        let Some(budget) = self.budget else {
            return Some(Allowance {
                limit: own,
                shortened: false,
            });
        };
        let mut state = self.lock();
        let left = budget.saturating_sub(state.busy.used(Instant::now()));
        let allowed = allowance(own, left);
        if allowed.is_none() {
            state.mark_cut();
        }
        allowed
    }

    /// Records that a process ran into a wall the budget had shortened.
    pub(crate) fn cut(&self) {
        self.lock().mark_cut();
    }

    /// Whether the budget ever cut a call.
    pub fn was_cut(&self) -> bool {
        self.lock().cut != Cut::None
    }

    /// Names `step` as where the cut happened, if there was one and no step
    /// is named yet. Called after each step that reads through the gate.
    pub fn note_cut_at(&self, step: &'static str) {
        let mut state = self.lock();
        if state.cut == Cut::Unnamed {
            state.cut = Cut::At(step);
        }
    }

    /// The first step [`Gate::note_cut_at`] saw the cut at.
    pub fn cut_at(&self) -> Option<&'static str> {
        match self.lock().cut {
            Cut::At(step) => Some(step),
            Cut::None | Cut::Unnamed => None,
        }
    }

    pub(in crate::programme) fn remembered(&self, key: &ReadKey) -> Option<ProcessEnd> {
        let memo = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
        memo.get(key).cloned()
    }

    pub(in crate::programme) fn remember(&self, key: ReadKey, answer: ProcessEnd) {
        let mut memo = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
        memo.insert(key, answer);
    }

    pub(in crate::programme) fn remembered_common_dir(&self, dir: &Path) -> Option<PathBuf> {
        let common_dirs = self
            .common_dirs
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        common_dirs.get(dir).cloned()
    }

    pub(in crate::programme) fn remember_common_dir(&self, dir: PathBuf, common: PathBuf) {
        let mut common_dirs = self
            .common_dirs
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        common_dirs.insert(dir, common);
    }

    fn origin_reads(&self) -> MutexGuard<'_, OriginReads> {
        self.origin_reads
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// `checkout`'s answer earlier in this command, else the ticket to read
    /// it. While another caller reads it, this one waits for that read to
    /// end; call it holding no git permit.
    pub(in crate::programme) fn ask_origin(&self, checkout: &Path) -> OriginAsk<'_> {
        let mut reads = self.origin_reads();
        loop {
            if let Some(answer) = reads.answers.get(checkout) {
                return OriginAsk::Answered(answer.clone());
            }
            if !reads.asking.contains(checkout) {
                reads.asking.insert(checkout.to_path_buf());
                return OriginAsk::Mine(OriginTicket {
                    gate: self,
                    checkout: checkout.to_path_buf(),
                });
            }
            reads = self
                .origin_reads
                .1
                .wait(reads)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Starts `checkout`'s origin read in the shared busy time, with what is
    /// left of the wall; `None`, and the checkout unread, once it is spent.
    /// `None` too for an inherited unread checkout, which joins neither of
    /// this gate's own sets.
    /// Asked under the git permit, so a wait for one is not counted.
    pub(in crate::programme) fn origin_read(&self, checkout: &Path) -> Option<OriginRead<'_>> {
        let mut reads = self.origin_reads();
        // Read under the lock, as `OriginRead::drop` does, so a read that ends
        // while this one waits for the lock is not counted twice.
        let now = Instant::now();
        let inherited = &reads.inherited;
        if inherited
            .timed_out
            .iter()
            .chain(&inherited.not_read)
            .any(|unread| unread == checkout)
        {
            return None;
        }
        let Some(left) = reads.start(now) else {
            reads.refused.insert(checkout.to_path_buf());
            return None;
        };
        Some(OriginRead { gate: self, left })
    }

    /// Takes the checkouts a drive pass could not read, each by its
    /// canonical path: neither this gate nor one that shares its reads
    /// starts an origin read there.
    pub fn inherit_unread(&self, unread: OriginsUnread) {
        self.origin_reads().inherited = unread;
    }

    /// What [`Gate::inherit_unread`] was given.
    pub(in crate::programme) fn inherited_unread(&self) -> OriginsUnread {
        self.origin_reads().inherited.clone()
    }

    /// The wall the origin reads of this command share.
    pub fn origin_reads_wall(&self) -> Duration {
        self.origin_reads().wall
    }

    /// The checkouts whose origin read ran into its own wall, and those the
    /// shared wall left unread: a name they might claim was not matched to
    /// them. A checkout skipped
    /// because an earlier one had already failed its resolution is in neither.
    pub fn origins_unread(&self) -> OriginsUnread {
        let reads = self.origin_reads();
        let refused = reads.refused.difference(&reads.timed_out);
        OriginsUnread {
            timed_out: reads.timed_out.iter().cloned().collect(),
            not_read: refused.cloned().collect(),
        }
    }

    #[cfg(test)]
    pub(in crate::programme) fn set_origin_reads_wall(&self, wall: Duration) {
        self.origin_reads().wall = wall;
    }

    /// Sets the busy time the origin reads have spent so far.
    #[cfg(test)]
    pub(in crate::programme) fn set_origin_reads_spent(&self, spent: Duration) {
        self.origin_reads().busy.spent = spent;
    }

    #[cfg(test)]
    pub(in crate::programme) fn note_spawn(
        &self,
        repo: &Path,
        args: &[&str],
    ) -> Result<tests::Running, greenlift_core::procs::RunError> {
        let mut spawns = self.spawns.lock().unwrap_or_else(PoisonError::into_inner);
        spawns.push(args.iter().map(|arg| (*arg).to_string()).collect());
        drop(spawns);
        match &self.on_spawn {
            Some(tests::OnSpawn(probe)) => probe(repo, args),
            None => Ok(None),
        }
    }

    /// How many processes were started whose arguments begin with `prefix`.
    #[cfg(test)]
    pub(in crate::programme) fn spawned(&self, prefix: &[&str]) -> usize {
        let spawns = self.spawns.lock().unwrap_or_else(PoisonError::into_inner);
        let begins = |args: &&Vec<String>| {
            args.len() >= prefix.len() && args.iter().zip(prefix).all(|(a, p)| a == p)
        };
        spawns.iter().filter(begins).count()
    }

    /// How many processes the gate lets run at once.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// How many processes may run at once when one more origin read starts.
    pub fn origin_limit(&self) -> usize {
        self.origin_limit
    }

    #[cfg(test)]
    pub(in crate::programme) fn set_origin_limit(&mut self, limit: usize) {
        self.origin_limit = limit.max(self.limit);
    }

    /// A permit for one process, held until the guard drops; waits while
    /// the permits are all held or draining.
    pub fn permit(&self) -> Permit<'_> {
        self.permit_within(Ceiling::Git)
    }

    /// [`Gate::permit`] counted against `ceiling`.
    fn permit_within(&self, ceiling: Ceiling) -> Permit<'_> {
        let limit = match ceiling {
            Ceiling::Git => self.limit,
            Ceiling::Origin => self.origin_limit,
        };
        let mut held = self.permits.lock();
        while held.running >= limit || held.draining > 0 || held.alone {
            held = self.permits.wait(held);
        }
        self.enter(held)
    }

    /// A permit taken once no other is held, by this gate or one that shares
    /// its permits. The caller must hold none: it waits for every permit to
    /// come back. The wait is bounded because every holder is: a git call
    /// ends within `GIT_TIMEOUT`, a fetch within its backstop, so one slow
    /// fetch can hold the whole scan for up to that backstop while a retry
    /// drains. While it waits, new callers of [`Gate::permit`] wait behind
    /// it, so the drain ends; callers draining at once run one after the
    /// other.
    fn permit_alone(&self) -> Permit<'_> {
        let mut held = self.permits.lock();
        held.draining += 1;
        while held.running > 0 {
            held = self.permits.wait(held);
        }
        held.draining -= 1;
        held.alone = true;
        self.enter(held)
    }

    fn enter(&self, mut held: MutexGuard<'_, Held>) -> Permit<'_> {
        held.running += 1;
        drop(held);
        self.lock().enter(Instant::now());
        Permit { gate: self }
    }

    /// Runs `spawn` under a permit. When it fails with `out_of_files`
    /// (EMFILE or ENFILE), the permit is released, the gate drains, and
    /// `spawn` runs once more alone; its second answer is returned as it is.
    pub fn run<T, E>(
        &self,
        spawn: impl FnMut() -> Result<T, E>,
        out_of_files: impl Fn(&E) -> bool,
    ) -> Result<T, E> {
        self.run_within(Ceiling::Git, spawn, out_of_files)
    }

    /// [`Gate::run`] with its first permit counted against `ceiling`.
    pub(in crate::programme) fn run_within<T, E>(
        &self,
        ceiling: Ceiling,
        mut spawn: impl FnMut() -> Result<T, E>,
        out_of_files: impl Fn(&E) -> bool,
    ) -> Result<T, E> {
        let first = {
            let _permit = self.permit_within(ceiling);
            spawn()
        };
        match first {
            Err(error) if out_of_files(&error) => {
                let _permit = self.permit_alone();
                spawn()
            }
            other => other,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One running process's place in a [`Gate`], given back on drop, so a
/// panic in the work still frees it.
#[derive(Debug)]
pub struct Permit<'a> {
    gate: &'a Gate,
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        self.gate.lock().leave(Instant::now());
        let mut held = self.gate.permits.lock();
        held.running -= 1;
        // A retry's permit is the only one held while it lasts.
        held.alone = false;
        drop(held);
        self.gate.permits.changed.notify_all();
    }
}

impl Gate {
    /// The gate for this process: sized from the cores and from the
    /// descriptors its open-file limit leaves, measured now. Built once at a
    /// command's entry and passed to every git call of the scan.
    pub fn for_open_files() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Self::sized_for(cores, soft_limit(), open_descriptors())
    }

    /// The gate for a machine of `cores` whose open-file limit is `soft`, with
    /// `open` descriptors held. Its origin ceiling is [`ORIGIN_CEILING`] or
    /// what the descriptors allow, and its limit where that is higher.
    fn sized_for(cores: usize, soft: Option<u64>, open: u64) -> Self {
        let mut gate = Self::new(limit_for(cores, soft, open));
        gate.origin_limit = allowed_by_files(soft, open)
            .min(ORIGIN_CEILING)
            .max(gate.limit);
        gate
    }
}

/// `min(cores × PER_CORE, (soft − open − RESERVE) / FDS_PER_GIT)`, at
/// least 1; with no known soft limit, the core term alone.
pub fn limit_for(cores: usize, soft: Option<u64>, open: u64) -> usize {
    let by_cores = cores.max(1).saturating_mul(PER_CORE);
    by_cores.min(allowed_by_files(soft, open)).max(1)
}

/// How many git processes the descriptors left can start at once; no bound
/// with no known soft limit.
fn allowed_by_files(soft: Option<u64>, open: u64) -> usize {
    soft.map_or(usize::MAX, |soft| {
        let free = soft.saturating_sub(open.saturating_add(RESERVE)) / FDS_PER_GIT;
        usize::try_from(free).unwrap_or(usize::MAX)
    })
}

/// The soft `RLIMIT_NOFILE`, when the platform has one and it is finite.
pub fn soft_limit() -> Option<u64> {
    greenlift_core::procs::soft_open_file_limit()
}

/// Assumed open when `/dev/fd` cannot be listed.
const OPEN_UNKNOWN: u64 = 64;

/// The descriptors this process holds now, from `/dev/fd` less the one the
/// listing itself opens; [`OPEN_UNKNOWN`] where it cannot be listed. A
/// snapshot: the gate is sized once.
fn open_descriptors() -> u64 {
    std::fs::read_dir("/dev/fd").map_or(OPEN_UNKNOWN, |entries| {
        u64::try_from(entries.count())
            .unwrap_or(u64::MAX)
            .saturating_sub(1)
    })
}

/// Whether `error` is the process (EMFILE) or the system (ENFILE) running
/// out of file descriptors.
pub(crate) fn is_out_of_files(error: &std::io::Error) -> bool {
    greenlift_core::procs::out_of_descriptors(error)
}

/// What `list` and `next` print once when directories were skipped for
/// lack of file descriptors: a headline, at most three paths on indented
/// lines and `+N more`, then the remedy; every line under 80 columns but
/// the paths.
pub fn skipped_summary(skipped: &[PathBuf], soft: Option<u64>) -> String {
    let count = skipped.len();
    let noun = if count == 1 {
        "directory"
    } else {
        "directories"
    };
    let limit = soft.map_or_else(String::new, |soft| format!(" (ulimit -n is {soft})"));
    let raise = soft.map_or(4096, |soft| soft.saturating_mul(4).max(4096));
    let mut out = format!("greenlift: {count} {noun} skipped: too many open files{limit}\n");
    for path in skipped.iter().take(SHOWN) {
        let _ = writeln!(out, "  {}", path.display());
    }
    if count > SHOWN {
        let _ = writeln!(out, "  +{} more", count - SHOWN);
    }
    let _ = writeln!(
        out,
        "  raise the limit and rerun, e.g. ulimit -n {raise} (max: ulimit -Hn)"
    );
    out
}

/// How many skipped paths the summary names.
const SHOWN: usize = 3;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Barrier;
    use std::time::Duration;

    /// What a test does as a git process starts: an error stands for the spawn's
    /// own, and what it returns is dropped once the process has ended.
    #[derive(Clone)]
    pub(in crate::programme) struct OnSpawn(pub(in crate::programme) Arc<SpawnProbe>);

    pub(in crate::programme) type SpawnProbe =
        dyn Fn(&Path, &[&str]) -> Result<Running, greenlift_core::procs::RunError> + Send + Sync;

    /// Held while the process runs.
    pub(in crate::programme) type Running = Option<Box<dyn std::any::Any>>;

    impl std::fmt::Debug for OnSpawn {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("OnSpawn")
        }
    }

    /// Counts the tasks inside the gate and keeps the highest count seen.
    #[derive(Default)]
    struct Inside {
        now: AtomicUsize,
        peak: AtomicUsize,
    }

    impl Inside {
        fn enter(&self) {
            let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(now, Ordering::SeqCst);
        }
        fn leave(&self) {
            self.now.fetch_sub(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_gate_of_two_runs_two_at_once_and_every_task_finishes() {
        let gate = Gate::new(2);
        let inside = Inside::default();
        let both_in = Barrier::new(2);
        let finished = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for task in 0..8 {
                let (gate, inside, both_in, finished) = (&gate, &inside, &both_in, &finished);
                scope.spawn(move || {
                    let _permit = gate.permit();
                    inside.enter();
                    // The first two in wait for each other, so two must
                    // be inside at once.
                    if task < 2 {
                        both_in.wait();
                    }
                    std::thread::sleep(Duration::from_millis(5));
                    inside.leave();
                    finished.fetch_add(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(inside.peak.load(Ordering::SeqCst), 2);
        assert_eq!(finished.load(Ordering::SeqCst), 8);
    }

    #[test]
    fn an_out_of_files_spawn_is_retried_once_alone_after_the_gate_drains() {
        let gate = Gate::new(4);
        let inside = Inside::default();
        let holder_in = Barrier::new(2);
        let tries = AtomicUsize::new(0);
        let alone_on_retry = std::sync::Mutex::new(None);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _permit = gate.permit();
                inside.enter();
                holder_in.wait();
                // Hold on until the caller drains: its retry must not run
                // while this permit is held.
                let deadline = std::time::Instant::now() + Duration::from_secs(30);
                while gate.permits.lock().draining == 0 {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the caller never drained"
                    );
                    std::thread::yield_now();
                }
                assert_eq!(tries.load(Ordering::SeqCst), 1, "no retry while held");
                inside.leave();
            });
            holder_in.wait();
            let answer: Result<(), &str> = gate.run(
                || {
                    let attempt = tries.fetch_add(1, Ordering::SeqCst);
                    if attempt == 1 {
                        *alone_on_retry.lock().unwrap() =
                            Some(inside.now.load(Ordering::SeqCst) == 0);
                    }
                    Err("emfile")
                },
                |error| *error == "emfile",
            );
            assert_eq!(answer, Err("emfile"), "the second failure is returned");
        });
        assert_eq!(tries.load(Ordering::SeqCst), 2, "retried exactly once");
        assert_eq!(*alone_on_retry.lock().unwrap(), Some(true));
    }

    #[test]
    fn a_retry_that_succeeds_returns_the_success() {
        let gate = Gate::new(1);
        let tries = AtomicUsize::new(0);
        let answer = gate.run(
            || match tries.fetch_add(1, Ordering::SeqCst) {
                0 => Err("emfile"),
                _ => Ok(7),
            },
            |error| *error == "emfile",
        );
        assert_eq!(answer, Ok(7));
    }

    #[test]
    fn two_callers_draining_at_once_run_one_after_the_other() {
        let gate = Gate::new(4);
        let inside = Inside::default();
        let failed_once = Barrier::new(2);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                let (gate, inside, failed_once) = (&gate, &inside, &failed_once);
                scope.spawn(move || {
                    let tries = AtomicUsize::new(0);
                    let answer = gate.run(
                        || {
                            if tries.fetch_add(1, Ordering::SeqCst) == 0 {
                                failed_once.wait();
                                return Err(());
                            }
                            inside.enter();
                            std::thread::sleep(Duration::from_millis(20));
                            inside.leave();
                            Ok(())
                        },
                        |()| true,
                    );
                    assert_eq!(answer, Ok(()));
                });
            }
        });
        assert_eq!(inside.peak.load(Ordering::SeqCst), 1);
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn many_short_calls_spend_one_budget_and_idle_time_is_not_counted() {
        let start = Instant::now();
        let mut busy = Busy::default();
        for call in 0..10 {
            // One second busy, then nine idle.
            busy.start(start + 10 * call * SECOND);
            busy.stop(start + (10 * call + 1) * SECOND);
        }
        assert_eq!(busy.used(start + 1_000 * SECOND), 10 * SECOND);
    }

    #[test]
    fn overlapping_calls_count_once() {
        let start = Instant::now();
        let mut busy = Busy::default();
        busy.start(start);
        busy.start(start + 2 * SECOND);
        assert_eq!(busy.used(start + 3 * SECOND), 3 * SECOND);
        busy.stop(start + 4 * SECOND);
        assert_eq!(busy.used(start + 9 * SECOND), 4 * SECOND);
    }

    fn origin_reads_of(wall: Duration) -> OriginReads {
        OriginReads {
            wall,
            ..OriginReads::default()
        }
    }

    #[test]
    fn overlapping_origin_reads_count_once_and_shrink_what_is_left() {
        let start = Instant::now();
        let mut reads = origin_reads_of(10 * SECOND);
        assert_eq!(reads.start(start), Some(10 * SECOND));
        assert_eq!(reads.start(start + 2 * SECOND), Some(8 * SECOND));
        reads.end(start + 3 * SECOND);
        reads.end(start + 4 * SECOND);
        assert_eq!(reads.start(start + 4 * SECOND), Some(6 * SECOND));
    }

    #[test]
    fn idle_time_leaves_the_origin_wall_and_a_spent_one_refuses() {
        let start = Instant::now();
        let mut reads = origin_reads_of(3 * SECOND);
        assert_eq!(reads.start(start), Some(3 * SECOND));
        reads.end(start + SECOND);
        assert_eq!(reads.start(start + 100 * SECOND), Some(2 * SECOND));
        reads.end(start + 102 * SECOND);
        assert_eq!(reads.start(start + 200 * SECOND), None);
        assert_eq!(reads.running, 0);
    }

    #[test]
    fn a_call_gets_the_smaller_of_its_limit_and_what_is_left() {
        let own = 30 * SECOND;
        let given = |limit, shortened| Some(Allowance { limit, shortened });
        assert_eq!(allowance(own, 300 * SECOND), given(own, false));
        assert_eq!(allowance(own, own), given(own, false));
        assert_eq!(allowance(own, SECOND), given(SECOND, true));
        assert_eq!(allowance(own, Duration::ZERO), None);
    }

    #[test]
    fn a_spent_gate_refuses_and_remembers_where_it_was_seen_first() {
        let gate = Gate::new(2).budgeted(Duration::ZERO);
        gate.note_cut_at("before any call");
        assert!(!gate.was_cut());
        assert_eq!(gate.wall(SECOND), None);
        assert!(gate.was_cut());
        gate.note_cut_at("the first");
        gate.note_cut_at("the second");
        assert_eq!(gate.cut_at(), Some("the first"));
    }

    #[test]
    fn budgeted_gates_never_hold_more_permits_together_than_the_limit() {
        let whole = Gate::new(2);
        let inside = Inside::default();
        let both_in = Barrier::new(2);
        std::thread::scope(|scope| {
            for task in 0..8 {
                let (gate, inside, both_in) = (whole.budgeted(SECOND), &inside, &both_in);
                scope.spawn(move || {
                    let _permit = gate.permit();
                    inside.enter();
                    if task < 2 {
                        both_in.wait();
                    }
                    std::thread::yield_now();
                    inside.leave();
                });
            }
        });
        assert_eq!(inside.peak.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_retry_on_one_budgeted_gate_waits_for_anothers_process() {
        let whole = Gate::new(4);
        let (holder, retrier) = (whole.budgeted(SECOND), whole.budgeted(SECOND));
        let holder_in = Barrier::new(2);
        let tries = AtomicUsize::new(0);
        let released = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _permit = holder.permit();
                holder_in.wait();
                let deadline = Instant::now() + 30 * SECOND;
                while holder.permits.lock().draining == 0 {
                    assert!(Instant::now() < deadline, "the caller never drained");
                    std::thread::yield_now();
                }
                assert_eq!(tries.load(Ordering::SeqCst), 1, "no retry while held");
                released.store(true, Ordering::SeqCst);
            });
            holder_in.wait();
            let answer: Result<(), bool> = retrier.run(
                || {
                    if tries.fetch_add(1, Ordering::SeqCst) == 1 {
                        assert!(holder.permits.lock().alone, "another gate could join");
                    }
                    Err(released.load(Ordering::SeqCst))
                },
                |_| true,
            );
            assert_eq!(answer, Err(true), "the retry ran after the release");
        });
    }

    #[test]
    fn two_budgeted_gates_retrying_at_once_both_finish_one_after_the_other() {
        let whole = Gate::new(4);
        let inside = Inside::default();
        let failed_once = Barrier::new(2);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                let gate = whole.budgeted(SECOND);
                let (inside, failed_once) = (&inside, &failed_once);
                scope.spawn(move || {
                    let tries = AtomicUsize::new(0);
                    let answer = gate.run(
                        || {
                            if tries.fetch_add(1, Ordering::SeqCst) == 0 {
                                failed_once.wait();
                                return Err(());
                            }
                            inside.enter();
                            std::thread::yield_now();
                            inside.leave();
                            Ok(())
                        },
                        |()| true,
                    );
                    assert_eq!(answer, Ok(()));
                });
            }
        });
        assert_eq!(inside.peak.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_gates_busy_time_stops_with_its_own_last_process() {
        let whole = Gate::new(4);
        let (first, second) = (whole.budgeted(SECOND), whole.budgeted(SECOND));
        let one = first.permit();
        let other = second.permit();
        drop(one);
        assert!(first.lock().busy.since.is_none());
        assert!(second.lock().busy.since.is_some());
        drop(other);
        assert!(second.lock().busy.since.is_none());
    }

    #[test]
    fn a_panicking_task_gives_its_permit_back() {
        let gate = Gate::new(1);
        let panicked = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _permit = gate.permit();
                    panic!("a load broke");
                })
                .join()
                .is_err()
        });
        assert!(panicked);
        // The one permit is free again: this would wait forever otherwise.
        let _permit = gate.permit();
    }

    #[test]
    fn the_limit_follows_the_descriptors_left_then_the_cores() {
        assert_eq!(limit_for(8, Some(256), 10), 26);
        assert_eq!(limit_for(8, Some(64), 10), 2);
        assert_eq!(limit_for(8, Some(16), 10), 1);
        assert_eq!(limit_for(8, Some(5), 10), 1, "fewer than already open");
        assert_eq!(limit_for(8, None, 10), 32);
        assert_eq!(limit_for(8, Some(1_048_576), 10), 32);
        assert_eq!(
            limit_for(8, Some(u64::MAX), 10),
            32,
            "a huge limit is the core term"
        );
        assert_eq!(limit_for(8, Some(u64::MAX), u64::MAX), 1);
        assert_eq!(limit_for(0, None, 0), 4);
    }

    #[test]
    fn ordinary_git_stops_at_the_limit_under_a_higher_origin_ceiling() {
        let mut gate = Gate::new(1);
        gate.set_origin_limit(2);
        let (entered, was_entered) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let held = gate.permit();
            scope.spawn(|| {
                let _permit = gate.permit();
                entered.send(()).expect("the test listens");
            });
            // A slow host only makes this wait pass.
            let early = was_entered.recv_timeout(Duration::from_millis(200));
            assert!(early.is_err(), "a second ordinary git entered");
            drop(held);
            was_entered
                .recv_timeout(30 * SECOND)
                .expect("the waiter enters once the permit is back");
        });
    }

    #[test]
    fn the_origin_ceiling_follows_the_descriptors_and_never_falls_under_the_limit() {
        let sized = |cores, soft| {
            let gate = Gate::sized_for(cores, soft, 10);
            (gate.limit(), gate.origin_limit())
        };
        assert_eq!(sized(2, Some(1_048_576)), (8, 64));
        assert_eq!(sized(2, None), (8, 64));
        // (256 - 10 open - 32 kept) / 8 a process.
        assert_eq!(sized(2, Some(256)), (8, 26));
        assert_eq!(sized(32, Some(1_048_576)), (128, 128));
        let gate = Gate::sized_for(2, None, 10);
        assert_eq!(gate.budgeted(SECOND).origin_limit(), 64);
        assert_eq!(Gate::new(3).origin_limit(), 3);
    }

    #[test]
    fn the_summary_names_the_count_the_limit_the_remedy_and_three_paths() {
        let one = skipped_summary(&[PathBuf::from("/r/a")], Some(256));
        assert_eq!(
            one,
            "greenlift: 1 directory skipped: too many open files (ulimit -n is 256)\n  \
             /r/a\n  raise the limit and rerun, e.g. ulimit -n 4096 (max: ulimit -Hn)\n"
        );
        let paths: Vec<PathBuf> = ["/r/a", "/r/b", "/r/c", "/r/d", "/r/e"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let many = skipped_summary(&paths, Some(2048));
        assert_eq!(
            many,
            "greenlift: 5 directories skipped: too many open files (ulimit -n is 2048)\n  \
             /r/a\n  /r/b\n  /r/c\n  +2 more\n  raise the limit and rerun, \
             e.g. ulimit -n 8192 (max: ulimit -Hn)\n"
        );
        assert!(skipped_summary(&paths[..2], None)
            .starts_with("greenlift: 2 directories skipped: too many open files\n"));
    }
}
