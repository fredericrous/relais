//! `greenlift wait run <id>`: wait for one greenlift run under the shared wait
//! contract (ADR-0114, `harness.wait-contract`).
//!
//! The loop is pure over a [`Source`], so the cap, the polling schedule, the
//! failed-read rule and the signals are tested with a fake clock. The real
//! source reads the run's state from the ledger on every poll: a read, never
//! a lock, and it changes nothing about the run.

use std::time::{Duration, Instant};

use super::ctx::{open_ledger, out_line};
use super::outcome::{CliError, CliOutcome};
use greenlift_core::ids::RunId;
use greenlift_core::lifecycle::State;
use greenlift_core::procs::interrupt::{self, Interrupt};
use greenlift_ledger::Ledger;

/// The default cap, in seconds (ADR-0114 §1).
pub(crate) const DEFAULT_CAP_S: u64 = 540;
/// A cap above this is a usage error: 570 s plus 30 s is the Bash tool's
/// 600 s maximum.
const MAX_CAP_S: u64 = 570;
const FIRST_INTERVAL: Duration = Duration::from_secs(5);
const MAX_INTERVAL: Duration = Duration::from_secs(30);
/// Failed reads in a row that end the wait.
const FAILED_READS: u32 = 5;
/// One progress line at most this often.
const PROGRESS_EVERY: Duration = Duration::from_secs(30);
/// How often a sleep looks for a signal.
const SLICE: Duration = Duration::from_millis(250);

/// How a wait ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Ok,
    Bad,
    Blocked,
    Pending,
    Unknown,
    Stopped(Interrupt),
    Error,
}

impl Kind {
    fn state_name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Bad => "bad",
            Self::Blocked => "blocked",
            Self::Pending => "pending",
            Self::Unknown => "unknown",
            Self::Stopped(_) => "stopped",
            Self::Error => "error",
        }
    }

    fn outcome(self) -> CliOutcome {
        match self {
            Self::Ok => CliOutcome::Accepted,
            Self::Bad => CliOutcome::WaitBad,
            Self::Blocked => CliOutcome::WaitBlocked,
            Self::Pending => CliOutcome::WaitPending,
            Self::Unknown => CliOutcome::WaitUnknown,
            Self::Stopped(Interrupt::Int) => CliOutcome::Sigint,
            Self::Stopped(Interrupt::Term) => CliOutcome::Sigterm,
            Self::Error => CliOutcome::OperationalFailure,
        }
    }
}

/// What the loop ended with.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Ended {
    pub(crate) kind: Kind,
    /// The last run state read, when one was.
    pub(crate) run_state: Option<State>,
    pub(crate) polls: u32,
    /// Why, when the state name alone does not say.
    pub(crate) reason: Option<String>,
}

/// What a run state means to a waiter: `None` while it still moves.
fn verdict(state: State) -> Option<Kind> {
    match state {
        State::Accepted | State::AcceptedByPerson => Some(Kind::Ok),
        State::Failed | State::BudgetExhausted | State::Cancelled => Some(Kind::Bad),
        State::NeedsReview | State::NeedsDecision | State::Blocked | State::Interrupted => {
            Some(Kind::Blocked)
        }
        State::Prepared
        | State::Running
        | State::Verifying
        | State::Repairing
        | State::Escalating => None,
    }
}

/// The world the loop reads and waits in.
pub(crate) trait Source {
    /// The run's state; `Ok(None)` when no such run is on record.
    fn read(&mut self) -> Result<Option<State>, String>;
    /// Time since the verb's first line, on a monotonic clock.
    fn elapsed(&self) -> Duration;
    /// Sleep `how_long`, or less when a signal arrives.
    fn sleep(&mut self, how_long: Duration);
    fn signal(&self) -> Option<Interrupt>;
    /// One stderr progress line.
    fn note(&mut self, line: &str);
}

/// `base` spread over [0.8, 1.2) of itself by `seed` and the poll number, so
/// agents that wait on the same run do not read together (ADR-0031).
fn jittered(base: Duration, seed: u64, polls: u32) -> Duration {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (seed, polls).hash(&mut hasher);
    let unit = (hasher.finish() % 1000) as f64 / 1000.0;
    base.mul_f64(0.8 + 0.4 * unit)
}

/// Read the run until it ends or `cap` passes.
pub(crate) fn wait(source: &mut dyn Source, cap: Duration, seed: u64) -> Ended {
    let mut polls = 0_u32;
    let mut failed = 0_u32;
    let mut read_once = false;
    let mut last: Option<State> = None;
    let mut interval = FIRST_INTERVAL;
    let mut last_note: Option<Duration> = None;
    let ended = |kind, run_state, polls, reason: Option<String>| Ended {
        kind,
        run_state,
        polls,
        reason,
    };
    loop {
        if let Some(signal) = source.signal() {
            return ended(Kind::Stopped(signal), last, polls, None);
        }
        polls += 1;
        match source.read() {
            Ok(None) => return ended(Kind::Unknown, last, polls, None),
            Ok(Some(state)) => {
                failed = 0;
                read_once = true;
                if let Some(kind) = verdict(state) {
                    return ended(kind, Some(state), polls, None);
                }
                let due = last_note.is_none_or(|at| source.elapsed() >= at + PROGRESS_EVERY);
                if last.is_some_and(|before| before != state) && due {
                    source.note(&format!("greenlift: run is now {}", state.as_str()));
                    last_note = Some(source.elapsed());
                }
                last = Some(state);
            }
            Err(why) => {
                failed += 1;
                if failed >= FAILED_READS {
                    let kind = if read_once {
                        Kind::Blocked
                    } else {
                        Kind::Error
                    };
                    let reason = format!("{FAILED_READS} reads in a row failed: {why}");
                    return ended(kind, last, polls, Some(reason));
                }
            }
        }
        let left = cap.saturating_sub(source.elapsed());
        if left.is_zero() {
            if !read_once && failed > 0 {
                let reason = "no read of the ledger succeeded".to_string();
                return ended(Kind::Error, last, polls, Some(reason));
            }
            return ended(Kind::Pending, last, polls, None);
        }
        source.sleep(jittered(interval, seed, polls).min(left));
        interval = interval.mul_f64(1.5).min(MAX_INTERVAL);
    }
}

/// The ledger, read on every poll.
struct LedgerSource {
    run: RunId,
    started: Instant,
}

impl Source for LedgerSource {
    fn read(&mut self) -> Result<Option<State>, String> {
        let ledger: Ledger = open_ledger().map_err(|e| e.to_string())?;
        ledger.run_status(&self.run).map_err(|e| e.to_string())
    }

    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn sleep(&mut self, how_long: Duration) {
        let until = Instant::now() + how_long;
        while Instant::now() < until && interrupt::pending().is_none() {
            std::thread::sleep(SLICE.min(until.saturating_duration_since(Instant::now())));
        }
    }

    fn signal(&self) -> Option<Interrupt> {
        interrupt::pending()
    }

    fn note(&mut self, line: &str) {
        eprintln!("{line}");
    }
}

/// The command a shell runs again, quoted as it stands.
fn rerun_line(run: &str, cap_s: u64) -> String {
    let safe = !run.is_empty()
        && !run.starts_with('-')
        && run
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.:/@".contains(c));
    let quoted = if safe {
        run.to_string()
    } else {
        format!("'{}'", run.replace('\'', "'\\''"))
    };
    let mut line = format!("greenlift wait run {quoted}");
    if cap_s != DEFAULT_CAP_S {
        line.push_str(&format!(" --wait {cap_s}"));
    }
    line
}

/// The `--json` object (ADR-0114 §4).
fn json_object(
    run: &str,
    ended: &Ended,
    exit: i32,
    elapsed: Duration,
    cap_s: u64,
    rerun: Option<&str>,
) -> serde_json::Value {
    let mut detail = serde_json::json!({
        "run_state": ended.run_state.map(State::as_str),
    });
    if let Some(reason) = &ended.reason {
        detail["reason"] = serde_json::Value::String(reason.clone());
    }
    let mut object = serde_json::json!({
        "verb": "greenlift wait run",
        "target": run,
        "state": ended.kind.state_name(),
        "exit": exit,
        "elapsed_s": elapsed.as_secs(),
        "cap_s": cap_s,
        "polls": ended.polls,
        "detail": detail,
    });
    if let Some(rerun) = rerun {
        object["rerun"] = serde_json::Value::String(rerun.to_string());
    }
    object
}

/// `greenlift wait run <run_id> [--wait SECONDS] [--json]`.
pub(crate) fn run_command(run_id: &str, cap_s: u64, json: bool) -> Result<CliOutcome, CliError> {
    if cap_s > MAX_CAP_S {
        if json {
            let usage = Ended {
                kind: Kind::Error,
                run_state: None,
                polls: 0,
                reason: Some(format!("--wait {cap_s} is above {MAX_CAP_S}")),
            };
            out_line!(
                "{}",
                json_object(run_id, &usage, 2, Duration::ZERO, cap_s, None)
            );
        }
        return Err(CliError::Usage {
            detail: format!(
                "greenlift wait run: --wait {cap_s} is above {MAX_CAP_S}; the Bash tool ends a call at 600 s"
            ),
        });
    }
    if let Err(why) = interrupt::defer() {
        eprintln!("greenlift wait run: warning: signals are not handled ({why}); a signal ends the verb with no rerun line");
    }
    let started = Instant::now();
    let seed = u64::from(std::process::id())
        ^ u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() % u128::from(u64::MAX)),
        )
        .unwrap_or(0);
    let mut source = LedgerSource {
        run: RunId::from_stored(run_id),
        started,
    };
    let ended = wait(&mut source, Duration::from_secs(cap_s), seed);
    let outcome = ended.kind.outcome();
    let exit = super::outcome::exit_code(&outcome);
    let rerun =
        matches!(ended.kind, Kind::Pending | Kind::Stopped(_)).then(|| rerun_line(run_id, cap_s));
    if json {
        out_line!(
            "{}",
            json_object(
                run_id,
                &ended,
                exit,
                started.elapsed(),
                cap_s,
                rerun.as_deref()
            )
        );
    } else {
        let state = ended.run_state.map_or("unknown", State::as_str);
        match ended.kind {
            Kind::Unknown => eprintln!("greenlift wait run: unknown run {run_id}"),
            Kind::Stopped(_) => {
                eprintln!("greenlift wait run: stopped waiting for {run_id}; the run is untouched")
            }
            _ => out_line!("{run_id}: {state}"),
        }
        if let Some(reason) = &ended.reason {
            eprintln!("greenlift wait run: {reason}");
        }
    }
    if let Some(rerun) = rerun {
        eprintln!("rerun: {rerun}");
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run that goes through `states`, one per read, then repeats the last.
    struct Fake {
        script: Vec<Result<Option<State>, String>>,
        at: usize,
        clock: Duration,
        signal_after: Option<usize>,
        slept: Vec<Duration>,
        notes: Vec<String>,
    }

    impl Fake {
        fn new(script: Vec<Result<Option<State>, String>>) -> Self {
            Self {
                script,
                at: 0,
                clock: Duration::ZERO,
                signal_after: None,
                slept: Vec::new(),
                notes: Vec::new(),
            }
        }
    }

    impl Source for Fake {
        fn read(&mut self) -> Result<Option<State>, String> {
            let item = self.script[self.at.min(self.script.len() - 1)].clone();
            self.at += 1;
            item
        }
        fn elapsed(&self) -> Duration {
            self.clock
        }
        fn sleep(&mut self, how_long: Duration) {
            self.slept.push(how_long);
            self.clock += how_long;
        }
        fn signal(&self) -> Option<Interrupt> {
            self.signal_after
                .filter(|after| self.at >= *after)
                .map(|_| Interrupt::Term)
        }
        fn note(&mut self, line: &str) {
            self.notes.push(line.to_string());
        }
    }

    fn at(state: State) -> Result<Option<State>, String> {
        Ok(Some(state))
    }

    const CAP: Duration = Duration::from_secs(540);

    #[test]
    fn a_run_that_ends_ok_exits_ok() {
        let mut fake = Fake::new(vec![
            at(State::Running),
            at(State::Verifying),
            at(State::Accepted),
        ]);
        let ended = wait(&mut fake, CAP, 1);
        assert_eq!(ended.kind, Kind::Ok);
        assert_eq!(ended.run_state, Some(State::Accepted));
        assert_eq!(ended.polls, 3);
        assert_eq!(fake.slept.len(), 2);
    }

    #[test]
    fn accepted_by_person_is_ok() {
        let mut fake = Fake::new(vec![at(State::AcceptedByPerson)]);
        assert_eq!(wait(&mut fake, CAP, 1).kind, Kind::Ok);
    }

    #[test]
    fn a_run_that_ends_bad_exits_bad() {
        for state in [State::Failed, State::BudgetExhausted, State::Cancelled] {
            let mut fake = Fake::new(vec![at(State::Running), at(state)]);
            assert_eq!(wait(&mut fake, CAP, 1).kind, Kind::Bad, "{state:?}");
        }
    }

    #[test]
    fn a_run_waiting_on_a_person_is_blocked_not_bad() {
        for state in [
            State::NeedsReview,
            State::NeedsDecision,
            State::Blocked,
            State::Interrupted,
        ] {
            let mut fake = Fake::new(vec![at(state)]);
            let ended = wait(&mut fake, CAP, 1);
            assert_eq!(ended.kind, Kind::Blocked, "{state:?}");
            assert_eq!(ended.run_state, Some(state));
        }
    }

    #[test]
    fn a_run_that_outlasts_the_cap_is_pending_and_the_last_sleep_is_cut() {
        let mut fake = Fake::new(vec![at(State::Running)]);
        let ended = wait(&mut fake, Duration::from_secs(60), 1);
        assert_eq!(ended.kind, Kind::Pending);
        assert_eq!(fake.clock, Duration::from_secs(60));
        assert!(fake.slept.iter().all(|s| *s <= Duration::from_secs(36)));
    }

    #[test]
    fn a_cap_of_zero_reads_once_and_never_sleeps() {
        let mut fake = Fake::new(vec![at(State::Running)]);
        let ended = wait(&mut fake, Duration::ZERO, 1);
        assert_eq!((ended.kind, ended.polls), (Kind::Pending, 1));
        assert!(fake.slept.is_empty());
    }

    #[test]
    fn the_interval_grows_by_one_and_a_half_to_thirty_seconds_with_jitter() {
        let mut fake = Fake::new(vec![at(State::Running)]);
        wait(&mut fake, CAP, 7);
        let bases = [5.0, 7.5, 11.25, 16.875, 25.3125, 30.0, 30.0];
        for (slept, base) in fake.slept.iter().zip(bases) {
            let ratio = slept.as_secs_f64() / base;
            assert!((0.8..1.2).contains(&ratio), "{slept:?} vs {base}");
        }
    }

    #[test]
    fn an_unknown_run_is_unknown() {
        let mut fake = Fake::new(vec![Ok(None)]);
        assert_eq!(wait(&mut fake, CAP, 1).kind, Kind::Unknown);
    }

    #[test]
    fn five_failed_reads_with_none_before_is_an_environment_error() {
        let mut fake = Fake::new(vec![Err("locked".into())]);
        let ended = wait(&mut fake, CAP, 1);
        assert_eq!((ended.kind, ended.polls), (Kind::Error, 5));
    }

    #[test]
    fn five_failed_reads_after_a_good_one_is_blocked() {
        let mut fake = Fake::new(vec![at(State::Running), Err("locked".into())]);
        assert_eq!(wait(&mut fake, CAP, 1).kind, Kind::Blocked);
    }

    #[test]
    fn a_good_read_resets_the_failed_count() {
        let bad = || Err("locked".to_string());
        let mut fake = Fake::new(vec![
            bad(),
            bad(),
            bad(),
            bad(),
            at(State::Running),
            bad(),
            bad(),
            bad(),
            bad(),
            at(State::Accepted),
        ]);
        assert_eq!(wait(&mut fake, CAP, 1).kind, Kind::Ok);
    }

    #[test]
    fn a_signal_stops_the_waiting_only() {
        let mut fake = Fake::new(vec![at(State::Running)]);
        fake.signal_after = Some(2);
        let ended = wait(&mut fake, CAP, 1);
        assert_eq!(ended.kind, Kind::Stopped(Interrupt::Term));
        assert_eq!(ended.kind.outcome(), CliOutcome::Sigterm);
    }

    #[test]
    fn progress_is_one_line_per_change_and_rate_limited() {
        let mut fake = Fake::new(vec![
            at(State::Running),
            at(State::Running),
            at(State::Verifying),
            at(State::Repairing),
            at(State::Accepted),
        ]);
        wait(&mut fake, CAP, 1);
        assert_eq!(fake.notes, vec!["greenlift: run is now verifying"]);
    }

    #[test]
    fn a_short_cap_with_no_successful_read_is_an_error_not_pending() {
        let mut fake = Fake::new(vec![Err("locked".into())]);
        let ended = wait(&mut fake, Duration::ZERO, 1);
        assert_eq!(ended.kind, Kind::Error);
    }

    #[test]
    fn a_dash_id_is_quoted() {
        assert_eq!(rerun_line("-x", 540), "greenlift wait run '-x'");
    }

    #[test]
    fn the_rerun_line_quotes_and_names_a_non_default_cap() {
        assert_eq!(rerun_line("run-1", 540), "greenlift wait run run-1");
        assert_eq!(
            rerun_line("run-1", 60),
            "greenlift wait run run-1 --wait 60"
        );
        assert_eq!(rerun_line("a b'c", 540), "greenlift wait run 'a b'\\''c'");
    }
}
