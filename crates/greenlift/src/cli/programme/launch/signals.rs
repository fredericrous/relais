//! The signals of a launch, from its record to its session's start: deferred,
//! so no Ctrl-C leaves the claim with a session that never ran.

use std::io;
use std::path::Path;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use greenlift_core::procs::interrupt::{self, Interrupt};
use greenlift_programme::programme::launch::catch_up::{REPEAT, STOPPING};

use super::super::drive::signal_outcome;
use super::super::CliOutcome;
use super::Completion;
use crate::cli::ctx::say;

/// How often the watcher looks for the first signal.
const WATCH_POLL: Duration = Duration::from_millis(50);

/// Both signals deferred, and a watcher that says the first one at once: the
/// launch may be blocked in git or in greenbelay for long.
#[must_use]
pub(super) struct Deferral {
    /// Held so that a repeat is recorded and never kills the launch.
    _reading: interrupt::Reading,
    watcher: Option<(Sender<()>, JoinHandle<()>)>,
}

impl Deferral {
    pub(super) fn start() -> io::Result<Self> {
        interrupt::defer()?;
        let reading = interrupt::reading();
        let (end, ended) = channel();
        let spawned = std::thread::Builder::new().spawn(move || loop {
            let last = !matches!(
                ended.recv_timeout(WATCH_POLL),
                Err(RecvTimeoutError::Timeout)
            );
            // Looked at once more when ended: a signal just before is said.
            if interrupt::pending().is_some() {
                say(STOPPING);
                say(REPEAT);
                return;
            }
            if last {
                return;
            }
        });
        let thread = match spawned {
            Ok(thread) => thread,
            Err(error) => {
                // The caller exits on the error: the handlers go back first.
                if let Err(restore) = interrupt::stop_deferring() {
                    say(format_args!(
                        "greenlift: warning: signals stay deferred: {restore}"
                    ));
                }
                return Err(error);
            }
        };
        Ok(Self {
            _reading: reading,
            watcher: Some((end, thread)),
        })
    }

    /// The last read before the session starts. The watcher is ended first:
    /// past here the hint would promise a release that does not come.
    pub(super) fn last_read(&mut self) -> Option<Interrupt> {
        self.end_watcher();
        interrupt::pending()
    }

    /// Once the session is started and recorded: the usual effect comes back,
    /// unless a signal is pending, and the signal that came is returned.
    pub(super) fn started(mut self) -> Option<Interrupt> {
        self.end_watcher();
        if let Err(error) = interrupt::stop_deferring() {
            say(format_args!(
                "greenlift: warning: signals stay deferred: {error}"
            ));
        }
        // Read after the restore: a signal may come just before it.
        interrupt::pending()
    }

    fn end_watcher(&mut self) {
        if let Some((end, thread)) = self.watcher.take() {
            drop(end);
            let _ = thread.join(); // a panicked watcher only lost its hint
        }
    }
}

impl Drop for Deferral {
    fn drop(&mut self) {
        self.end_watcher();
        let _ = interrupt::stop_deferring(); // on failure a repeat still ends the process
    }
}

/// How a launch whose claim did not move ends: a pending signal is the reason
/// the caller has to see.
pub(super) fn refusal_outcome(refused: CliOutcome, signal: Option<Interrupt>) -> CliOutcome {
    signal.map_or(refused, signal_outcome)
}

/// How a launch ends for a signal seen after its session started, with the
/// lines to say, the last one the `launches` command that shows it. `None`
/// when the launch goes on as usual, as a detached one does: it is over anyway.
pub(super) fn runs_on(
    signal: Option<Interrupt>,
    completion: Completion,
    session: &str,
    result_file: &Path,
    launches: &str,
) -> Option<(CliOutcome, String)> {
    let signal = signal?;
    match completion {
        Completion::Detach => None,
        Completion::Wait => Some((
            signal_outcome(signal),
            format!(
                "greenlift: interrupted; session {session} runs on, its result in {}\nnext: {launches}",
                result_file.display()
            ),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_after_the_start_ends_only_a_waiting_launch() {
        let result_file = Path::new("/state/r.json");
        let after = |signal, completion| {
            runs_on(
                signal,
                completion,
                "s1",
                result_file,
                "greenlift programme launches p",
            )
        };
        for (signal, outcome) in [
            (Interrupt::Int, CliOutcome::Sigint),
            (Interrupt::Term, CliOutcome::Sigterm),
        ] {
            let (ended, line) = after(Some(signal), Completion::Wait).expect("ends");
            assert_eq!(ended, outcome);
            assert_eq!(
                line,
                "greenlift: interrupted; session s1 runs on, its result in /state/r.json\n\
                 next: greenlift programme launches p"
            );
            assert_eq!(after(Some(signal), Completion::Detach), None);
        }
        assert_eq!(after(None, Completion::Wait), None);
    }

    #[test]
    fn a_refused_hand_over_with_a_signal_pending_exits_for_the_signal() {
        let refused = || CliOutcome::Blocked;
        assert_eq!(refusal_outcome(refused(), None), CliOutcome::Blocked);
        assert_eq!(
            refusal_outcome(refused(), Some(Interrupt::Int)),
            CliOutcome::Sigint
        );
        assert_eq!(
            refusal_outcome(refused(), Some(Interrupt::Term)),
            CliOutcome::Sigterm
        );
    }
}
