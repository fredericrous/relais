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

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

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

/// A counting semaphore over git spawns.
#[derive(Debug)]
pub struct Gate {
    limit: usize,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct State {
    /// Permits held.
    running: usize,
    /// Callers waiting for the gate to drain before their one retry; new
    /// callers wait behind them, so the drain ends.
    draining: usize,
}

impl Gate {
    /// A gate that lets `limit` processes run at once (at least one).
    pub fn new(limit: usize) -> Self {
        Self {
            limit: limit.max(1),
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
        }
    }

    /// How many processes the gate lets run at once.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// A permit for one process, held until the guard drops; waits while
    /// the gate is full or draining.
    pub fn permit(&self) -> Permit<'_> {
        let mut state = self.lock();
        while state.running >= self.limit || state.draining > 0 {
            state = self.wait(state);
        }
        state.running += 1;
        Permit { gate: self }
    }

    /// A permit taken once no other is held. The caller must hold none:
    /// it waits for every permit to come back. The wait is bounded because
    /// every holder is: a git call ends within `GIT_TIMEOUT`, a fetch
    /// within its backstop, so one slow fetch can hold the whole scan
    /// for up to that backstop while a retry drains. While it waits, new callers
    /// of [`Gate::permit`] wait behind it, so the drain ends; two callers
    /// draining at once run one after the other.
    fn permit_alone(&self) -> Permit<'_> {
        let mut state = self.lock();
        state.draining += 1;
        while state.running > 0 {
            state = self.wait(state);
        }
        state.draining -= 1;
        state.running += 1;
        Permit { gate: self }
    }

    /// Runs `spawn` under a permit. When it fails with `out_of_files`
    /// (EMFILE or ENFILE), the permit is released, the gate drains, and
    /// `spawn` runs once more alone; its second answer is returned as it is.
    pub fn run<T, E>(
        &self,
        mut spawn: impl FnMut() -> Result<T, E>,
        out_of_files: impl Fn(&E) -> bool,
    ) -> Result<T, E> {
        let first = {
            let _permit = self.permit();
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

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner)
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
        let mut state = self.gate.lock();
        state.running -= 1;
        drop(state);
        self.gate.changed.notify_all();
    }
}

impl Gate {
    /// The gate for this process: sized from the cores and from the
    /// descriptors its open-file limit leaves, measured now. Built once at a
    /// command's entry and passed to every git call of the scan.
    pub fn for_open_files() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Self::new(limit_for(cores, soft_limit(), open_descriptors()))
    }
}

/// `min(cores × PER_CORE, (soft − open − RESERVE) / FDS_PER_GIT)`, at
/// least 1; with no known soft limit, the core term alone.
pub fn limit_for(cores: usize, soft: Option<u64>, open: u64) -> usize {
    let by_cores = cores.max(1).saturating_mul(PER_CORE);
    let by_files = soft.map_or(usize::MAX, |soft| {
        let free = soft.saturating_sub(open.saturating_add(RESERVE)) / FDS_PER_GIT;
        usize::try_from(free).unwrap_or(usize::MAX)
    });
    by_cores.min(by_files).max(1)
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
    let mut out = format!("relais: {count} {noun} skipped: too many open files{limit}\n");
    for path in skipped.iter().take(SHOWN) {
        let _ = writeln!(out, "  {}", path.display());
    }
    if count > SHOWN {
        let _ = writeln!(out, "  +{} more", count - SHOWN);
    }
    let _ = writeln!(
        out,
        "  raise the open-files limit and rerun, e.g. ulimit -n {raise} (hard limit: ulimit -Hn)"
    );
    out
}

/// How many skipped paths the summary names.
const SHOWN: usize = 3;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Barrier;
    use std::time::Duration;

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
                while gate.lock().draining == 0 {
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
    fn the_summary_names_the_count_the_limit_the_remedy_and_three_paths() {
        let one = skipped_summary(&[PathBuf::from("/r/a")], Some(256));
        assert_eq!(
            one,
            "relais: 1 directory skipped: too many open files (ulimit -n is 256)\n  \
             /r/a\n  raise the open-files limit and rerun, e.g. ulimit -n 4096 \
             (hard limit: ulimit -Hn)\n"
        );
        let paths: Vec<PathBuf> = ["/r/a", "/r/b", "/r/c", "/r/d", "/r/e"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let many = skipped_summary(&paths, Some(2048));
        assert_eq!(
            many,
            "relais: 5 directories skipped: too many open files (ulimit -n is 2048)\n  \
             /r/a\n  /r/b\n  /r/c\n  +2 more\n  raise the open-files limit and rerun, \
             e.g. ulimit -n 8192 (hard limit: ulimit -Hn)\n"
        );
        assert!(skipped_summary(&paths[..2], None)
            .starts_with("relais: 2 directories skipped: too many open files\n"));
    }
}
