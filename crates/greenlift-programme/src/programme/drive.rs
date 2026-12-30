//! The tick's drive of one programme (fleet-orchestrator t27): the pure
//! decisions of one pass, and the state it keeps between passes.
//!
//! A pass moves the programme skill's drive loop out of a model: it reads
//! the launches, claims and starts the ready tickets, and turns what needs
//! judgement into an **event**. A model runs only for an event, as one
//! fresh `claude -p`, started detached. The command that runs a pass is
//! `cli/programme/drive.rs`; this file holds what can be tested without a
//! process: event keys, the model each event gets, the event store, the
//! caps, and the brief.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::load::{BranchPlan, RefHead};

mod brief;
mod event_places;
mod fork_pr;
mod holds;
mod rerun;
mod store;

pub use brief::*;
pub use event_places::*;
pub use fork_pr::*;
pub use holds::*;
pub use rerun::*;
pub use store::*;

/// The environment variable that names the model for a clean `DONE`.
pub const SMALL_MODEL_ENV: &str = "GREENLIFT_DRIVE_SMALL_MODEL";
/// The environment variable that names the model for everything else.
pub const LARGE_MODEL_ENV: &str = "GREENLIFT_DRIVE_LARGE_MODEL";
/// The small model when nothing overrides it.
pub const SMALL_MODEL: &str = "haiku";
/// The larger model when nothing overrides it.
pub const LARGE_MODEL: &str = "opus";

/// Judgement runs (every kind but `done`) one pass starts at most.
pub const RUNS_PER_PASS: usize = 3;
/// Judgement runs a programme gets in a rolling 24 hours at most.
pub const RUNS_PER_DAY: usize = 60;
/// Small-model `done` runs one pass starts at most.
pub const DONE_RUNS_PER_PASS: usize = 6;
/// Small-model `done` runs a programme gets in a rolling 24 hours at most.
pub const DONE_RUNS_PER_DAY: usize = 200;
/// Starts an event gets at most: a run that failed (no result, an error
/// result, a non-zero exit) is started again until this many.
pub const MAX_ATTEMPTS: u32 = 3;
/// A started run older than this is reported as stale.
pub const STALE_SECS: i64 = 6 * 60 * 60;
const DAY_SECS: i64 = 24 * 60 * 60;
/// How long a closed ticket's launch record is kept after its launch: past
/// the two days the spend ceiling reads records over.
pub const CLOSED_KEEP_SECS: i64 = 3 * DAY_SECS;

/// What needs judgement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// A ticket's session reported `DONE <PR>`: fold the closure.
    Done,
    /// A ticket's session reported `HELD <reason>`.
    Held,
    /// A ticket's session ended without a report.
    Ended,
    /// Nothing runs and nothing is ready: write the closing Handoff.
    Drained,
    /// A root session's stuck relay got a fresh session (t21).
    Relay,
    /// A headless root session waiting on the person got a model run (t21).
    Waiting,
    /// A repository's main CI is red and no repair ticket or PR exists: file one.
    MainRed,
    /// A branch no ticket session owns needs a session to finish it.
    Finish,
}

impl EventKind {
    pub fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Held => "held",
            Self::Ended => "ended",
            Self::Drained => "drained",
            Self::Relay => "relay",
            Self::Waiting => "waiting",
            Self::MainRed => "main_red",
            Self::Finish => "finish",
        }
    }

    /// Which model the event gets: the small one for a clean report, the
    /// larger one for anything that needs a judgement.
    pub fn small(self) -> bool {
        matches!(self, Self::Done | Self::MainRed)
    }

    /// The runs a pass may start of this kind's allowance: `done` runs have
    /// their own, every judgement kind shares the other.
    pub fn runs_per_pass(self) -> usize {
        if self.small() {
            DONE_RUNS_PER_PASS
        } else {
            RUNS_PER_PASS
        }
    }

    /// The runs a rolling day allows of this kind's allowance.
    pub fn runs_per_day(self) -> usize {
        if self.small() {
            DONE_RUNS_PER_DAY
        } else {
            RUNS_PER_DAY
        }
    }

    /// The order a pass runs events in (lowest first): a ticket's judgement
    /// is never stuck behind closure folds.
    pub fn priority(self) -> u8 {
        match self {
            Self::Ended => 0,
            Self::Held => 1,
            Self::Finish => 2,
            Self::Drained | Self::MainRed => 3,
            Self::Relay | Self::Waiting => 4,
            Self::Done => 5,
        }
    }
}

/// One event of a pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Unique per occurrence: a launch's session id, or the drained set.
    pub key: String,
    pub kind: EventKind,
    pub ticket: Option<String>,
    /// The report line, the reason, or what drained.
    pub detail: String,
}

/// What `programme launches --json` says a launch is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowState {
    Running,
    /// A live claim no launch record explains.
    Unrecorded,
    Done,
    Held,
    Ended,
}

/// The `report` of a launch row.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RowReport {
    pub text: String,
}

/// One row of `programme launches --json`, as far as a pass reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LaunchRow {
    pub ticket: String,
    pub session: String,
    pub state: RowState,
    #[serde(default)]
    pub report: Option<RowReport>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub claim_held: bool,
    #[serde(default)]
    pub launched_at: Option<i64>,
    /// `null` for a live claim no record explains.
    #[serde(default)]
    pub cluster: Option<bool>,
    /// A cluster launch that started no actor; `null` as `cluster` is.
    #[serde(default)]
    pub unstarted: Option<bool>,
}

impl LaunchRow {
    /// Whether the session ran in a cluster actor.
    pub fn in_cluster(&self) -> bool {
        self.cluster == Some(true)
    }

    /// Whether no actor ever started for this cluster launch.
    pub fn never_started(&self) -> bool {
        self.unstarted == Some(true)
    }

    /// Whether this is a cluster actor's hold that hands its pull request to
    /// the drive.
    pub fn held_fork_pr(&self) -> bool {
        self.state == RowState::Held
            && self.in_cluster()
            && self
                .report
                .as_ref()
                .is_some_and(|report| report.text.starts_with(FORK_PR_HELD))
    }

    /// Whether the launch is no longer a session at work.
    pub fn over(&self) -> bool {
        !matches!(self.state, RowState::Running | RowState::Unrecorded)
    }

    /// The event a launch that is over makes, if it makes one. A `DONE` is
    /// folded whether or not its ticket reads closed (it normally does: the
    /// session merged its own closure). A `HELD` or an end with no report
    /// needs a judgement only while the ticket is open.
    pub fn event(&self, ticket_open: bool) -> Option<Event> {
        let kind = match self.state {
            RowState::Done => EventKind::Done,
            RowState::Held if ticket_open => EventKind::Held,
            RowState::Ended if ticket_open => EventKind::Ended,
            _ => return None,
        };
        let detail = self
            .report
            .as_ref()
            .map(|report| report.text.clone())
            .or_else(|| self.reason.clone())
            .unwrap_or_default();
        Some(Event {
            key: self.session.clone(),
            kind,
            ticket: Some(self.ticket.clone()),
            detail,
        })
    }
}

/// An open ticket whose branch nobody works for this long, with no live
/// claim, becomes an `ended` event (t46).
pub const STRANDED_SECS: i64 = DAY_SECS;
/// The key prefix of a stranded ticket's event; the branch head follows, so a
/// head makes one event for good.
pub const STRANDED_PREFIX: &str = "stranded:";
/// The detail of a stranded event whose branch is already merged.
pub const STRANDED_MERGED: &str = "merged";
/// How the detail of a stranded event made by the 24 h rule starts.
const STRANDED_IDLE: &str = "idle ";
/// The key prefix of a `finish` event.
const FINISH_PREFIX: &str = "stranded:branch:";

impl Event {
    /// What a report line names the event by: a `finish` event's branch,
    /// else its key.
    pub fn subject(&self) -> &str {
        finish_branch(&self.key).unwrap_or(&self.key)
    }

    /// Whether the event is a stranded ticket's, not a launch's end.
    pub fn stranded(&self) -> bool {
        self.key.starts_with(STRANDED_PREFIX)
    }
}

/// The event of an open ticket parked in flight with nobody on it (t46), if
/// it makes one: `head` is its branch's newest head, `launched_at` its newest
/// launch's start. The caller has ruled out a live claim, a running session,
/// a launch whose own event exists and a `held:` Handoff (unless the head's
/// event is being judged again, f221). The newest of the branch
/// commit and the launch must be over a day old; merged work is briefed as
/// "close the ticket or say why not".
pub fn stranded_event(head: &RefHead, launched_at: Option<i64>, now: i64) -> Option<Event> {
    let newest = launched_at.map_or(head.committed_unix, |at| at.max(head.committed_unix));
    let idle = now.saturating_sub(newest);
    if idle <= STRANDED_SECS {
        return None;
    }
    Some(Event {
        key: stranded_key(&head.ticket, &head.tip),
        kind: EventKind::Ended,
        ticket: Some(head.ticket.clone()),
        detail: if head.merged {
            STRANDED_MERGED.to_string()
        } else {
            format!("{STRANDED_IDLE}{}h", idle / 3600)
        },
    })
}

/// The stranded event of a ticket branch the stranded pass parked for a
/// session: made at once, with the pass's `reason` for its detail.
pub fn parked_event(head: &RefHead, reason: &str) -> Event {
    Event {
        key: stranded_key(&head.ticket, &head.tip),
        kind: EventKind::Ended,
        ticket: Some(head.ticket.clone()),
        detail: reason.to_string(),
    }
}

/// The key of the `finish` event of `branch` at `head`.
pub fn finish_key(branch: &str, head: &str) -> String {
    format!("{FINISH_PREFIX}{branch}:{head}")
}

/// The branch a `finish` key names; a branch name holds no `:`.
pub fn finish_branch(key: &str) -> Option<&str> {
    key.strip_prefix(FINISH_PREFIX)?
        .rsplit_once(':')
        .map(|(branch, _)| branch)
}

/// The key of the stranded event of `ticket` at branch head `tip`.
pub fn stranded_key(ticket: &str, tip: &str) -> String {
    format!("{STRANDED_PREFIX}{ticket}:{tip}")
}

/// Whether a `HELD` reason names a preview (ADR-0098): it contains
/// `preview`, as `push-preview` and "needs a preview approval" do.
// holds-until: a `HELD` report carries a typed reason instead of free text —
// until then a wrong match costs one relaunch at most, since a ticket gets
// the override once.
pub fn names_preview(detail: &str) -> bool {
    detail.to_lowercase().contains("preview")
}

/// The ticket key a held event's run is told to relaunch, when the session
/// held for a preview and its branch carries no plan naming the ticket.
/// `read` answers the branch's plan and runs only when nothing else decides;
/// its error is the caller's to report, and then the hold is judged as
/// reported. `entries` are the store's: an entry of the event's own key that
/// is marked keeps the override (a retry or a recovery), one of the same
/// ticket under another key ends it.
pub fn preview_without_plan<E>(
    event: &Event,
    key: &str,
    read: impl FnOnce() -> Result<BranchPlan, E>,
    entries: &BTreeMap<String, Entry>,
) -> Result<Option<String>, E> {
    if event.kind != EventKind::Held || !names_preview(&event.detail) {
        return Ok(None);
    }
    let marked = |entry: &Entry| entry.preview_relaunch && entry.ticket == event.ticket;
    if entries.get(&event.key).is_some_and(marked) {
        return Ok(Some(key.to_string()));
    }
    if entries
        .iter()
        .any(|(other, entry)| *other != event.key && marked(entry))
    {
        return Ok(None);
    }
    Ok((read()? == BranchPlan::Missing).then(|| key.to_string()))
}

/// The most of a session's final answer a brief carries, in characters.
const ANSWER_CHARS: usize = 6000;

/// Whether [`answer_tail`] cuts `answer`.
pub fn answer_truncated(answer: &str) -> bool {
    answer.chars().count() > ANSWER_CHARS
}

/// The end of a session's final answer, where its follow-ups and report are.
pub fn answer_tail(answer: &str) -> &str {
    let skip = answer.chars().count().saturating_sub(ANSWER_CHARS);
    answer
        .char_indices()
        .nth(skip)
        .map_or("", |(start, _)| &answer[start..])
}

/// The drained event's key: the open and closed ticket sets, so it fires
/// once per state of the map.
pub fn drained_key(open: &BTreeSet<String>, closed: &BTreeSet<String>) -> String {
    let join = |set: &BTreeSet<String>| set.iter().cloned().collect::<Vec<_>>().join(",");
    format!("drained:{}|{}", join(open), join(closed))
}

/// A model override that is not a model name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelError {
    pub variable: &'static str,
    pub value: String,
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is not a model name: {:?}", self.variable, self.value)
    }
}

impl std::error::Error for ModelError {}

/// A model name that can be passed as `--model` without surprise.
pub fn valid_model(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '[' | ']'))
}

/// The model for `kind`, from `env` (a lookup) or the defaults; an invalid
/// override is an error naming its variable.
pub fn model_for(
    kind: EventKind,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, ModelError> {
    let (variable, default) = if kind.small() {
        (SMALL_MODEL_ENV, SMALL_MODEL)
    } else {
        (LARGE_MODEL_ENV, LARGE_MODEL)
    };
    match env(variable).filter(|value| !value.is_empty()) {
        None => Ok(default.to_string()),
        Some(value) if valid_model(&value) => Ok(value),
        Some(value) => Err(ModelError { variable, value }),
    }
}

/// One event's record in `events.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The model run's session id, allocated before the spawn.
    pub session: String,
    /// `pending` until the spawn returned, then `started`.
    pub state: RunState,
    pub kind: EventKind,
    pub ticket: Option<String>,
    /// Unix seconds the run was started (or was about to be).
    pub started_at: i64,
    pub pid: Option<u32>,
    pub process_start: Option<String>,
    /// The `ticket_held` line was appended; for a root store `waiting` run
    /// (t32), its result was judged: its `wait_held` line appended, or it
    /// ended `DONE`.
    #[serde(default)]
    pub emitted: bool,
    /// The stale report was written.
    #[serde(default)]
    pub stale_said: bool,
    /// How many runs this event was given (1 for the first).
    #[serde(default = "one")]
    pub attempts: u32,
    /// The give-up report was written.
    #[serde(default)]
    pub failed_said: bool,
    /// The earlier, failed runs: they count toward the caps and the spend
    /// ceiling.
    #[serde(default)]
    pub earlier: Vec<PastRun>,
    /// Runs of this event that died of a dead network without counting as an
    /// attempt; past [`NETWORK_RETRIES_MAX`] every later one counts, until
    /// `rearm` resets it.
    #[serde(default)]
    pub network_retries: u32,
    /// The run was briefed to relaunch the ticket because its preview hold
    /// came with no plan naming it: a ticket gets that once, for as long as
    /// the pass keeps this entry (while its launch is listed, and 7 days).
    #[serde(default)]
    pub preview_relaunch: bool,
    /// A fold run's answer was read for its drift line (f116), and a
    /// `contradicts` appended as `drift_contradicts`: once per run.
    #[serde(default)]
    pub drift_said: bool,
    /// That `contradicts` was read while the map had no `pause`: the pass
    /// starts no ticket until a pass sees the map paused, which clears it.
    #[serde(default)]
    pub drift_hold: bool,
    /// The run was briefed with [`LEFTOVERS_RULE`] and the `left:` line, so a
    /// fold answer without one is recorded as `left_missing`; a legacy entry
    /// reads false and raises nothing.
    #[serde(default)]
    pub left_checked: bool,
    /// How many times a `HELD wait` answer of this event was re-run (t45).
    #[serde(default)]
    pub waits: u32,
    /// `rearm --rerun` asked for one more judgement run of this held event
    /// (f221). The run that follows replaces the entry, so the mark is spent.
    /// An older greenlift that rewrites the store drops it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rerun: bool,
    /// The run answered `HELD wait: no host place` and a pass released its
    /// ticket for it: that answer releases nothing more, runs nothing again
    /// and is not paged. An older greenlift that rewrites the store drops it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub place_released: bool,
}

/// A failed run of an event, kept when another run replaced it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastRun {
    pub session: String,
    /// Unix seconds it was started.
    pub started_at: i64,
    /// It died of a dead network: it counts neither as an attempt nor
    /// toward the daily cap.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub network: bool,
}

impl Entry {
    /// A fresh `pending` entry for a run about to start: first attempt, no
    /// earlier runs, no marks.
    pub fn pending(
        session: String,
        kind: EventKind,
        ticket: Option<String>,
        started_at: i64,
    ) -> Self {
        Self {
            session,
            state: RunState::Pending,
            kind,
            ticket,
            started_at,
            pid: None,
            process_start: None,
            emitted: false,
            stale_said: false,
            attempts: 1,
            failed_said: false,
            earlier: Vec::new(),
            network_retries: 0,
            preview_relaunch: false,
            drift_said: false,
            drift_hold: false,
            left_checked: false,
            waits: 0,
            rerun: false,
            place_released: false,
        }
    }

    /// Whether the entry is held: its judgement run is over and the pass
    /// recorded the ticket as still held, so no pass runs it again.
    fn is_held(&self) -> bool {
        let holds_a_ticket = match self.kind {
            EventKind::Held | EventKind::Ended => true,
            EventKind::Done
            | EventKind::Drained
            | EventKind::Relay
            | EventKind::Waiting
            | EventKind::MainRed
            | EventKind::Finish => false,
        };
        holds_a_ticket && self.state == RunState::Started && self.emitted
    }

    /// Whether the event is being judged again (f221): re-armed, or given
    /// another run that is not settled: its hold is not recorded, or it
    /// failed and a retry is due.
    fn is_judged_again(&self, seen: &dyn Fn(&Self) -> RunSeen) -> bool {
        self.rerun
            || (!self.earlier.is_empty()
                && (!self.emitted || decide(Some(self), seen) != Decision::Skip))
    }
}

/// The variable a drive pass sets on the `claim` and `launch` commands it runs.
/// `claim` and `launch` refuse a session without it on a map the tick drives
/// (follow-ups f162). The drive lock cannot say who is calling: a child sees
/// it busy whoever holds it, and a hand `claim` during a tick pass sees the
/// same.
pub const PASS_ENV: &str = "GREENLIFT_DRIVE_PASS";

/// Whether this process runs inside a drive pass.
pub fn in_pass() -> bool {
    is_pass(std::env::var_os(PASS_ENV))
}

/// Whether `pass_marker`, read from [`PASS_ENV`], says so.
pub fn is_pass(pass_marker: Option<std::ffi::OsString>) -> bool {
    pass_marker.is_some_and(|marker| marker == "1")
}

/// The variable the launcher sets on an event run whose event names a ticket
/// (f210): `<slug>/<id>`, the one ticket that run may claim and launch on a map
/// the tick drives. A slug is a directory name and an id a file stem, so the
/// value is unambiguous. Like [`PASS_ENV`] it guards against accidents, not a
/// hostile shell. A ticket session never inherits it.
pub const GRANT_ENV: &str = "GREENLIFT_DRIVE_GRANT";

/// The grant an event run for `slug`/`id` carries.
pub fn grant_value(slug: &str, id: &str) -> String {
    format!("{slug}/{id}")
}

/// Whether this process is the event run granted ticket `slug`/`id`.
pub fn granted(slug: &str, id: &str) -> bool {
    std::env::var_os(GRANT_ENV).is_some_and(|value| value == grant_value(slug, id).as_str())
}

/// Whether `claim` and `launch` may act on `slug`/`id` of a map the tick
/// drives: inside a pass, or as the event run granted that ticket.
pub fn permitted(slug: &str, id: &str) -> bool {
    in_pass() || granted(slug, id)
}

/// The pass lock of a programme, beside its state directory.
pub fn lock_path(state_dir: &Path, repo_key: &str, slug: &str) -> PathBuf {
    dir(state_dir).join(format!("{}.lock", stem(repo_key, slug)))
}

/// A programme's state directory: `events.json`, `pass.log`, `runs/`.
pub fn programme_dir(state_dir: &Path, repo_key: &str, slug: &str) -> PathBuf {
    dir(state_dir).join(stem(repo_key, slug))
}

fn stem(repo_key: &str, slug: &str) -> String {
    let clean = |text: &str| {
        text.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>()
    };
    format!("{}-{}", clean(repo_key), clean(slug))
}

#[cfg(test)]
mod tests {
    use super::super::leftovers::LEFTOVERS_RULE;
    use super::*;

    #[test]
    fn a_repair_answer_reads_filed_reused_and_none() {
        let filed = repair_answer("work\nDONE f224").unwrap();
        assert_eq!((filed.reused, filed.reference.as_str()), (false, "f224"));
        let reused = repair_answer("`DONE reused #12`").unwrap();
        assert_eq!((reused.reused, reused.reference.as_str()), (true, "#12"));
        let bare = repair_answer("DONE").unwrap();
        assert_eq!(bare.reference, "none");
        assert_eq!(repair_answer("HELD wait: new-ticket"), None);
        assert_eq!(repair_answer("DONEZO f1"), None);
    }

    #[test]
    fn a_main_red_wait_is_read_from_the_last_held_line() {
        for yes in [
            "HELD wait: main red",
            "x\n`HELD wait: main red`",
            "held WAIT: Main Red since abc",
            "HELD wait: main red (greenlift guard)\n",
        ] {
            assert!(waits_on_main_red(yes), "{yes}");
        }
        for no in [
            "",
            "HELD wait: CI pending",
            "HELD person: main red",
            "HELD main red",
            "HELD wait: main red\nDONE 1",
            "DONE main red",
            "HELD wait: mäin red",
            "HELD wait: main redo",
        ] {
            assert!(!waits_on_main_red(no), "{no}");
        }
    }

    fn red_event(kind: EventKind) -> Event {
        Event {
            key: "k".into(),
            kind,
            ticket: Some("t1".into()),
            detail: "ended".into(),
        }
    }

    fn note(rnd: bool) -> MainRedNote {
        MainRedNote {
            reds: vec![RedMain {
                since9: "012345678".into(),
                jobs: vec!["test (windows-latest)".into()],
            }],
            rnd,
        }
    }

    fn red_brief(kind: EventKind, red: Option<&MainRedNote>) -> String {
        brief_with_main_red(
            &red_event(kind),
            Path::new("/w/greenlift"),
            "p",
            "f.md",
            "s",
            &Said::default(),
            red,
        )
    }

    #[test]
    fn an_rnd_brief_merges_and_never_ends_on_the_main_red_wait() {
        for kind in [EventKind::Held, EventKind::Ended] {
            let text = red_brief(kind, Some(&note(true)));
            assert!(
                text.contains(
                    "main is red since 012345678: test (windows-latest) (greenlift guard)"
                ),
                "{text}"
            );
            assert!(text.contains("red main since 012345678: test (windows-latest)"));
            assert!(text.contains("merges"));
            assert!(text.contains("relaunch the ticket"));
            assert!(!text.contains("HELD wait: main red"), "{text}");
        }
    }

    #[test]
    fn a_maintenance_brief_ends_on_the_main_red_wait() {
        let text = red_brief(EventKind::Held, Some(&note(false)));
        assert!(text.contains("main is red since 012345678"));
        assert!(text.contains("end with `HELD wait: main red`"), "{text}");
    }

    #[test]
    fn a_green_repo_adds_no_red_paragraph_and_other_events_ignore_it() {
        assert!(!red_brief(EventKind::Held, None).contains("main is red"));
        assert!(!red_brief(EventKind::Done, Some(&note(false))).contains("main is red"));
    }

    #[test]
    fn a_main_red_key_counts_runs_of_one_red() {
        assert_eq!(
            main_red_key("greenlift", "0123456789abcdef", 2),
            "main_red:greenlift:012345678:2"
        );
        assert!(main_red_key("greenlift", "0123456789abcdef", 0)
            .starts_with(&main_red_prefix("greenlift", "0123456789")));
    }

    #[test]
    fn the_main_red_brief_sends_the_run_to_reuse_or_file_one_ticket() {
        let event = Event {
            key: "main_red:greenlift:012345678:0".into(),
            kind: EventKind::MainRed,
            ticket: None,
            detail: main_red_detail(
                "greenlift",
                Path::new("/w/greenlift"),
                "0123456789abcdef",
                &["test (windows-latest)".to_string()],
            ),
        };
        let said = Said {
            answer: None,
            answer_path: None,
            truncated: false,
            preview_without_plan: None,
            anchored: false,
            earlier: None,
        };
        let text = brief(&event, Path::new("/w/greenlift"), "p", "f.md", "s", &said);
        for needle in [
            "Event: main_red.",
            "since 012345678",
            "test (windows-latest)",
            "`DONE reused <ref>`",
            "greenlift programme new-ticket follow-ups",
            "HELD wait: new-ticket",
            "repairs_main = true",
            "## Look at",
            "## Answer looks like",
            "docs-only PR",
        ] {
            assert!(text.contains(needle), "{needle}: {text}");
        }
        assert!(EventKind::MainRed.small());
        assert_eq!(EventKind::MainRed.word(), "main_red");
    }

    #[test]
    fn a_hold_line_is_wait_only_when_it_says_so() {
        assert_eq!(
            hold_class("x\nHELD wait: CI pending"),
            Some(HoldClass::Wait)
        );
        assert_eq!(hold_class("HELD wait"), Some(HoldClass::Wait));
        assert_eq!(hold_class("`HELD wait: load`"), Some(HoldClass::Wait));
        assert_eq!(hold_class("HELD person: sudo"), Some(HoldClass::Person));
        assert_eq!(hold_class("HELD"), Some(HoldClass::Person));
        assert_eq!(hold_class("HELD needs sudo"), Some(HoldClass::Person));
        assert_eq!(
            hold_class("HELD waiting on a person"),
            Some(HoldClass::Person)
        );
        assert_eq!(hold_class("HELDX wait: y"), None);
        assert_eq!(hold_class("DONE none"), None);
        assert_eq!(hold_class("HELD wait: a\nDONE 4"), None);
        assert_eq!(hold_class(""), None);
    }

    #[test]
    fn a_wait_hold_comes_back_after_its_growing_backoff_and_stops_at_the_limit() {
        let secs: Vec<i64> = (0..6).map(wait_backoff_secs).collect();
        assert_eq!(secs, [3600, 7200, 14400, 28800, 86400, 86400]);
        let mut entry = Entry::pending("s".into(), EventKind::Held, None, 100);
        let wait = Some(HoldClass::Wait);
        assert!(!wait_due(&entry, wait, 100 + 3599));
        assert!(wait_due(&entry, wait, 100 + 3600));
        assert!(!wait_due(
            &entry,
            Some(HoldClass::Person),
            100 + 10 * DAY_SECS
        ));
        assert!(!wait_due(&entry, None, 100 + 10 * DAY_SECS));
        entry.waits = 4;
        assert!(!wait_due(&entry, wait, 100 + DAY_SECS - 1));
        assert!(wait_due(&entry, wait, 100 + DAY_SECS));
        assert!(wait_pending(&entry, wait));
        entry.waits = WAIT_RERUNS_MAX;
        assert!(!wait_due(&entry, wait, 100 + 10 * DAY_SECS));
        assert!(!wait_pending(&entry, wait));
    }

    #[test]
    fn the_brief_tells_a_held_run_to_classify_and_a_fold_to_wait() {
        let event = |kind| Event {
            key: "k".into(),
            kind,
            ticket: Some("t1".into()),
            detail: "HELD x".into(),
        };
        let said = Said {
            answer: None,
            preview_without_plan: None,
            anchored: false,
            ..Said::default()
        };
        let repo = Path::new("/r");
        let held = brief(&event(EventKind::Held), repo, "p", "f.md", "s", &said);
        assert!(held.contains("HELD wait: <reason>") && held.contains("HELD person: <reason>"));
        let done = brief(&event(EventKind::Done), repo, "p", "f.md", "s", &said);
        assert!(done.contains("HELD wait: <why>"));
    }

    fn entry(state: RunState, at: i64) -> Entry {
        Entry {
            session: "s".into(),
            state,
            kind: EventKind::Done,
            ticket: Some("t1".into()),
            started_at: at,
            pid: None,
            process_start: None,
            emitted: false,
            stale_said: false,
            attempts: 1,
            failed_said: false,
            earlier: Vec::new(),
            network_retries: 0,
            preview_relaunch: false,
            drift_said: false,
            drift_hold: false,
            left_checked: false,
            waits: 0,
            rerun: false,
            place_released: false,
        }
    }

    #[test]
    fn runs_in_day_counts_each_kind_against_its_own_allowance() {
        let mut events = BTreeMap::new();
        for index in 0..3 {
            events.insert(format!("d{index}"), entry(RunState::Started, 100));
        }
        let mut ended = entry(RunState::Started, 100);
        ended.kind = EventKind::Ended;
        ended.earlier = vec![PastRun {
            session: "e0".into(),
            started_at: 90,
            network: false,
        }];
        events.insert("e".into(), ended);
        let mut held = entry(RunState::Started, 100);
        held.kind = EventKind::Held;
        events.insert("h".into(), held);
        assert_eq!(runs_in_day(&events, 200, EventKind::Done), 3);
        assert_eq!(runs_in_day(&events, 200, EventKind::Ended), 3);
        assert_eq!(runs_in_day(&events, 200, EventKind::Relay), 3);
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    fn row(state: RowState, report: Option<&str>) -> LaunchRow {
        LaunchRow {
            ticket: "t1".into(),
            session: "s1".into(),
            state,
            report: report.map(|text| RowReport { text: text.into() }),
            reason: Some("no report".into()),
            claim_held: false,
            launched_at: None,
            cluster: None,
            unstarted: None,
        }
    }

    #[test]
    fn a_done_report_is_folded_even_once_its_ticket_closed() {
        let done = row(RowState::Done, Some("DONE 5"));
        for open in [true, false] {
            let event = done.event(open).unwrap();
            assert_eq!(event.kind, EventKind::Done);
            assert_eq!(event.key, "s1");
            assert_eq!(event.detail, "DONE 5");
        }
        assert!(row(RowState::Running, None).event(true).is_none());
        assert!(row(RowState::Unrecorded, None).event(true).is_none());
    }

    #[test]
    fn held_and_ended_launches_are_events_only_while_the_ticket_is_open() {
        let held = row(RowState::Held, Some("HELD x"));
        let ended = row(RowState::Ended, None);
        assert_eq!(held.event(true).unwrap().kind, EventKind::Held);
        assert_eq!(ended.event(true).unwrap().detail, "no report");
        assert!(held.event(false).is_none());
        assert!(ended.event(false).is_none());
    }

    fn head(merged: bool, committed_unix: i64) -> RefHead {
        RefHead {
            ticket: "t1".into(),
            tip: "abc123".into(),
            committed_unix,
            merged,
        }
    }

    #[test]
    fn a_branch_idle_over_a_day_makes_one_ended_event_keyed_by_its_head() {
        let now = 10 * DAY_SECS;
        let event = stranded_event(&head(false, now - DAY_SECS - 1), None, now).unwrap();
        assert_eq!(event.kind, EventKind::Ended);
        assert_eq!(event.key, "stranded:t1:abc123");
        assert_eq!(event.ticket.as_deref(), Some("t1"));
        assert!(event.stranded());
        assert_eq!(event.detail, "idle 24h");
        // The same head makes the same key; a new head makes another.
        let moved = RefHead {
            tip: "def456".into(),
            ..head(false, now - 2 * DAY_SECS)
        };
        assert_ne!(stranded_event(&moved, None, now).unwrap().key, event.key);
    }

    #[test]
    fn a_fresh_branch_or_a_recent_launch_makes_no_event() {
        let now = 10 * DAY_SECS;
        assert!(stranded_event(&head(false, now - DAY_SECS), None, now).is_none());
        let old = head(false, now - 5 * DAY_SECS);
        assert!(stranded_event(&old, Some(now - 3600), now).is_none());
        assert!(stranded_event(&old, Some(now - 3 * DAY_SECS), now).is_some());
    }

    #[test]
    fn a_merged_branch_is_briefed_as_close_the_ticket_or_say_why_not() {
        let now = 10 * DAY_SECS;
        let said = Said {
            answer: None,
            preview_without_plan: None,
            anchored: false,
            ..Said::default()
        };
        let merged = stranded_event(&head(true, now - 2 * DAY_SECS), None, now).unwrap();
        let text = brief(&merged, Path::new("/r"), "prog", "t1.md", "s", &said);
        assert!(text.contains("already merged"), "{text}");
        assert!(text.contains("close the ticket"), "{text}");
        let idle = stranded_event(&head(false, now - 2 * DAY_SECS), None, now).unwrap();
        let text = brief(&idle, Path::new("/r"), "prog", "t1.md", "s", &said);
        assert!(text.contains("was parked"), "{text}");
        assert!(!text.contains("already merged"), "{text}");
    }

    #[test]
    fn a_long_answer_keeps_its_end() {
        let long = format!("{}END", "é".repeat(ANSWER_CHARS));
        let tail = answer_tail(&long);
        assert_eq!(tail.chars().count(), ANSWER_CHARS);
        assert!(tail.ends_with("END"));
        assert_eq!(answer_tail("short"), "short");
    }

    #[test]
    fn the_drained_key_changes_with_the_ticket_sets() {
        let open: BTreeSet<String> = ["t1".to_string()].into();
        let closed: BTreeSet<String> = ["t2".to_string()].into();
        let none = BTreeSet::new();
        assert_ne!(drained_key(&open, &closed), drained_key(&none, &closed));
        assert_ne!(drained_key(&none, &closed), drained_key(&none, &open));
        assert_eq!(drained_key(&open, &closed), drained_key(&open, &closed));
    }

    #[test]
    fn the_small_model_is_for_done_and_a_bad_override_names_its_variable() {
        assert_eq!(model_for(EventKind::Done, &no_env).unwrap(), "haiku");
        assert_eq!(model_for(EventKind::Held, &no_env).unwrap(), "opus");
        assert_eq!(model_for(EventKind::Drained, &no_env).unwrap(), "opus");
        let env = |name: &str| (name == LARGE_MODEL_ENV).then(|| "sonnet-5-5".to_string());
        assert_eq!(model_for(EventKind::Ended, &env).unwrap(), "sonnet-5-5");
        let bad = |name: &str| (name == SMALL_MODEL_ENV).then(|| "no way; rm".to_string());
        let error = model_for(EventKind::Done, &bad).unwrap_err();
        assert_eq!(error.variable, SMALL_MODEL_ENV);
        assert!(error.to_string().contains(SMALL_MODEL_ENV), "{error}");
    }

    #[test]
    fn a_present_key_starts_nothing_but_a_dead_pending_one_runs_again() {
        let never = |_: &Entry| RunSeen::NeverRan;
        let fine = |_: &Entry| RunSeen::Fine;
        assert_eq!(decide(None, &never), Decision::Run);
        let started = entry(RunState::Started, 0);
        assert_eq!(decide(Some(&started), &fine), Decision::Skip);
        let pending = entry(RunState::Pending, 0);
        assert_eq!(decide(Some(&pending), &never), Decision::Run);
        assert_eq!(decide(Some(&pending), &fine), Decision::Skip);
        // A pending run that did execute and failed is retried like a started one.
        let failed = |_: &Entry| RunSeen::Failed;
        assert_eq!(decide(Some(&pending), &failed), Decision::Retry);
    }

    #[test]
    fn a_failed_run_is_retried_until_its_attempts_are_spent() {
        let failed = |_: &Entry| RunSeen::Failed;
        let mut started = entry(RunState::Started, 0);
        assert_eq!(decide(Some(&started), &failed), Decision::Retry);
        started.attempts = MAX_ATTEMPTS;
        assert_eq!(decide(Some(&started), &failed), Decision::Skip);
    }

    #[test]
    fn a_run_failed_on_a_bad_exit_or_result_and_not_while_it_runs() {
        let good = br#"{"type":"result","is_error":false,"session_id":"s","result":"DONE none"}"#;
        let bad = br#"{"type":"result","is_error":true,"session_id":"s","result":"rate limited"}"#;
        assert!(!run_failed(None, None, "s"));
        assert!(!run_failed(Some(0), Some(good), "s"));
        assert!(run_failed(Some(0), Some(bad), "s"));
        assert!(run_failed(Some(0), None, "s"));
        assert!(run_failed(Some(1), Some(good), "s"));
    }

    #[test]
    fn runs_in_a_rolling_day_count_only_the_recent() {
        let mut events = BTreeMap::new();
        events.insert("a".into(), entry(RunState::Started, 100));
        events.insert("b".into(), entry(RunState::Started, 100 + DAY_SECS));
        assert_eq!(runs_in_day(&events, 200 + DAY_SECS, EventKind::Done), 1);
        assert_eq!(runs_in_day(&events, 200, EventKind::Done), 2);
        let mut retried = entry(RunState::Started, 100 + DAY_SECS);
        retried.earlier = vec![
            PastRun {
                session: "s0".into(),
                started_at: 90 + DAY_SECS,
                network: false,
            },
            PastRun {
                session: "old".into(),
                started_at: 0,
                network: false,
            },
        ];
        events.insert("c".into(), retried);
        assert_eq!(runs_in_day(&events, 200 + DAY_SECS, EventKind::Done), 3);
    }

    #[test]
    fn the_store_round_trips_atomically_and_an_absent_file_is_empty() {
        let dir = greenlift_core::test_support::short_temp_dir("drive-store");
        let path = dir.join("p").join("events.json");
        assert_eq!(Store::read(&path).unwrap(), Store::default());
        let mut store = Store::default();
        store.events.insert("k".into(), entry(RunState::Pending, 7));
        store.write(&path).unwrap();
        assert_eq!(Store::read(&path).unwrap(), store);
        std::fs::write(&path, "{ not json").unwrap();
        assert!(Store::read(&path).is_err());
    }

    #[test]
    fn the_runs_of_every_programme_are_listed_for_the_ceiling() {
        let state = greenlift_core::test_support::short_temp_dir("drive-runs");
        assert_eq!(run_sessions_since(&state, 0), (Vec::new(), true));
        let mut store = Store::default();
        store
            .events
            .insert("old".into(), entry(RunState::Started, 5));
        store
            .events
            .insert("new".into(), entry(RunState::Started, 50));
        store
            .write(&programme_dir(&state, "r", "p").join("events.json"))
            .unwrap();
        std::fs::write(lock_path(&state, "r", "p"), "").unwrap();
        assert_eq!(
            run_sessions_since(&state, 10),
            (vec!["s".to_string()], true)
        );
        std::fs::write(programme_dir(&state, "r", "p").join("events.json"), "{").unwrap();
        assert!(!run_sessions_since(&state, 0).1);
    }

    #[test]
    fn state_paths_are_one_flat_name_per_programme() {
        let state = Path::new("/s");
        assert_eq!(
            lock_path(state, "repo/x", "a b"),
            Path::new("/s/drive/repo_x-a_b.lock")
        );
        assert_eq!(programme_dir(state, "r", "p"), Path::new("/s/drive/r-p"));
    }

    #[test]
    fn the_brief_names_the_event_and_the_ticket_and_ends_with_the_report_line() {
        let event = Event {
            key: "s1".into(),
            kind: EventKind::Ended,
            ticket: Some("t3".into()),
            detail: "no report".into(),
        };
        let text = brief(
            &event,
            Path::new("/r"),
            "prog",
            "docs/programmes/prog/t3.md",
            "sess",
            &Said::default(),
        );
        assert!(text.contains("t3"));
        assert!(text.contains("ended without a report"));
        assert!(text.contains("DONE <PR or none>"));
        let drained = Event {
            key: "d".into(),
            kind: EventKind::Drained,
            ticket: None,
            detail: "open: none".into(),
        };
        let closing = brief(
            &drained,
            Path::new("/r"),
            "prog",
            "map.md",
            "sess",
            &Said::default(),
        );
        assert!(closing.contains("## Handoff"));
        let folded = brief(
            &event,
            Path::new("/r"),
            "prog",
            "docs/programmes/prog/t3.md",
            "sess",
            &Said {
                answer: Some("follow-up: tidy"),
                ..Said::default()
            },
        );
        assert!(folded.contains("follow-up: tidy"));
    }

    #[test]
    fn a_fold_brief_runs_the_map_merge_driver_install() {
        let done = Event {
            key: "s2".into(),
            kind: EventKind::Done,
            ticket: Some("t3".into()),
            detail: "DONE none".into(),
        };
        let fold = brief(
            &done,
            Path::new("/r"),
            "prog",
            "docs/programmes/prog/t3.md",
            "sess",
            &Said::default(),
        );
        assert!(fold.contains("greenlift install --git --write"));
    }

    #[test]
    fn a_fold_brief_names_the_drift_line_only_on_an_anchored_map() {
        let done = Event {
            key: "s1".into(),
            kind: EventKind::Done,
            ticket: Some("t3".into()),
            detail: "DONE 9".into(),
        };
        let ask = |anchored| {
            brief(
                &done,
                Path::new("/r"),
                "prog",
                "t3.md",
                "sess",
                &Said {
                    anchored,
                    ..Said::default()
                },
            )
        };
        let anchored = ask(true);
        for want in [
            "drift: serves|widens|contradicts — <one line>",
            "`grilling` decision ticket",
            "blocked_by",
            "mode = \"hitl\"",
            "pause = { reason = \"drift: <line>\"",
        ] {
            assert!(anchored.contains(want), "{want}");
        }
        assert!(
            anchored.find("drift: serves").unwrap()
                < anchored.find("End your final answer").unwrap()
        );
        assert!(!ask(false).contains("drift:"));
    }

    fn every_kind_event(kind: EventKind, detail: &str) -> Event {
        Event {
            key: "k".into(),
            kind,
            ticket: Some("t3".into()),
            detail: detail.into(),
        }
    }

    #[test]
    fn every_event_brief_and_the_anchored_done_brief_carry_the_rule_and_order_the_lines() {
        let said = Said {
            anchored: true,
            ..Said::default()
        };
        let stranded = ["parked", STRANDED_MERGED];
        let mut briefs = [
            every_kind_event(EventKind::Done, "DONE 9"),
            every_kind_event(EventKind::Held, "HELD x"),
            every_kind_event(EventKind::Ended, "no report"),
            every_kind_event(EventKind::Drained, "open: none"),
        ]
        .iter()
        .map(|event| brief(event, Path::new("/r"), "p", "t3.md", "s", &said))
        .collect::<Vec<_>>();
        for detail in stranded {
            let mut event = every_kind_event(EventKind::Ended, detail);
            event.key = format!("{STRANDED_PREFIX}{detail}");
            assert!(event.stranded());
            briefs.push(brief(&event, Path::new("/r"), "p", "t3.md", "s", &said));
        }
        let held_preview = Said {
            preview_without_plan: Some("k"),
            ..Said::default()
        };
        briefs.push(brief(
            &every_kind_event(EventKind::Held, "preview"),
            Path::new("/r"),
            "p",
            "t3.md",
            "s",
            &held_preview,
        ));
        for text in &briefs {
            assert!(text.contains(LEFTOVERS_RULE), "{text}");
            assert!(text.contains("`left: none` or `left: filed <ids|-> ; hitl <ids|->`"));
            assert!(text.find("`left: none`").unwrap() < text.find("`DONE <PR or none>`").unwrap());
        }
        let done = &briefs[0];
        let drift = done.find("`drift: serves|widens|contradicts").unwrap();
        let left = done
            .find("End your final answer with one plain ASCII line")
            .unwrap();
        let report = done.find("then one line: `DONE <PR or none>`").unwrap();
        assert!(drift < left && left < report);
        assert!(LEFTOVERS_RULE.contains("`leftovers:`"));
    }

    #[test]
    fn no_brief_puts_a_decision_in_a_held_person_reason() {
        let said = Said::default();
        for kind in [
            EventKind::Done,
            EventKind::Held,
            EventKind::Ended,
            EventKind::Drained,
        ] {
            let text = brief(
                &every_kind_event(kind, "HELD x"),
                Path::new("/r"),
                "p",
                "t3.md",
                "s",
                &said,
            );
            assert!(!text.contains("or a decision"), "{text}");
            assert!(!text.contains("reasons, the person's steps"), "{text}");
        }
        let text = brief(
            &every_kind_event(EventKind::Held, "HELD x"),
            Path::new("/r"),
            "p",
            "t3.md",
            "s",
            &said,
        );
        assert!(text.contains("`HELD person: <reason>` for a secret, sudo or a physical step"));
        for detail in ["parked", STRANDED_MERGED] {
            let mut event = every_kind_event(EventKind::Ended, detail);
            event.key = format!("{STRANDED_PREFIX}{detail}");
            let text = brief(&event, Path::new("/r"), "p", "t3.md", "s", &said);
            assert!(!text.contains("or a decision"), "{text}");
        }
    }

    #[test]
    fn a_truncated_answer_sends_the_fold_to_the_full_source() {
        let long = format!(
            "Still open: rerun it\n{}\nDONE 1",
            "x".repeat(ANSWER_CHARS + 10)
        );
        assert!(answer_truncated(&long));
        assert!(!answer_tail(&long).contains("Still open"));
        let path = Path::new("/state/launches/s1.json");
        let text = brief(
            &every_kind_event(EventKind::Done, "DONE 1"),
            Path::new("/r"),
            "p",
            "t3.md",
            "s",
            &Said {
                answer: Some(&long),
                answer_path: Some(path),
                truncated: answer_truncated(&long),
                ..Said::default()
            },
        );
        assert!(text.contains("/state/launches/s1.json"), "{text}");
        assert!(text.contains("Read the complete"));
        assert!(text.contains("`left: unread`, never `left: none`"));
        let short = brief(
            &every_kind_event(EventKind::Done, "DONE 1"),
            Path::new("/r"),
            "p",
            "t3.md",
            "s",
            &Said {
                answer: Some("short"),
                ..Said::default()
            },
        );
        assert!(!short.contains("Read the complete"));
    }

    #[test]
    fn parse_left_reads_none_ids_spacing_unread_and_rejects_the_rest() {
        let ids = |filed: &[&str], hitl: &[&str]| {
            Some(Left::Filed {
                filed: filed.iter().map(ToString::to_string).collect(),
                hitl: hitl.iter().map(ToString::to_string).collect(),
            })
        };
        assert_eq!(parse_left("x\nleft: none\nDONE 1"), Some(Left::Clear));
        assert_eq!(parse_left("`Left: None`"), Some(Left::Clear));
        assert_eq!(parse_left("left: filed t80; hitl -"), ids(&["t80"], &[]));
        assert_eq!(
            parse_left("left: filed t80, t81 ; hitl t82"),
            ids(&["t80", "t81"], &["t82"])
        );
        assert_eq!(parse_left("left: filed - ; hitl -"), ids(&[], &[]));
        assert_eq!(parse_left("left: unread"), Some(Left::Unread));
        assert_eq!(
            parse_left("left: none\nleft: filed t1;hitl t2"),
            ids(&["t1"], &["t2"])
        );
        assert_eq!(parse_left("left: filed T80; hitl -"), ids(&["T80"], &[]));
        assert_eq!(parse_left("left: filedt1;hitl t2"), None);
        assert_eq!(parse_left("left: filed t1;hitlt2"), None);
        assert_eq!(
            parse_left("left: filed t1 ; hitl t5, t5"),
            ids(&["t1"], &["t5"])
        );
        let line = |count: usize| {
            format!(
                "left: filed - ; hitl {}",
                vec!["t1234567"; count].join(", ")
            )
        };
        assert!(parse_left(&line(150)).is_some(), "under the limit");
        assert_eq!(parse_left(&line(300)), None, "over the limit is malformed");
        assert_eq!(parse_left("left: some things"), None);
        assert_eq!(parse_left("left: filed t1"), None);
        assert_eq!(parse_left("left: filed t1, ; hitl -"), None);
        assert_eq!(parse_left("DONE 1\nnothing here"), None);
    }

    #[test]
    fn parse_drift_reads_the_last_drift_line_whatever_its_case_and_dash() {
        let read = |text: &str| parse_drift(text).map(|(drift, line)| (drift.word(), line));
        assert_eq!(read("drift: serves - a"), Some(("serves", "a".into())));
        assert_eq!(
            read("x\nDrift: Widens — b\nDONE 1"),
            Some(("widens", "b".into()))
        );
        assert_eq!(
            read("`drift: contradicts: c`"),
            Some(("contradicts", "c".into()))
        );
        assert_eq!(
            read("drift: contradicts – en dash"),
            Some(("contradicts", "en dash".into()))
        );
        assert_eq!(
            read("drift: contradicts"),
            Some(("contradicts", String::new()))
        );
        assert_eq!(
            read("drift: serves - old\ndrift: contradicts - new"),
            Some(("contradicts", "new".into()))
        );
        assert_eq!(read("drift: maybe - d"), None);
        assert_eq!(read("DONE 1"), None);
        assert_eq!(
            read("drift: contradicts - a\u{1b}[31m  b\r\tc"),
            Some(("contradicts", "a[31m b c".into()))
        );
        let long = format!("drift: contradicts - {}", "é".repeat(10_000));
        let (_, line) = parse_drift(&long).unwrap();
        assert_eq!(line.chars().count(), DRIFT_LINE_MAX);
    }

    #[test]
    fn an_older_store_entry_reads_with_no_drift_marks() {
        let mut stored = serde_json::to_value(entry(RunState::Started, 1)).unwrap();
        let object = stored.as_object_mut().unwrap();
        object.remove("drift_said");
        object.remove("drift_hold");
        let old: Entry = serde_json::from_value(stored).unwrap();
        assert!(!old.drift_said && !old.drift_hold);
    }

    const PREVIEW: &str = "HELD push-preview guard needs a person's approval of a browser preview";

    fn held(key: &str, detail: &str) -> Event {
        Event {
            key: key.into(),
            kind: EventKind::Held,
            ticket: Some("t3".into()),
            detail: detail.into(),
        }
    }

    fn marked(key: &str, ticket: &str) -> (String, Entry) {
        let mut marked = entry(RunState::Started, 0);
        marked.ticket = Some(ticket.into());
        marked.preview_relaunch = true;
        (key.into(), marked)
    }

    /// `plan` is the branch's answer, `None` a read that failed: a failed
    /// read is an error only when the read was needed.
    fn judged(
        event: &Event,
        plan: Option<BranchPlan>,
        entries: &BTreeMap<String, Entry>,
    ) -> Option<String> {
        preview_without_plan(event, "alpha:p/t3", || plan.ok_or("unread"), entries).unwrap_or_else(
            |unread| {
                assert_eq!(unread, "unread");
                None
            },
        )
    }

    #[test]
    fn preview_without_plan_overrides_a_plan_less_preview_hold_once_per_ticket() {
        let none = BTreeMap::new();
        let event = held("s1", PREVIEW);
        let key = Some("alpha:p/t3".to_string());
        assert_eq!(judged(&event, Some(BranchPlan::Missing), &none), key);
        let own: BTreeMap<_, _> = [marked("s1", "t3")].into();
        assert_eq!(judged(&event, Some(BranchPlan::Named), &own), key);
        assert_eq!(judged(&event, None, &own), key);
        for read in [Some(BranchPlan::Named), Some(BranchPlan::NoBranch), None] {
            assert_eq!(judged(&event, read, &none), None);
        }
        let other: BTreeMap<_, _> = [marked("s0", "t3")].into();
        assert_eq!(judged(&event, Some(BranchPlan::Missing), &other), None);
        let another_ticket: BTreeMap<_, _> = [marked("s0", "t9")].into();
        assert_eq!(
            judged(&event, Some(BranchPlan::Missing), &another_ticket),
            key
        );
        let sudo = held("s1", "HELD needs sudo");
        assert_eq!(judged(&sudo, Some(BranchPlan::Missing), &none), None);
        let ended = Event {
            kind: EventKind::Ended,
            ..held("s1", PREVIEW)
        };
        assert_eq!(judged(&ended, Some(BranchPlan::Missing), &none), None);
    }

    #[test]
    fn preview_relaunch_loads_false_from_an_older_store_and_round_trips() {
        let mut stored = serde_json::to_value(entry(RunState::Started, 1)).unwrap();
        stored.as_object_mut().unwrap().remove("preview_relaunch");
        let old: Entry = serde_json::from_value(stored).unwrap();
        assert!(!old.preview_relaunch);
        let (_, marked) = marked("k", "t3");
        let text = serde_json::to_string(&marked).unwrap();
        assert_eq!(serde_json::from_str::<Entry>(&text).unwrap(), marked);
        assert!(marked.preview_relaunch);
    }

    #[test]
    fn a_held_preview_is_told_to_relaunch_only_when_its_plan_is_missing() {
        assert!(names_preview(PREVIEW));
        assert!(names_preview("HELD needs a preview approval"));
        assert!(!names_preview("HELD needs sudo"));
        let event = held("s1", PREVIEW);
        let ask = |named: Option<&str>| {
            brief(
                &event,
                Path::new("/r"),
                "p",
                "f.md",
                "sess",
                &Said {
                    preview_without_plan: named,
                    ..Said::default()
                },
            )
        };
        let relaunch = ask(Some("alpha:p/t3"));
        for want in [
            "ADR-0098",
            "ticket: alpha:p/t3",
            "Do not hold it",
            "greenlift programme relaunch p t3 --session sess",
        ] {
            assert!(relaunch.contains(want), "{want}: {relaunch}");
        }
        assert!(!relaunch.contains("record `held:"));
        let today = ask(None);
        assert!(today.contains("hold it: leave the ticket open"));
        assert!(!today.contains("ADR-0098"));
    }

    #[test]
    fn network_down_runs_do_not_count_toward_the_daily_cap() {
        let mut with_network_run = entry(RunState::Started, 100);
        with_network_run.earlier = vec![
            PastRun {
                session: "n".into(),
                started_at: 90,
                network: true,
            },
            PastRun {
                session: "r".into(),
                started_at: 95,
                network: false,
            },
        ];
        let entries = BTreeMap::from([("k".to_string(), with_network_run)]);
        assert_eq!(runs_in_day(&entries, 200, EventKind::Done), 2);
    }

    #[test]
    fn rearm_resets_only_the_given_up_events_the_filter_selects() {
        let mut given_up = entry(RunState::Started, 100);
        given_up.failed_said = true;
        given_up.attempts = 3;
        given_up.network_retries = 24;
        given_up.ticket = Some("t1".into());
        let mut other = given_up.clone();
        other.ticket = Some("t2".into());
        let live = entry(RunState::Started, 100);
        let mut store = Store::default();
        store.events.insert("a".into(), given_up);
        store.events.insert("b".into(), other);
        store.events.insert("c".into(), live);
        let filter = RearmFilter {
            ticket: Some("t1".into()),
            to: Some(101),
            ..RearmFilter::default()
        };
        assert_eq!(
            store.rearm(&filter),
            vec![("a".to_string(), Some("t1".to_string()))]
        );
        assert_eq!(store.events["a"].attempts, 0);
        assert_eq!(store.events["a"].network_retries, 0);
        assert!(!store.events["a"].failed_said);
        assert_eq!(store.events["b"].attempts, 3);
        let late = RearmFilter {
            to: Some(100),
            ..RearmFilter::default()
        };
        assert!(store.rearm(&late).is_empty());
    }

    #[test]
    fn a_release_covers_only_the_launches_it_came_after() {
        let mut store = Store::default();
        assert!(
            !store.covers("t1", Some(1), "s1"),
            "no release covers nothing"
        );
        assert!(store.release("t1", 500));
        assert!(
            !store.release("t1", 900),
            "a second release keeps the first"
        );
        assert_eq!(store.released["t1"], 500);
        assert!(store.covers("t1", Some(499), "s1"));
        assert!(
            !store.covers("t1", Some(500), "s1"),
            "a launch in the release second with no event is after it"
        );
        store
            .events
            .insert("s1".into(), entry(RunState::Started, 100));
        assert!(
            store.covers("t1", Some(500), "s1"),
            "a launch in the release second with an event is before it"
        );
        assert!(!store.covers("t1", Some(500), "s2"));
        assert!(!store.covers("t1", Some(501), "s1"));
        assert!(store.covers("t1", None, "s1"), "an untimed record is old");
        assert!(!store.covers("t2", Some(1), "s1"));
    }

    #[test]
    fn only_held_or_ended_entries_can_be_released() {
        let mut store = Store::default();
        for (key, kind, ticket) in [
            ("a", EventKind::Held, "t1"),
            ("b", EventKind::Ended, "t2"),
            ("c", EventKind::Done, "t3"),
        ] {
            store.events.insert(
                key.into(),
                Entry::pending(key.into(), kind, Some(ticket.into()), 1),
            );
        }
        assert!(store.holds_ticket("t1") && store.holds_ticket("t2"));
        assert!(!store.holds_ticket("t3"), "a fold is never released");
        assert_eq!(store.held_tickets(), ["t1", "t2"]);
    }

    #[test]
    fn a_rerun_marks_only_the_newest_event_of_a_ticket_when_it_is_held() {
        let held = |kind, ticket: &str, at| {
            let mut entry = Entry::pending("s".into(), kind, Some(ticket.into()), at);
            entry.state = RunState::Started;
            entry.emitted = true;
            entry
        };
        let mut store = Store::default();
        store
            .events
            .insert("old".into(), held(EventKind::Held, "t1", 1));
        store
            .events
            .insert("new".into(), held(EventKind::Ended, "t1", 2));
        assert_eq!(store.rerun("t1"), Ok(Rerun::Marked("new".into())));
        assert_eq!(store.rerun("t1"), Ok(Rerun::Already("new".into())));
        assert!(store.events["new"].rerun && !store.events["old"].rerun);
        assert_eq!(store.rerun("t9"), Err(RerunRefusal::NoEvent));
        // A newer fold, and a `HELD wait` the tick re-runs by itself.
        store
            .events
            .insert("held2".into(), held(EventKind::Held, "t2", 1));
        store
            .events
            .insert("done2".into(), held(EventKind::Done, "t2", 2));
        assert_eq!(store.rerun("t2"), Err(RerunRefusal::NotHeld));
        let mut waiting = held(EventKind::Held, "t3", 1);
        waiting.emitted = false;
        store.events.insert("wait3".into(), waiting);
        assert_eq!(store.rerun("t3"), Err(RerunRefusal::NotHeld));
        assert_eq!(store.rerunnable_tickets(), ["t1"]);
        // A release wins: it clears the mark and refuses a new one.
        assert!(store.release("t1", 9));
        assert!(!store.events["new"].rerun);
        assert_eq!(store.rerun("t1"), Err(RerunRefusal::Released));
    }

    #[test]
    fn an_unmarked_entry_is_written_as_before_and_an_older_one_reads_unmarked() {
        let mut one = entry(RunState::Started, 1);
        let text = serde_json::to_string(&one).unwrap();
        assert!(!text.contains("rerun"), "{text}");
        assert!(!serde_json::from_str::<Entry>(&text).unwrap().rerun);
        one.rerun = true;
        let text = serde_json::to_string(&one).unwrap();
        assert!(serde_json::from_str::<Entry>(&text).unwrap().rerun);
    }

    #[test]
    fn every_brief_that_names_relaunch_says_a_failed_launch_waits() {
        let ask = |event: &Event, named: Option<&str>| {
            let said = Said {
                preview_without_plan: named,
                ..Said::default()
            };
            brief(event, Path::new("/r"), "p", "f.md", "sess", &said)
        };
        let of = |kind, key: &str, detail: &str| Event {
            kind,
            key: key.into(),
            detail: detail.into(),
            ..held("s1", PREVIEW)
        };
        let stranded = stranded_key("t3", "abc");
        for text in [
            ask(&held("s1", PREVIEW), Some("alpha:p/t3")),
            ask(&of(EventKind::Held, "s1", "HELD needs sudo"), None),
            ask(&of(EventKind::Ended, "s1", "no report"), None),
            ask(&of(EventKind::Ended, &stranded, STRANDED_MERGED), None),
            ask(&of(EventKind::Ended, &stranded, "2 h ago"), None),
        ] {
            assert!(text.contains("greenlift programme relaunch p t3"), "{text}");
            assert!(text.contains(r#"`"stopped":"launch_failed"`"#), "{text}");
            assert!(
                text.contains("end with `HELD wait: launch failed`"),
                "{text}"
            );
            for stop in ["host_full", "load_high", "starts_busy"] {
                assert!(text.contains(stop), "{text}");
            }
            assert!(
                text.contains("end with `HELD wait: no host place`"),
                "{text}"
            );
        }
        assert_eq!(
            hold_class("HELD wait: launch failed"),
            Some(HoldClass::Wait)
        );
    }

    #[test]
    fn only_no_host_place_is_the_wait_a_release_ends() {
        for yes in ["HELD wait: no host place", "x\n`held wait: No Host Place.`"] {
            assert!(waits_on_host_place(yes), "{yes}");
        }
        for no in [
            "HELD wait: no host placement",
            "HELD wait: host load",
            "HELD person: no host place",
            "HELD wait: no host place\nDONE 4",
        ] {
            assert!(!waits_on_host_place(no), "{no}");
        }
    }

    #[test]
    fn a_store_without_releases_reads_and_writes_as_before() {
        let store: Store = serde_json::from_str(r#"{"events":{}}"#).expect("an older store reads");
        assert!(store.released.is_empty());
        let text = serde_json::to_string(&store).expect("serialise");
        assert!(!text.contains("released"), "{text}");
        let mut released = store.clone();
        released.release("t1", 5);
        let text = serde_json::to_string(&released).expect("serialise");
        let back: Store = serde_json::from_str(&text).expect("read back");
        assert_eq!(back.released["t1"], 5);
    }
}
