use super::{Entry, EventKind, DAY_SECS, MAX_ATTEMPTS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Why `rearm --rerun` marks nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RerunRefusal {
    /// No event names the ticket.
    NoEvent,
    /// The ticket's newest event is not held.
    NotHeld,
    /// The ticket is released (`rearm --held`): its launch makes no event,
    /// so a mark could not fire.
    Released,
}

/// What `rearm --rerun` found for a ticket: the held event's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rerun {
    Marked(String),
    /// The event was marked before; nothing changed.
    Already(String),
}

pub(super) fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Pending,
    Started,
}

/// What a pass does with an event, given what the store holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// A run was started and has not failed, or the attempts are spent.
    Skip,
    /// Start a run: no key, or a `pending` key that never spawned.
    Run,
    /// Start another run: the last one failed and attempts are left.
    Retry,
    /// Start another run: the last one answered `HELD wait` and its backoff
    /// has passed (t45).
    Rerun,
}

/// What is known of an entry's run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunSeen {
    /// No sign the run ever executed: no process, exit or result.
    NeverRan,
    /// It runs, or it ended with a usable result.
    Fine,
    /// It ended with no result, an error result or a non-zero exit.
    Failed,
}

/// A `pending` key that never ran is a crash leftover; a run that failed
/// (a started run with no end and no process counts) is retried while
/// attempts are left; anything else is final.
pub fn decide(entry: Option<&Entry>, seen: &dyn Fn(&Entry) -> RunSeen) -> Decision {
    let Some(entry) = entry else {
        return Decision::Run;
    };
    match (entry.state, seen(entry)) {
        (RunState::Pending, RunSeen::NeverRan) => Decision::Run,
        (RunState::Pending | RunState::Started, RunSeen::Failed)
            if entry.attempts < MAX_ATTEMPTS =>
        {
            Decision::Retry
        }
        // Attempts spent, a run that is fine, or a started run read as never
        // run (which `seen` reports as failed instead).
        (RunState::Pending | RunState::Started, RunSeen::Failed | RunSeen::Fine)
        | (RunState::Started, RunSeen::NeverRan) => Decision::Skip,
    }
}

/// What a `HELD` answer waits on (t45).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldClass {
    /// A cause that passes by itself: CI pending, a gate not posted, host
    /// load, a release not out. The tick runs the event again.
    Wait,
    /// A secret, `sudo` or a physical step (older answers may also hold a
    /// decision). A bare `HELD` reads as this, so older answers keep their
    /// meaning.
    Person,
}

/// The class of an answer's last line: `HELD wait: <reason>` waits, any
/// other `HELD` line is the person's, an answer with no `HELD` line is none.
pub fn hold_class(answer: &str) -> Option<HoldClass> {
    let last = answer
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let last = last.trim_matches(|c| c == '`' || c == '*');
    let rest = last.strip_prefix("HELD")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with(':')) {
        return None;
    }
    let rest = rest.trim_start_matches([':', ' ', '\t']);
    let word = rest
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or("");
    Some(if word == "wait" {
        HoldClass::Wait
    } else {
        HoldClass::Person
    })
}

/// Whether the answer's `HELD` line is `HELD wait: main red`, in any case and
/// with any text after it: the one wait the main-red guard lifts, not the
/// backoff.
pub fn waits_on_main_red(answer: &str) -> bool {
    waits_on(answer, "main red")
}

/// Whether the answer's `HELD` line is `HELD wait: no host place`, read as
/// [`waits_on_main_red`] reads its own: the wait a release ends.
pub fn waits_on_host_place(answer: &str) -> bool {
    waits_on(answer, "no host place")
}

/// Whether the last line is `HELD wait: <fixed>`, `fixed` ASCII.
fn waits_on(answer: &str, fixed: &str) -> bool {
    let Some(last) = answer
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
    else {
        return false;
    };
    let last = last.trim_matches(|c| c == '`' || c == '*');
    let Some(head) = last.get(..4) else {
        return false;
    };
    if !head.eq_ignore_ascii_case("HELD") {
        return false;
    }
    let rest = last[4..].trim_start_matches([':', ' ', '\t']);
    let Some(reason) = rest.get(..5) else {
        return false;
    };
    if !reason.eq_ignore_ascii_case("wait:") {
        return false;
    }
    let reason = rest[5..].trim_start();
    // `fixed`, then the end or a non-letter: "main redo" is another reason.
    reason
        .get(..fixed.len())
        .is_some_and(|word| word.eq_ignore_ascii_case(fixed))
        && !reason[fixed.len()..].starts_with(|c: char| c.is_alphanumeric())
}

/// How many times a `HELD wait` event is run again before it pages.
pub const WAIT_RERUNS_MAX: u32 = 5;

/// Seconds a `HELD wait` answer waits before its `rerun`th re-run (0 for the
/// first): 1 h, 2 h, 4 h, 8 h, then a day.
pub fn wait_backoff_secs(rerun: u32) -> i64 {
    match rerun {
        0 => 3600,
        1 => 2 * 3600,
        2 => 4 * 3600,
        3 => 8 * 3600,
        _ => DAY_SECS,
    }
}

/// Whether a finished run's `HELD wait` answer is due another run at `now`:
/// the backoff counts from the start of the last run.
pub fn wait_due(entry: &Entry, class: Option<HoldClass>, now: i64) -> bool {
    wait_pending(entry, class) && now - entry.started_at >= wait_backoff_secs(entry.waits)
}

/// Whether a `HELD wait` answer still has re-runs left, so it does not page.
pub fn wait_pending(entry: &Entry, class: Option<HoldClass>) -> bool {
    !entry.place_released && class == Some(HoldClass::Wait) && entry.waits < WAIT_RERUNS_MAX
}

/// Whether a run that ended failed: an exit other than 0, or a result that
/// is missing or an error. `exit` is `None` while the run has not ended.
pub fn run_failed(exit: Option<i32>, result: Option<&[u8]>, session: &str) -> bool {
    match exit {
        None => false,
        Some(0) => result.is_none_or(|bytes| {
            let read = crate::programme::launch::read_result(bytes, session);
            read.problem.is_some() || read.result.is_none()
        }),
        Some(_) => true,
    }
}

/// Seconds a run that failed on a dead network waits before another starts.
pub const NETWORK_BACKOFF_SECS: i64 = 600;

/// How many consecutive dead-network runs of one event are free (about four
/// hours at the backoff); a permanent fault that looks like one then counts.
pub const NETWORK_RETRIES_MAX: u32 = 24;

/// Whether a failed run's result is a connection error: it never reached the
/// API, so it does not count as an attempt.
pub fn run_network_down(result: Option<&[u8]>) -> bool {
    result.is_some_and(crate::programme::launch::network_down)
}

/// Whether a failed run died of a full disk (t43): the environment's failure,
/// so it does not count as an attempt, like a dead network.
pub fn run_disk_full(result: Option<&[u8]>, err: Option<&[u8]>) -> bool {
    result
        .into_iter()
        .chain(err)
        .any(crate::programme::launch::disk_full)
}

/// Which given-up events `greenlift programme rearm` puts back.
#[derive(Debug, Clone, Default)]
pub struct RearmFilter {
    /// Only events whose last run started at or after this Unix second.
    pub from: Option<i64>,
    /// Only events whose last run started before this Unix second.
    pub to: Option<i64>,
    /// Only the events of this ticket.
    pub ticket: Option<String>,
}

/// How many runs of `kind`'s allowance the store holds that started within
/// the last 24 hours, retries included: `done` entries count against the
/// `done` allowance, every other entry against the judgement one.
pub fn runs_in_day(entries: &BTreeMap<String, Entry>, now: i64, kind: EventKind) -> usize {
    entries
        .values()
        .filter(|entry| entry.kind.small() == kind.small())
        .flat_map(|entry| {
            std::iter::once(entry.started_at).chain(
                entry
                    .earlier
                    .iter()
                    .filter(|run| !run.network)
                    .map(|run| run.started_at),
            )
        })
        .filter(|at| now - at < DAY_SECS)
        .count()
}
