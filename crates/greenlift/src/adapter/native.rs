//! The native launch of a dispatch (SPEC §23).
//!
//! `greenlift run` does not start the worker, the reviewer or the planner: it
//! asks the greenlift plugin of the parent Claude Code session to spawn it as a
//! subagent of its kind, so
//! Claude Code renders it as its own. This backend writes that request as a protocol
//! line (SPEC §29), registers it with the coordinator, and waits for the
//! plugin's `greenlift native bound` and `greenlift native stopped` calls, which
//! carry the agent and what it spent. The engine then judges the attempt as
//! it judges any other. Every dispatch is native: greenlift starts no
//! `claude` process of its own but the probes of the harness.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use crate::adapter::loopguard::{
    redacted_one_line, same_output_phrase, shown, Evidence, LoopFired, LoopGuard,
    DEFAULT_LOOP_THRESHOLD,
};
use greenlift_admission::admission::{
    AgentStatus, AgentUsage, Gate, GateError, NativeAsk, NativeProgress, NativeState,
    RegisterOutcome, StoppedReport, ADMISSION_POLL,
};
use greenlift_core::money::MicroUsd;
use greenlift_core::native::{
    agent_type, has_definition, kind_word, plugin_agent_type, HELLO_FRESH,
};
use greenlift_core::orchestration::transcript::parse_tool_events;
use greenlift_core::orchestration::{
    parse_transcript, price, unpriced_reason, CacheWrites, PriceTable, Speed, UsageRecord,
    UsageSource,
};
use greenlift_core::procs::Ended;
use greenlift_core::protocol::{AgentKind, Request, Wire};
use greenlift_policy::backend::{
    claims_blockage, Backend, BackendError, Capabilities, Cost, Harness, LaunchResult, LaunchSpec,
    UsageReport,
};
use greenlift_policy::policy::{EffortId, LoopGuardMode};

/// The label a worker that was never spawned ends with.
const SPAWN_MISSING: &str = "native_spawn_missing";

/// The label an attempt whose model has no shipped agent definition of its
/// kind ends with. The label keeps the name it has had since workers were
/// the only native dispatch.
const WORKER_MISSING: &str = "native_worker_missing";

/// The label an attempt ends with when the session's plugin stopped saying hello.
/// A result with this label leads its `failure_detail` and carries the agent
/// that was bound, if one was, in `session_id`: the worker was never told to
/// stop and may still be writing.
pub const MOD_GONE: &str = "mod_gone";

/// The prefix of a stop the coordinator never acknowledged: the plugin may be
/// fine, the worker is what did not answer.
pub const STOP_UNACKNOWLEDGED: &str = "stop_unacknowledged";

/// A pass of the wait loop that took this much longer than its sleep means
/// the host was suspended in between (a laptop lid, deep sleep): a process
/// is not scheduled while the machine sleeps, so neither the plugin's
/// heartbeat nor this loop ran.
const SUSPEND_GAP: Duration = Duration::from_secs(10);

/// Notices the host sleeping between two passes of a wait loop.
struct SuspendWatch {
    wall: SystemTime,
    mono: Instant,
}

impl SuspendWatch {
    fn new(wall: SystemTime, mono: Instant) -> Self {
        Self { wall, mono }
    }

    /// How long the host slept since the last pass, if it did. The shorter of
    /// the two clocks' gaps, so a clock that does not count sleep (or a wall
    /// clock that was set back) reports nothing, and a gap that the monotonic
    /// clock counted is the one handed back to charge nowhere.
    fn pass(&mut self, wall: SystemTime, mono: Instant) -> Option<Duration> {
        let wall_gap = wall.duration_since(self.wall).unwrap_or_default();
        let mono_gap = mono.saturating_duration_since(self.mono);
        self.wall = wall;
        self.mono = mono;
        let slept = wall_gap.min(mono_gap).saturating_sub(ADMISSION_POLL);
        (slept >= SUSPEND_GAP).then_some(slept)
    }
}

/// Consecutive unanswered status polls that end the wait: a coordinator
/// that has stopped answering cannot tell this attempt anything.
const STATUS_FAILURES_ALLOWED: u32 = 3;

/// How long the backend waits on the plugin.
#[derive(Debug, Clone, Copy)]
pub struct Waits {
    /// A request nobody bound within this ends `native_spawn_missing`.
    pub spawn: Duration,
    /// A session whose plugin said no hello for this long ends the attempt
    /// `mod_gone`.
    pub hello_lapse: Duration,
    /// How many transcript lookups a tail makes before it gives up: the
    /// file is created a moment after the agent binds, but a directory read
    /// is not made on every poll.
    pub transcript_lookups: u32,
}

impl Waits {
    pub const DEFAULT: Self = Self {
        spawn: Duration::from_secs(120),
        hello_lapse: HELLO_FRESH,
        transcript_lookups: 20,
    };
}

/// Where the backend's run talks to the plugin, and where it can see what
/// the plugin's agents wrote.
pub struct Link {
    pub run_id: String,
    pub session_id: String,
    pub wire: Wire,
    /// Claude Code's `projects` directory, where an agent's transcript is
    /// read for its message ids; `None` when it cannot be known.
    pub projects_dir: Option<PathBuf>,
}

/// The subagent a task's last native attempt ran as.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KnownAgent {
    agent_id: String,
    model: String,
    effort: Option<EffortId>,
}

/// What this run remembers between native attempts.
#[derive(Debug, Default)]
struct Memory {
    /// The agent of each task's last native attempt, by the task's tree.
    agents: BTreeMap<PathBuf, KnownAgent>,
}

/// How an attempt reaches the session.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Route {
    Spawn,
    /// Send the prompt to the agent that ran the last attempt. `effort_note`
    /// is set when the attempt asked for another effort than the agent has.
    Continue {
        agent_id: String,
        effort_note: Option<String>,
    },
}

/// A repair continues the agent that bound for the last attempt as long as
/// the model is the same; an escalation to another model, a first attempt,
/// or an agent never learned of is a fresh spawn. Only a worker is repaired:
/// a reviewer or a planner always spawns fresh.
fn route_for(known: Option<&KnownAgent>, spec: &LaunchSpec) -> Route {
    match (spec.agent, known) {
        (AgentKind::Worker, Some(agent)) if agent.model == spec.model => Route::Continue {
            agent_id: agent.agent_id.clone(),
            effort_note: effort_note(agent, spec),
        },
        (AgentKind::Worker, Some(_) | None) | (AgentKind::Reviewer | AgentKind::Planner, _) => {
            Route::Spawn
        }
    }
}

fn effort_note(agent: &KnownAgent, spec: &LaunchSpec) -> Option<String> {
    let asked = spec.effort.as_ref()?;
    if agent.effort.as_ref() == Some(asked) {
        return None;
    }
    let kept = agent
        .effort
        .as_ref()
        .map_or("its default", EffortId::as_str);
    Some(format!(
        "the continuation keeps agent {}'s own effort ({kept}); the attempt asked for {asked}",
        agent.agent_id
    ))
}

/// Why a spawn cannot be asked for: greenlift ships no definition for the
/// attempt's (model, effort). A continuation names an agent that already
/// exists, so it needs none.
fn missing_definition(route: &Route, spec: &LaunchSpec) -> Option<String> {
    match route {
        Route::Continue { .. } => None,
        Route::Spawn => {
            let effort = spec.effort.as_ref().map(EffortId::as_str);
            if has_definition(spec.agent, &spec.model, effort) {
                return None;
            }
            Some(format!(
                "{WORKER_MISSING}: greenlift ships no native {} for model {} at effort {}; \
                 use a model alias (haiku, sonnet, opus, fable)",
                kind_word(spec.agent),
                spec.model,
                effort.unwrap_or("default")
            ))
        }
    }
}

/// The request registered with the coordinator for this attempt.
fn ask_for(route: &Route, spec: &LaunchSpec) -> NativeAsk {
    match route {
        Route::Spawn => NativeAsk::Spawn {
            subagent_type: plugin_agent_type(&agent_type(
                spec.agent,
                &spec.model,
                spec.effort.as_ref().map(EffortId::as_str),
            )),
            model: spec.model.clone(),
            prompt: spec.prompt.clone(),
            worktree: spec.work_dir.clone(),
        },
        Route::Continue { agent_id, .. } => NativeAsk::Continue {
            agent_id: agent_id.clone(),
            message: spec.prompt.clone(),
        },
    }
}

/// The protocol line that asks the plugin for what was registered.
fn request_for<'a>(run: &'a str, spec: &'a LaunchSpec, ask: &'a NativeAsk) -> Request<'a> {
    match ask {
        NativeAsk::Spawn {
            subagent_type,
            model,
            prompt,
            worktree,
        } => Request::Spawn {
            run,
            dispatch: &spec.dispatch_id,
            agent_kind: spec.agent,
            subagent_type,
            model,
            description: format!("greenlift {}", spec.dispatch_id),
            prompt,
            cwd: worktree.to_string_lossy().into_owned(),
        },
        NativeAsk::Continue { agent_id, message } => Request::Continue {
            run,
            dispatch: &spec.dispatch_id,
            agent: agent_id,
            message,
        },
    }
}

/// How the wait for a subagent ended.
#[derive(Debug)]
enum Awaited {
    Stopped(StoppedReport),
    /// Anything but a stop: the attempt has no result.
    Ended {
        ended: Ended,
        detail: String,
    },
    /// The wall time ran out and the worker was asked to stop: `stop` says
    /// whether the coordinator confirmed it, and `agent` is the one asked.
    TimedOut {
        agent: Option<String>,
        detail: String,
        stop: StopAck,
    },
    /// The session's plugin went silent while the worker ran. Nothing asked
    /// the worker to stop, so it may still be writing; `agent` is the one
    /// that bound, if any did.
    Lost {
        agent: Option<String>,
        detail: String,
    },
    /// The worker repeated one failing command with no edit between, was
    /// asked to stop, and the coordinator reported it stopped (or failed).
    Looped {
        agent: String,
        command: String,
        evidence: greenlift_policy::backend::Repeated,
        count: u32,
    },
}

/// Polls between two transcript lookups.
const POLLS_BETWEEN_LOOKUPS: u32 = 4;

/// Where a transcript is followed from.
#[derive(Clone, Copy)]
enum TranscriptStart {
    Beginning,
    /// Earlier turns of the same agent must not seed a streak.
    End,
}

/// An agent's transcript, followed as it grows and fed to a loop guard.
struct TranscriptTail {
    #[cfg(test)]
    registration: tests::Registration,
    file: File,
    offset: u64,
    threshold: u32,
    guard: LoopGuard,
}

impl TranscriptTail {
    /// Follows `path` from its start, or from its current end when earlier
    /// turns of the same agent must not seed a streak. `None` when the
    /// file cannot be opened or the threshold is not a valid one.
    fn open(
        path: &Path,
        threshold: u32,
        start: TranscriptStart,
        #[cfg(test)] offsets: &tests::FollowedOffsets,
    ) -> Option<Self> {
        let guard = LoopGuard::new(threshold).ok()?;
        let file = File::open(path).ok()?;
        let offset = match start {
            TranscriptStart::End => file.metadata().ok()?.len(),
            TranscriptStart::Beginning => 0,
        };
        let tail = Self {
            #[cfg(test)]
            registration: tests::Registration::new(path, offsets),
            file,
            offset,
            threshold,
            guard,
        };
        #[cfg(test)]
        tail.registration.publish(tail.offset);
        Some(tail)
    }

    /// Reads what was appended since the last call, whole lines only, and
    /// returns the loop it shows, if any. An unreadable file shows nothing.
    fn poll(&mut self) -> Option<LoopFired> {
        let len = self.file.metadata().ok()?.len();
        if len < self.offset {
            // The file was rewritten: what was counted no longer stands.
            self.offset = 0;
            self.guard = LoopGuard::new(self.threshold).ok()?;
        }
        if len == self.offset {
            return None;
        }
        self.file.seek(SeekFrom::Start(self.offset)).ok()?;
        let mut appended = Vec::new();
        (&mut self.file)
            .take(len - self.offset)
            .read_to_end(&mut appended)
            .ok()?;
        let complete = appended.iter().rposition(|byte| *byte == b'\n')? + 1;
        self.offset += complete as u64;
        #[cfg(test)]
        self.registration.publish(self.offset);
        let text = String::from_utf8_lossy(&appended[..complete]);
        self.guard.observe(parse_tool_events(&text))
    }
}

/// How a request to stop a worker ended.
#[derive(Debug)]
enum StopAck {
    /// The coordinator reported the dispatch stopped or failed.
    Confirmed,
    /// The run was cancelled during the wait.
    Cancelled,
    /// Neither happened before the deadline; carries the status polls that
    /// failed meanwhile.
    Unconfirmed(PollErrors),
}

/// The status polls that failed while a stop was awaited.
#[derive(Debug, Default)]
struct PollErrors {
    count: u32,
    last: Option<String>,
}

/// Where the transcript of an agent is looked for while the wait goes on.
enum TailState {
    /// Not found yet; `lookups` made so far.
    Searching {
        lookups: u32,
    },
    Following(TranscriptTail),
    /// Never found, or the guard is off: no detection, no error.
    Absent,
}

impl TailState {
    /// One look at the transcript for the loop guard. Looks the file up
    /// every few polls, a bounded number of times, then follows it.
    fn watch(
        &mut self,
        backend: &NativeBackend<'_>,
        agent_id: &str,
        threshold: u32,
        start: TranscriptStart,
        polls: u32,
        attempt: u32,
    ) -> Option<LoopFired> {
        if let Self::Searching { lookups } = self {
            if *lookups > 0 && !polls.is_multiple_of(POLLS_BETWEEN_LOOKUPS) {
                return None;
            }
            *lookups += 1;
            let found = backend.transcript_path(agent_id).and_then(|path| {
                TranscriptTail::open(
                    &path,
                    threshold,
                    start,
                    #[cfg(test)]
                    &backend.followed_offsets,
                )
            });
            *self = match found {
                Some(following) => Self::Following(following),
                None if *lookups >= backend.waits.transcript_lookups => {
                    backend.say_guard_off(&format!(
                        "greenlift: loop guard off for attempt {attempt}: transcript not found"
                    ));
                    Self::Absent
                }
                None => return None,
            };
        }
        match self {
            Self::Following(following) => following.poll(),
            Self::Searching { .. } | Self::Absent => None,
        }
    }
}

/// What a dispatch's reported usage adds up to.
#[derive(Debug, PartialEq)]
struct Booked {
    usage: UsageReport,
    effective_model: Option<String>,
    /// Why records could not be priced, one line per model and reason,
    /// in order: what the runner's backstop names.
    unpriced: Vec<String>,
}

/// Usage of the records given: tokens summed, cost estimated from the
/// machine's price table, the effective model that of the last executor
/// record (an advisor call runs on its own model and never counts as the
/// model the worker ran). No record, no table or
/// a model without a price leaves the figure unknown, never zero.
fn usage_of(records: &[UsageRecord], prices: Option<&PriceTable>) -> Booked {
    if records.is_empty() {
        return Booked {
            usage: UsageReport::unknown(),
            effective_model: None,
            unpriced: Vec::new(),
        };
    }
    let mut unpriced: Vec<String> = Vec::new();
    for record in records {
        let reason = match prices {
            Some(table) => unpriced_reason(record, table),
            None => Some(format!(
                "{}: this machine has no [pricing] table",
                record.model
            )),
        };
        if let Some(reason) = reason {
            if !unpriced.contains(&reason) {
                unpriced.push(reason);
            }
        }
    }
    let sum = |of: fn(&UsageRecord) -> u64| {
        let total: u64 = records.iter().map(of).sum();
        Some(i64::try_from(total).unwrap_or(i64::MAX))
    };
    let cost = prices
        .and_then(|table| {
            records
                .iter()
                .map(|record| price(record, table).cost)
                .try_fold(MicroUsd::ZERO, |total, cost| {
                    cost.map(|cost| total.saturating_add(cost))
                })
        })
        .map_or(Cost::Unknown, |micros| Cost::Estimated { micros });
    Booked {
        usage: UsageReport {
            input_tokens: sum(|record| record.input_tokens),
            output_tokens: sum(|record| record.output_tokens),
            cache_read_tokens: sum(|record| record.cache_read_input_tokens),
            cache_write_tokens: sum(|record| {
                record.cache_writes.ephemeral_5m_input_tokens
                    + record.cache_writes.ephemeral_1h_input_tokens
            }),
            cost,
        },
        effective_model: records
            .iter()
            .rfind(|record| record.source == UsageSource::Executor)
            .map(|record| record.model.clone()),
        unpriced,
    }
}

/// What the plugin reported for a dispatch, priced as a transcript's
/// records are. A report without usage, or without the model that ran,
/// leaves the figure unknown, never zero.
fn usage_of_report(usage: Option<&AgentUsage>, prices: Option<&PriceTable>) -> Booked {
    let Some(usage) = usage else {
        return usage_of(&[], prices);
    };
    let Some(model) = usage.model.clone() else {
        return Booked {
            usage: UsageReport::unknown(),
            effective_model: None,
            unpriced: vec!["the agent reported no model".to_string()],
        };
    };
    // A model with no token field at all reported nothing to price: the
    // figure is unknown, not the zero the defaults below would make it.
    if [
        usage.input_tokens,
        usage.output_tokens,
        usage.cache_read_input_tokens,
        usage.cache_creation_input_tokens,
    ]
    .iter()
    .all(Option::is_none)
    {
        return Booked {
            usage: UsageReport::unknown(),
            effective_model: Some(model),
            unpriced: vec!["the agent reported no token counts".to_string()],
        };
    }
    // The plugin sums one cache-write figure over the turns, without the
    // tier it was written at: priced at the 5-minute rate, the default.
    let record = UsageRecord {
        message_id: String::new(),
        source: UsageSource::Executor,
        model,
        speed: Speed::Standard,
        input_tokens: usage.input_tokens.unwrap_or(0),
        output_tokens: usage.output_tokens.unwrap_or(0),
        cache_read_input_tokens: usage.cache_read_input_tokens.unwrap_or(0),
        cache_writes: CacheWrites {
            ephemeral_5m_input_tokens: usage.cache_creation_input_tokens.unwrap_or(0),
            ephemeral_1h_input_tokens: 0,
        },
        timestamp: String::new(),
    };
    let clean = sanitized_model(&record.model);
    let mut booked = usage_of(std::slice::from_ref(&record), prices);
    // The reason names the model the plugin sent, and that is text from
    // outside: it is shown cleaned, and `effective_model` stays as sent.
    if !record.model.is_empty() {
        for reason in &mut booked.unpriced {
            *reason = reason.replace(&record.model, &clean);
        }
    }
    booked
}

/// The longest model name a cost event shows.
const MODEL_NAME_SHOWN: usize = 40;

/// A model name as the plugin sent it, made safe to show: escape sequences
/// and control characters dropped, at most [`MODEL_NAME_SHOWN`] characters.
pub fn sanitized_model(model: &str) -> String {
    let mut shown = String::new();
    let mut chars = model.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.next() {
                // CSI: parameters up to a final byte in `@`..`~`.
                Some('[') => {
                    for next in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&next) {
                            break;
                        }
                    }
                }
                // OSC: up to BEL or the string terminator `ESC \`.
                Some(']') => {
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            }
        } else if !c.is_control() {
            shown.push(c);
        }
    }
    shown.chars().take(MODEL_NAME_SHOWN).collect()
}

/// What the plugin sends after each turn of a dispatch's agent: the
/// cumulative usage so far, and the transcript messages it is made of.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct TurnReport {
    #[serde(rename = "agent")]
    pub agent_id: String,
    #[serde(default)]
    pub turns: Option<u64>,
    #[serde(default)]
    pub usage: Option<AgentUsage>,
    #[serde(default)]
    pub message_ids: Vec<String>,
}

/// What booking a turn's cumulative usage came to.
#[derive(Debug, PartialEq)]
pub enum TurnBooked {
    /// The dispatch is not on the ledger.
    NoSuchDispatch,
    /// Nothing was new: a lower or equal cumulative, or a retry.
    Nothing,
    /// The delta was booked; `unpriced` names why it could not be priced.
    Booked {
        run_id: greenlift_core::ids::RunId,
        cost: Option<i64>,
        completeness: greenlift_core::money::CostCompleteness,
        unpriced_reason: Option<String>,
    },
}

/// Books a dispatch's cumulative usage as the delta over what the ledger
/// already holds for it, in one transaction: the same booking `stopped`
/// ends with, so the two never count a token twice.
pub fn book_turn_usage(
    ledger: &greenlift_ledger::Ledger,
    dispatch: &str,
    report: &TurnReport,
    prices: Option<&PriceTable>,
) -> Result<TurnBooked, greenlift_ledger::LedgerError> {
    let Some(context) = ledger.dispatch_booking(dispatch)? else {
        return Ok(TurnBooked::NoSuchDispatch);
    };
    let booked = usage_of_report(report.usage.as_ref(), prices);
    let usage = &booked.usage;
    let event = greenlift_ledger::UsageEvent {
        event_id: dispatch.to_string(),
        run_id: context.run_id.clone(),
        attempt_id: context.attempt_id,
        parent_event_id: None,
        model: booked.effective_model.clone(),
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        cache_read_tokens: usage.cache_read_tokens,
        cache_write_tokens: usage.cache_write_tokens,
        cost: usage.cost.micros(),
        cost_kind: greenlift_core::money::CostKind::EstimatedApiEquivalent,
        completeness: usage.cost.completeness(),
        inclusive: usage.cost.inclusive(),
        at: ledger.now(),
        phase: context.phase,
        duration_ms: None,
        requested_model: context.requested_model,
        requested_effort: context.requested_effort,
        harness: context.harness,
    };
    Ok(
        match ledger.record_usage_delta(
            &event,
            &report.message_ids,
            greenlift_ledger::Booking::Turn,
        )? {
            None => TurnBooked::Nothing,
            Some(delta) => TurnBooked::Booked {
                run_id: context.run_id,
                cost: delta.cost.map(MicroUsd::to_micros),
                completeness: delta.completeness,
                unpriced_reason: (!booked.unpriced.is_empty()).then(|| booked.unpriced.join("; ")),
            },
        },
    )
}

/// Why advisor calls could not be booked at all, as opposed to booked with
/// an unknown price.
#[derive(Debug)]
pub enum AdvisorBookingError {
    NoSuchDispatch(String),
    Ledger(greenlift_ledger::LedgerError),
}

impl From<greenlift_ledger::LedgerError> for AdvisorBookingError {
    fn from(e: greenlift_ledger::LedgerError) -> Self {
        Self::Ledger(e)
    }
}

impl std::fmt::Display for AdvisorBookingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSuchDispatch(dispatch) => write!(f, "no such dispatch {dispatch}"),
            Self::Ledger(e) => write!(f, "{e}"),
        }
    }
}

/// Books advisor calls (records of source [`UsageSource::Advisor`]) as
/// usage of a dispatch, each at its own model's rate and under its own key,
/// `advisor:<message id>#advisor<n>`: a call already booked, by an earlier
/// report or an earlier dispatch of the same continued agent, books nothing.
/// The rows carry no requested model, so no alias ever resolves to the
/// advisor's model, and they are kept out of the dispatch's own rows. A call
/// that cannot be priced is booked with an unknown cost and named in the
/// returned pricing notes; a call that cannot be booked at all is the error.
pub fn book_advisor_usage(
    ledger: &greenlift_ledger::Ledger,
    dispatch: &str,
    advisors: &[UsageRecord],
    prices: Option<&PriceTable>,
) -> Result<Vec<String>, AdvisorBookingError> {
    let Some(context) = ledger.dispatch_booking(dispatch)? else {
        return Err(AdvisorBookingError::NoSuchDispatch(dispatch.to_string()));
    };
    let mut notes: Vec<String> = Vec::new();
    for record in advisors
        .iter()
        .filter(|record| record.source == UsageSource::Advisor)
    {
        let priced = usage_of(std::slice::from_ref(record), prices);
        let usage = &priced.usage;
        let (cost, reasons) = if record.model.is_empty() {
            (
                Cost::Unknown,
                vec!["an advisor call reported no model or malformed token counts".to_string()],
            )
        } else {
            (usage.cost, priced.unpriced)
        };
        let event = greenlift_ledger::UsageEvent {
            event_id: format!(
                "{}{}",
                greenlift_ledger::ADVISOR_EVENT_PREFIX,
                record.message_id
            ),
            run_id: context.run_id.clone(),
            attempt_id: context.attempt_id,
            parent_event_id: None,
            model: Some(record.model.clone()).filter(|model| !model.is_empty()),
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_read_tokens: usage.cache_read_tokens,
            cache_write_tokens: usage.cache_write_tokens,
            cost: cost.micros(),
            cost_kind: greenlift_core::money::CostKind::EstimatedApiEquivalent,
            completeness: cost.completeness(),
            inclusive: cost.inclusive(),
            at: ledger.now(),
            phase: context.phase,
            duration_ms: None,
            requested_model: None,
            requested_effort: None,
            harness: context.harness.clone(),
        };
        if ledger.record_advisor_usage(&event, dispatch)? {
            for reason in reasons {
                if !notes.contains(&reason) {
                    notes.push(reason);
                }
            }
        }
    }
    Ok(notes)
}

/// A launch that did not reach a result.
fn ended_result(spec: &LaunchSpec, ended: Ended, detail: String) -> LaunchResult {
    LaunchResult {
        dispatch_id: spec.dispatch_id.clone(),
        ended,
        stdout: String::new(),
        stderr: String::new(),
        result_text: None,
        session_id: None,
        effective_model: None,
        usage: UsageReport::unknown(),
        worker_claims_blockage: false,
        failure_detail: Some(detail),
        booked_message_ids: Vec::new(),
        unpriced: Vec::new(),
        lost_worker: None,
        looped: None,
        timed_out_stop: None,
    }
}

/// Launches every dispatch as a native subagent of the parent session. The
/// harness it was given is only probed, for its identity and capabilities.
pub struct NativeBackend<'a> {
    harness: &'a dyn Harness,
    gate: &'a (dyn Gate + Sync),
    link: Link,
    waits: Waits,
    prices: Option<PriceTable>,
    memory: Mutex<Memory>,
    /// The ledger the advisor calls found in an agent's transcript are
    /// booked into; `None` books none.
    advisor_ledger: Option<PathBuf>,
    /// The shadow lines this backend said, for the tests to read.
    #[cfg(test)]
    pub(crate) shadow_lines: std::sync::Arc<Mutex<Vec<String>>>,
    /// The `loop guard off` lines this backend said, for the tests to read.
    #[cfg(test)]
    pub(crate) guard_off_lines: std::sync::Arc<Mutex<Vec<String>>>,
    /// The offset each open tail has read to, by transcript path, for a
    /// scripted plugin to synchronise on without sleeping.
    #[cfg(test)]
    pub(crate) followed_offsets: tests::FollowedOffsets,
}

impl<'a> NativeBackend<'a> {
    pub fn new(
        harness: &'a dyn Harness,
        gate: &'a (dyn Gate + Sync),
        link: Link,
        waits: Waits,
        prices: Option<PriceTable>,
    ) -> Self {
        Self {
            harness,
            gate,
            link,
            waits,
            prices,
            memory: Mutex::new(Memory::default()),
            advisor_ledger: None,
            #[cfg(test)]
            shadow_lines: std::sync::Arc::new(Mutex::new(Vec::new())),
            #[cfg(test)]
            guard_off_lines: std::sync::Arc::new(Mutex::new(Vec::new())),
            #[cfg(test)]
            followed_offsets: tests::FollowedOffsets::default(),
        }
    }

    /// Books the advisor calls found in each stopped agent's transcript
    /// into the ledger at `path`.
    pub fn with_advisor_ledger(mut self, path: PathBuf) -> Self {
        self.advisor_ledger = Some(path);
        self
    }

    /// Write one request line, so the plugin sees it now.
    fn publish(&self, request: &Request<'_>) -> Result<(), BackendError> {
        self.link
            .wire
            .send(request)
            .map_err(|e| BackendError::Launch(format!("the native request was not written: {e}")))
    }

    fn memory(&self) -> std::sync::MutexGuard<'_, Memory> {
        // A poisoned lock only means another attempt panicked: what it
        // remembered is still the best account there is.
        self.memory
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Wait until the registered request has run to its stop, or cannot.
    fn await_stop(&self, spec: &LaunchSpec, route: &Route) -> Awaited {
        let mut started = Instant::now();
        let mut watch = SuspendWatch::new(SystemTime::now(), started);
        // After the host wakes, the plugin gets a fresh hello window before
        // its silence counts: its heartbeat timer was asleep with everything
        // else, and has not had a chance to fire yet.
        let mut woke_until: Option<Instant> = None;
        let mut failures = 0u32;
        // The agent the last poll found the dispatch bound to: once the run
        // is cancelled the coordinator settles the dispatch, and its record
        // no longer names the agent. A continue names its agent from the
        // start, so a stop before the first `Bound` poll still names it and
        // drops it from what may be continued.
        let mut running: Option<String> = match route {
            Route::Continue { agent_id, .. } => Some(agent_id.clone()),
            Route::Spawn => None,
        };
        let start = match route {
            Route::Continue { .. } => TranscriptStart::End,
            Route::Spawn => TranscriptStart::Beginning,
        };
        let is_worker = matches!(spec.agent, greenlift_core::protocol::AgentKind::Worker);
        let attempt = spec.attempt;
        // With the key unset a worker's transcript is still followed, with the
        // default threshold, only to record what the guard would have stopped.
        let (watched_threshold, stops) = match spec.loop_guard {
            LoopGuardMode::Shadow if is_worker => (Some(DEFAULT_LOOP_THRESHOLD), false),
            LoopGuardMode::Shadow | LoopGuardMode::Off => (None, false),
            LoopGuardMode::Stop(threshold) => (Some(threshold), true),
        };
        let mut tail = if watched_threshold.is_some() {
            TailState::Searching { lookups: 0 }
        } else {
            TailState::Absent
        };
        let mut shadowed: Vec<(String, Evidence)> = Vec::new();
        let mut polls = 0u32;
        loop {
            polls = polls.wrapping_add(1);
            let now = Instant::now();
            if let Some(slept) = watch.pass(SystemTime::now(), now) {
                // Time the machine spent asleep is not time the attempt used.
                started += slept;
                woke_until = Some(now + self.waits.hello_lapse);
            }
            if let Some(cancelled) = self.cancelled(spec, running.as_deref()) {
                return cancelled;
            }
            if started.elapsed() >= spec.wall_timeout {
                // The attempt is over; an agent left running would go on
                // editing its worktree and spending what nothing books.
                let detail = "the native worker did not stop within the attempt's wall time";
                let Some(agent) = running.clone() else {
                    self.stop_agent(spec, None);
                    return Awaited::TimedOut {
                        agent: None,
                        detail: detail.into(),
                        stop: StopAck::Unconfirmed(PollErrors::default()),
                    };
                };
                // The attempt's own time is spent: the stop gets the spawn
                // wait as its own grace.
                let stop = self.stop_and_confirm(spec, &agent, Instant::now() + self.waits.spawn);
                if matches!(stop, StopAck::Cancelled) {
                    if let Some(cancelled) = self.cancelled(spec, Some(&agent)) {
                        return cancelled;
                    }
                }
                return Awaited::TimedOut {
                    agent: Some(agent),
                    detail: detail.into(),
                    stop,
                };
            }
            match self.poll(spec) {
                Err(e) => {
                    failures += 1;
                    if failures >= STATUS_FAILURES_ALLOWED {
                        self.stop_agent(spec, running.as_deref());
                        return Awaited::Ended {
                            ended: Ended::Exited(1),
                            detail: format!(
                                "the coordinator did not answer {STATUS_FAILURES_ALLOWED} status \
                                 polls in a row ({e})"
                            ),
                        };
                    }
                }
                Ok((progress, hello_age)) => {
                    failures = 0;
                    // A cancellation settles the dispatch, and can land
                    // between the check above and this poll: a record gone
                    // while the run is cancelled is that cancellation, not
                    // a lost dispatch.
                    if matches!(progress, NativeProgress::Finished | NativeProgress::Unknown) {
                        if let Some(cancelled) = self.cancelled(spec, running.as_deref()) {
                            return cancelled;
                        }
                    }
                    if let NativeProgress::Known {
                        state: NativeState::Bound { agent_id },
                    } = &progress
                    {
                        running = Some(agent_id.clone());
                    }
                    if let Some(awaited) = self.settled(spec, route, &progress, started) {
                        return awaited;
                    }
                    let alive = hello_age.is_some_and(|age| age < self.waits.hello_lapse)
                        || woke_until.is_some_and(|until| Instant::now() < until);
                    if !alive {
                        // The plugin may still read the wire while its own
                        // calls fail (relais#408: a removed session cwd), and
                        // the worker would go on editing the worktree.
                        self.stop_agent(spec, running.as_deref());
                        return Awaited::Lost {
                            agent: running.clone(),
                            detail: format!(
                                "{MOD_GONE}: the greenlift plugin of session {} said no hello for \
                                 {}s while dispatch {} ran",
                                self.link.session_id,
                                self.waits.hello_lapse.as_secs(),
                                spec.dispatch_id
                            ),
                        };
                    }
                    if let (Some(threshold), Some(agent)) = (watched_threshold, running.as_deref())
                    {
                        if let Some(fired) =
                            tail.watch(self, agent, threshold, start, polls, attempt)
                        {
                            if !stops {
                                let key = (fired.command.clone(), fired.evidence.clone());
                                if !shadowed.contains(&key) {
                                    shadowed.push(key);
                                    let shown_command = shown(&redacted_one_line(&fired.command));
                                    let line = match fired.evidence {
                                        Evidence::ErrorLine(_) => format!(
                                            "greenlift: shadow: would stop attempt {attempt}: {shown_command} x{}",
                                            fired.count
                                        ),
                                        Evidence::OutputHash(_) => format!(
                                            "greenlift: shadow: would stop attempt {attempt}: {}",
                                            same_output_phrase(&shown_command, fired.count)
                                        ),
                                    };
                                    self.say_shadow(&line);
                                }
                            } else {
                                let agent = agent.to_string();
                                let attempt_end = started + spec.wall_timeout;
                                let repeated = match fired.evidence {
                                    Evidence::ErrorLine(_) => "a failing command",
                                    Evidence::OutputHash(_) => "a command with the same output",
                                };
                                let polls_failed =
                                    match self.stop_and_confirm(spec, &agent, attempt_end) {
                                        StopAck::Confirmed => {
                                            let evidence = match fired.evidence {
                                                Evidence::ErrorLine(line) => {
                                                    greenlift_policy::backend::Repeated::ErrorLine(
                                                        line,
                                                    )
                                                }
                                                Evidence::OutputHash(_) => {
                                                    greenlift_policy::backend::Repeated::SameOutput
                                                }
                                            };
                                            return Awaited::Looped {
                                                agent,
                                                command: fired.command,
                                                evidence,
                                                count: fired.count,
                                            };
                                        }
                                        StopAck::Cancelled => {
                                            if let Some(cancelled) =
                                                self.cancelled(spec, Some(&agent))
                                            {
                                                return cancelled;
                                            }
                                            PollErrors::default()
                                        }
                                        StopAck::Unconfirmed(errors) => errors,
                                    };
                                let polls_said = match &polls_failed.last {
                                    Some(last) => format!(
                                        "; {} status polls failed during the wait, the last: {last}",
                                        polls_failed.count
                                    ),
                                    None => String::new(),
                                };
                                return Awaited::Lost {
                                    agent: Some(agent),
                                    detail: format!(
                                        "{STOP_UNACKNOWLEDGED}: the worker of dispatch {} repeated \
                                         {repeated} and did not stop within {}s of the request \
                                         or the attempt's wall time{polls_said}",
                                        spec.dispatch_id,
                                        self.waits.spawn.as_secs()
                                    ),
                                };
                            }
                        }
                    }
                }
            }
            std::thread::sleep(ADMISSION_POLL);
        }
    }

    /// Says on stderr (the run's events) that the guard gave up on an attempt.
    fn say_guard_off(&self, line: &str) {
        eprintln!("{line}");
        #[cfg(test)]
        self.guard_off_lines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(line.to_string());
    }

    /// Says on stderr (the run's events) what the guard would have stopped.
    fn say_shadow(&self, line: &str) {
        eprintln!("{line}");
        #[cfg(test)]
        self.shadow_lines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(line.to_string());
    }

    /// The attempt's end when its run has been cancelled: the plugin is asked
    /// to stop the agent, named when greenlift knows it, else by the dispatch.
    /// `None` while the run goes on.
    fn cancelled(&self, spec: &LaunchSpec, running: Option<&str>) -> Option<Awaited> {
        let is_cancelled = spec
            .cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst));
        if !is_cancelled {
            return None;
        }
        self.stop_agent(spec, running);
        Some(Awaited::Ended {
            ended: Ended::Cancelled,
            detail: "the dispatch was cancelled while the native worker ran".into(),
        })
    }

    /// What the coordinator knows now: the dispatch's record, and how long
    /// ago the session's plugin last said hello.
    fn poll(&self, spec: &LaunchSpec) -> Result<(NativeProgress, Option<Duration>), GateError> {
        let progress = self.gate.native_status(&spec.dispatch_id)?;
        let hello_age = self.gate.native_hello_age(&self.link.session_id)?;
        Ok((progress, hello_age))
    }

    /// Ask the plugin to stop the agent of an attempt that is over
    /// (cancelled, timed out, or no longer followed). With no agent bound,
    /// the stop names the dispatch alone and the plugin finds the agent.
    fn stop_agent(&self, spec: &LaunchSpec, agent: Option<&str>) {
        // A stopped agent is never continued: its late, empty last turn
        // would land on the repair and read as that repair's end.
        if let Some(agent) = agent {
            self.memory()
                .agents
                .retain(|_, known| known.agent_id != agent);
        }
        let stop = Request::Stop {
            run: &self.link.run_id,
            dispatch: &spec.dispatch_id,
            agent,
        };
        // The attempt ends either way; a stop nobody received is said, on
        // stderr (the run's events), so the person can stop the agent.
        if let Err(e) = self.publish(&stop) {
            eprintln!(
                "greenlift: could not ask the plugin to stop agent {} of dispatch {}: {e}",
                agent.unwrap_or("(not bound)"),
                spec.dispatch_id
            );
        }
    }

    /// What one status says about the wait, `None` while it goes on.
    fn settled(
        &self,
        spec: &LaunchSpec,
        route: &Route,
        progress: &NativeProgress,
        started: Instant,
    ) -> Option<Awaited> {
        match progress {
            NativeProgress::Known { state } => match state {
                NativeState::Stopped {
                    agent_id,
                    status,
                    usage,
                    answer,
                } => Some(Awaited::Stopped(StoppedReport {
                    agent_id: agent_id.clone(),
                    status: *status,
                    usage: usage.clone(),
                    answer: answer.clone(),
                })),
                NativeState::Failed { reason } => Some(Awaited::Ended {
                    ended: Ended::Exited(1),
                    detail: reason.clone(),
                }),
                NativeState::Requested { .. } if started.elapsed() >= self.waits.spawn => {
                    let nobody = match route {
                        Route::Spawn => "no session spawned it",
                        Route::Continue { .. } => "no session sent the continuation",
                    };
                    Some(Awaited::Ended {
                        ended: Ended::Exited(1),
                        detail: format!(
                            "{SPAWN_MISSING}: {nobody} within {}s of the request for dispatch {}",
                            self.waits.spawn.as_secs(),
                            spec.dispatch_id
                        ),
                    })
                }
                NativeState::Requested { .. }
                | NativeState::Claimed
                | NativeState::TreeGiven { .. }
                | NativeState::Bound { .. } => None,
            },
            NativeProgress::Finished | NativeProgress::Unknown => Some(Awaited::Ended {
                ended: Ended::Exited(1),
                detail: format!(
                    "the coordinator lost native dispatch {}: it holds no record of it",
                    spec.dispatch_id
                ),
            }),
        }
    }

    /// The content of an agent's transcript, found at
    /// `<projects>/*/<session>/subagents/agent-<agent>.jsonl`. `None` when
    /// the file is missing or unreadable: an unreadable directory is the
    /// same fact as a missing file.
    fn read_transcript(&self, agent_id: &str) -> Option<String> {
        let projects = self.link.projects_dir.as_ref()?;
        let slugs = std::fs::read_dir(projects).ok()?;
        let file = format!("agent-{agent_id}.jsonl");
        slugs.flatten().find_map(|slug| {
            let path = slug
                .path()
                .join(&self.link.session_id)
                .join("subagents")
                .join(&file);
            std::fs::read_to_string(path).ok()
        })
    }

    /// The path of an agent's transcript, found as `read_transcript` finds
    /// it. `None` while the file does not exist.
    fn transcript_path(&self, agent_id: &str) -> Option<PathBuf> {
        let projects = self.link.projects_dir.as_ref()?;
        let slugs = std::fs::read_dir(projects).ok()?;
        let file = format!("agent-{agent_id}.jsonl");
        slugs.flatten().find_map(|slug| {
            let path = slug
                .path()
                .join(&self.link.session_id)
                .join("subagents")
                .join(&file);
            path.is_file().then_some(path)
        })
    }

    /// Asks the agent to stop and waits until the coordinator reports the
    /// dispatch stopped or failed, for at most the spawn wait and never past
    /// `attempt_end`, the end of the attempt's wall time.
    fn stop_and_confirm(&self, spec: &LaunchSpec, agent: &str, attempt_end: Instant) -> StopAck {
        self.stop_agent(spec, Some(agent));
        let deadline = (Instant::now() + self.waits.spawn).min(attempt_end);
        let mut errors = PollErrors::default();
        loop {
            match self.gate.native_status(&spec.dispatch_id) {
                Ok(NativeProgress::Known {
                    state: NativeState::Stopped { .. } | NativeState::Failed { .. },
                }) => return StopAck::Confirmed,
                Ok(_) => {}
                Err(e) => {
                    errors.count += 1;
                    errors.last = Some(e.to_string());
                }
            }
            let is_cancelled = spec
                .cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::SeqCst));
            if is_cancelled {
                return StopAck::Cancelled;
            }
            if Instant::now() >= deadline {
                return StopAck::Unconfirmed(errors);
            }
            std::thread::sleep(ADMISSION_POLL);
        }
    }

    /// The result of a worker stopped for repeating a failing command: its
    /// usage is read from the transcript, since the stop sent no report.
    fn looped_result(
        &self,
        spec: &LaunchSpec,
        looped: greenlift_policy::backend::LoopedWorker,
        booking_from: u64,
    ) -> LaunchResult {
        let agent = looped.agent.clone();
        let records: Vec<UsageRecord> = self
            .read_transcript_from(&agent, booking_from)
            .map(|content| parse_transcript(&content))
            .unwrap_or_default();
        let executor: Vec<UsageRecord> = records
            .iter()
            .filter(|record| record.source != UsageSource::Advisor)
            .cloned()
            .collect();
        let mut booked = usage_of(&executor, self.prices.as_ref());
        let advisor_failure = match self.book_advisors(&spec.dispatch_id, &agent) {
            Ok(unpriced) => {
                booked.unpriced.extend(unpriced);
                None
            }
            Err(e) => Some(format!(
                "the advisor usage of agent {agent} could not be booked: {e}"
            )),
        };
        let mut looped_launch = ended_result(
            spec,
            Ended::Exited(1),
            format!("the native agent {agent} was stopped for repeating one failing command"),
        );
        looped_launch.stderr = advisor_failure.unwrap_or_default();
        looped_launch.effective_model = booked.effective_model;
        looped_launch.usage = booked.usage;
        looped_launch.unpriced = booked.unpriced;
        looped_launch.booked_message_ids = records
            .into_iter()
            .map(|record| record.message_id)
            .collect();
        looped_launch.session_id = Some(agent);
        looped_launch.looped = Some(looped);
        looped_launch
    }

    /// The transcript's length in bytes now: 0 when there is none.
    fn transcript_len(&self, agent_id: &str) -> u64 {
        self.transcript_path(agent_id)
            .and_then(|path| std::fs::metadata(path).ok())
            .map_or(0, |meta| meta.len())
    }

    /// The transcript from byte `from` on. `None` when it is missing or
    /// shorter than `from` (it was rewritten), which books nothing.
    fn read_transcript_from(&self, agent_id: &str, from: u64) -> Option<String> {
        let bytes = std::fs::read(self.transcript_path(agent_id)?).ok()?;
        let tail = bytes.get(usize::try_from(from).ok()?..)?;
        Some(String::from_utf8_lossy(tail).into_owned())
    }

    /// The message ids of an agent's transcript. They are read for nothing
    /// else: an older greenlift's usage import skips what is recorded here, so
    /// the agent's usage is not booked twice after a revert. Empty when the
    /// file is missing or holds no message, which the run says as
    /// `rollback_ids_missing`.
    fn rollback_ids(&self, agent_id: &str) -> Vec<String> {
        self.read_transcript(agent_id)
            .map(|content| {
                parse_transcript(&content)
                    .into_iter()
                    .map(|record| record.message_id)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Books the advisor calls of an agent's transcript for a dispatch,
    /// each once however often the agent stops or is continued, and returns
    /// the pricing notes of what was booked with an unknown cost. A missing
    /// transcript has no advisor calls to book.
    fn book_advisors(
        &self,
        dispatch: &str,
        agent_id: &str,
    ) -> Result<Vec<String>, AdvisorBookingError> {
        let Some(path) = &self.advisor_ledger else {
            return Ok(Vec::new());
        };
        let Some(content) = self.read_transcript(agent_id) else {
            return Ok(Vec::new());
        };
        let advisors: Vec<UsageRecord> = parse_transcript(&content)
            .into_iter()
            .filter(|record| record.source == UsageSource::Advisor)
            .collect();
        if advisors.is_empty() {
            return Ok(Vec::new());
        }
        let ledger = greenlift_ledger::Ledger::open(path)?;
        book_advisor_usage(&ledger, dispatch, &advisors, self.prices.as_ref())
    }

    /// The result of a subagent that stopped: its answer and what it
    /// reported spending.
    fn stopped_result(
        &self,
        spec: &LaunchSpec,
        report: StoppedReport,
        mut notes: Vec<String>,
    ) -> LaunchResult {
        let StoppedReport {
            agent_id,
            status,
            usage,
            answer,
        } = report;
        let mut booked = usage_of_report(usage.as_ref(), self.prices.as_ref());
        let advisor_failure = match self.book_advisors(&spec.dispatch_id, &agent_id) {
            Ok(unpriced) => {
                booked.unpriced.extend(unpriced);
                None
            }
            Err(e) => Some(format!(
                "the advisor usage of agent {agent_id} could not be booked: {e}"
            )),
        };
        let failure = match status {
            AgentStatus::Completed => None,
            AgentStatus::Failed => Some("failed"),
            AgentStatus::Killed => Some("killed"),
        }
        .map(|how| format!("the native agent {agent_id} {how}"));
        if failure.is_none() && spec.agent == AgentKind::Worker {
            // A continuation runs at the effort its agent was spawned with,
            // whatever this attempt asked for, so the agent already on
            // record keeps its effort; only a fresh spawn records the
            // effort it was asked to run at. An agent that failed is not
            // continued: the next attempt spawns afresh.
            let mut memory = self.memory();
            let effort = match memory.agents.get(&spec.work_dir) {
                Some(known) if known.agent_id == agent_id => known.effort.clone(),
                Some(_) | None => spec.effort.clone(),
            };
            memory.agents.insert(
                spec.work_dir.clone(),
                KnownAgent {
                    agent_id: agent_id.clone(),
                    model: spec.model.clone(),
                    effort,
                },
            );
        }
        let result_text = answer.filter(|_| failure.is_none());
        if failure.is_some() {
            notes.clear();
        }
        notes.extend(advisor_failure);
        LaunchResult {
            dispatch_id: spec.dispatch_id.clone(),
            ended: Ended::Exited(i32::from(failure.is_some())),
            stdout: String::new(),
            stderr: notes.join("\n"),
            worker_claims_blockage: result_text.as_deref().is_some_and(claims_blockage),
            result_text,
            effective_model: booked.effective_model,
            usage: booked.usage,
            failure_detail: failure,
            booked_message_ids: self.rollback_ids(&agent_id),
            session_id: Some(agent_id),
            unpriced: booked.unpriced,
            lost_worker: None,
            looped: None,
            timed_out_stop: None,
        }
    }

    fn launch_native(&self, spec: &LaunchSpec) -> Result<LaunchResult, BackendError> {
        let known = self.memory().agents.get(&spec.work_dir).cloned();
        let route = route_for(known.as_ref(), spec);
        if let Some(refusal) = missing_definition(&route, spec) {
            return Ok(ended_result(spec, Ended::Exited(1), refusal));
        }
        let ask = ask_for(&route, spec);
        // What a continued agent's transcript already held belongs to its
        // earlier attempts, whose usage is booked.
        let booking_from = match &route {
            Route::Continue { agent_id, .. } => self.transcript_len(agent_id),
            Route::Spawn => 0,
        };
        match self
            .gate
            .register_native(&self.link.session_id, &spec.dispatch_id, &ask)
        {
            Ok(RegisterOutcome::Registered) => {}
            Ok(refusal) => {
                return Ok(ended_result(
                    spec,
                    Ended::Exited(1),
                    format!("the coordinator refused the native dispatch: {refusal:?}"),
                ))
            }
            Err(e) => {
                return Ok(ended_result(
                    spec,
                    Ended::Exited(1),
                    format!("the native dispatch could not be registered: {e}"),
                ))
            }
        }
        self.publish(&request_for(&self.link.run_id, spec, &ask))?;
        match self.await_stop(spec, &route) {
            Awaited::Stopped(report) => {
                let notes = match route {
                    Route::Continue {
                        effort_note: Some(note),
                        ..
                    } => vec![note],
                    Route::Continue { .. } | Route::Spawn => Vec::new(),
                };
                Ok(self.stopped_result(spec, report, notes))
            }
            Awaited::Ended { ended, detail } => Ok(ended_result(spec, ended, detail)),
            Awaited::TimedOut {
                agent,
                detail,
                stop,
            } => {
                let mut timed_out = ended_result(spec, Ended::TimedOut, detail);
                if let (Some(agent), StopAck::Confirmed) = (agent, stop) {
                    timed_out.timed_out_stop =
                        Some(greenlift_policy::backend::TimedOutStop { agent: Some(agent) });
                }
                Ok(timed_out)
            }
            Awaited::Lost { agent, detail } => {
                let mut lost = ended_result(spec, Ended::Exited(1), detail);
                lost.lost_worker = Some(greenlift_policy::backend::LostWorker { agent });
                Ok(lost)
            }
            Awaited::Looped {
                agent,
                command,
                evidence,
                count,
            } => {
                let looped = greenlift_policy::backend::LoopedWorker {
                    agent,
                    command,
                    evidence,
                    count,
                };
                Ok(self.looped_result(spec, looped, booking_from))
            }
        }
    }
}

impl Harness for NativeBackend<'_> {
    /// The harness a native agent runs on is the probed one: it is still
    /// Claude Code, so a run's recorded identity does not change.
    fn name(&self) -> &'static str {
        self.harness.name()
    }

    fn probe(&self) -> Option<Capabilities> {
        self.harness.probe()
    }

    fn probe_timed_out(&self) -> Option<String> {
        self.harness.probe_timed_out()
    }
}

impl Backend for NativeBackend<'_> {
    fn transcript_of(&self, agent_id: &str) -> Option<String> {
        self.read_transcript(agent_id)
    }

    fn launch(&self, spec: &LaunchSpec) -> Result<LaunchResult, BackendError> {
        self.launch_native(spec)
    }
}

#[cfg(test)]
mod tests {
    use super::{SuspendWatch, ADMISSION_POLL, SUSPEND_GAP};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant, SystemTime};

    /// How far the open tail of a transcript has read, by transcript path.
    pub(super) type FollowedOffsets = Arc<Mutex<BTreeMap<PathBuf, u64>>>;

    /// A tail's entry in its backend's offset registry, removed when the
    /// tail drops.
    pub(super) struct Registration {
        path: PathBuf,
        offsets: FollowedOffsets,
    }

    impl Registration {
        pub(super) fn new(path: &Path, offsets: &FollowedOffsets) -> Self {
            Self {
                path: path.to_path_buf(),
                offsets: Arc::clone(offsets),
            }
        }

        pub(super) fn publish(&self, offset: u64) {
            self.offsets
                .lock()
                .expect("offsets lock")
                .insert(self.path.clone(), offset);
        }
    }

    impl Drop for Registration {
        fn drop(&mut self) {
            self.offsets
                .lock()
                .expect("offsets lock")
                .remove(&self.path);
        }
    }

    #[test]
    fn a_pass_after_the_usual_sleep_reports_no_suspend() {
        let (wall, mono) = (SystemTime::now(), Instant::now());
        let mut watch = SuspendWatch::new(wall, mono);
        assert_eq!(
            watch.pass(wall + ADMISSION_POLL, mono + ADMISSION_POLL),
            None
        );
    }

    #[test]
    fn a_long_gap_on_both_clocks_is_a_suspend() {
        let (wall, mono) = (SystemTime::now(), Instant::now());
        let mut watch = SuspendWatch::new(wall, mono);
        let gap = Duration::from_secs(600);
        let slept = watch.pass(wall + gap, mono + gap).expect("a suspend");
        assert_eq!(slept, gap - ADMISSION_POLL);
        assert!(slept >= SUSPEND_GAP);
    }

    #[test]
    fn a_monotonic_clock_that_skips_sleep_reports_nothing() {
        let (wall, mono) = (SystemTime::now(), Instant::now());
        let mut watch = SuspendWatch::new(wall, mono);
        assert_eq!(
            watch.pass(wall + Duration::from_secs(600), mono + ADMISSION_POLL),
            None
        );
    }

    #[test]
    fn a_wall_clock_set_back_reports_nothing() {
        let (wall, mono) = (SystemTime::now(), Instant::now());
        let mut watch = SuspendWatch::new(wall, mono);
        let back = wall - Duration::from_secs(600);
        assert_eq!(watch.pass(back, mono + Duration::from_secs(600)), None);
    }

    use std::path::Path;

    use super::*;
    use greenlift_core::orchestration::ModelPrice;

    fn effort(name: &str) -> EffortId {
        EffortId::parse(name).expect("a valid effort identifier")
    }

    fn spec(model: &str, effort_name: Option<&str>) -> LaunchSpec {
        LaunchSpec {
            dispatch_id: "d1".into(),
            prompt: "do the work".into(),
            model: model.into(),
            effort: effort_name.map(effort),
            max_turns: None,
            budget_micros: None,
            disallowed_tools: Vec::new(),
            work_dir: PathBuf::from("/trees/task"),
            wall_timeout: Duration::from_secs(60),
            cancel: None,
            agent: AgentKind::Worker,
            loop_guard: greenlift_policy::policy::LoopGuardMode::Shadow,
            attempt: 1,
        }
    }

    fn agent(model: &str, effort_name: Option<&str>) -> KnownAgent {
        KnownAgent {
            agent_id: "a1".into(),
            model: model.into(),
            effort: effort_name.map(effort),
        }
    }

    fn advisor_record(id: &str, model: &str, input: u64, output: u64) -> UsageRecord {
        UsageRecord {
            source: UsageSource::Advisor,
            ..record(id, model, input, output)
        }
    }

    fn record(id: &str, model: &str, input: u64, output: u64) -> UsageRecord {
        UsageRecord {
            message_id: id.into(),
            source: UsageSource::Executor,
            model: model.into(),
            speed: Speed::Standard,
            input_tokens: input,
            output_tokens: output,
            cache_read_input_tokens: 0,
            cache_writes: CacheWrites {
                ephemeral_5m_input_tokens: 3,
                ephemeral_1h_input_tokens: 4,
            },
            timestamp: "2026-10-06T00:00:00Z".into(),
        }
    }

    fn table() -> PriceTable {
        PriceTable {
            version: "t".into(),
            models: vec![ModelPrice {
                ids: vec!["sonnet-x".into()],
                input: 1_000_000,
                output: 2_000_000,
                cache_read: 0,
                cache_write_5m: 0,
                cache_write_1h: 0,
                fast_input: None,
                fast_output: None,
            }],
        }
    }

    #[test]
    fn an_advisor_record_is_priced_at_its_rate_but_never_the_effective_model() {
        let mut prices = table();
        prices.models.push(ModelPrice {
            ids: vec!["opus-x".into()],
            input: 5_000_000,
            output: 10_000_000,
            cache_read: 0,
            cache_write_5m: 0,
            cache_write_1h: 0,
            fast_input: None,
            fast_output: None,
        });
        let worker = record("m1", "sonnet-x", 100, 10);
        let advisor = advisor_record("m1#advisor0", "opus-x", 1000, 100);
        let booked = usage_of(&[worker.clone(), advisor.clone()], Some(&prices));
        assert_eq!(booked.effective_model.as_deref(), Some("sonnet-x"));
        let alone = usage_of(&[worker], Some(&prices));
        let advisor_alone = usage_of(&[advisor], Some(&prices));
        let (
            Cost::Estimated { micros: both },
            Cost::Estimated { micros: w },
            Cost::Estimated { micros: a },
        ) = (
            booked.usage.cost,
            alone.usage.cost,
            advisor_alone.usage.cost,
        )
        else {
            panic!("costs should be estimated");
        };
        assert_eq!(both, w.saturating_add(a));
        assert!(a > w);
    }

    fn backend_in<'a>(
        harness: &'a dyn Harness,
        gate: &'a (dyn Gate + Sync),
        projects_dir: Option<PathBuf>,
    ) -> NativeBackend<'a> {
        NativeBackend::new(
            harness,
            gate,
            Link {
                run_id: "run-1".into(),
                session_id: "s1".into(),
                wire: Wire::to(std::io::sink()),
                projects_dir,
            },
            Waits::DEFAULT,
            None,
        )
    }

    fn reported(agent: &str, status: AgentStatus, usage: Option<AgentUsage>) -> StoppedReport {
        StoppedReport {
            agent_id: agent.into(),
            status,
            usage,
            answer: Some("DONE".into()),
        }
    }

    #[test]
    fn the_same_model_continues_and_anything_else_spawns() {
        let known = agent("sonnet", Some("medium"));
        assert_eq!(
            route_for(Some(&known), &spec("sonnet", Some("medium"))),
            Route::Continue {
                agent_id: "a1".into(),
                effort_note: None
            }
        );
        assert_eq!(
            route_for(Some(&known), &spec("opus", Some("medium"))),
            Route::Spawn
        );
        assert_eq!(route_for(None, &spec("sonnet", None)), Route::Spawn);
    }

    #[test]
    fn a_spawn_without_a_shipped_definition_is_refused_naming_model_and_effort() {
        let refusal = missing_definition(&Route::Spawn, &spec("claude-sonnet-5-5", Some("high")))
            .expect("not shipped");
        assert!(refusal.starts_with("native_worker_missing:"), "{refusal}");
        assert!(refusal.contains("claude-sonnet-5-5"), "{refusal}");
        assert!(refusal.contains("high"), "{refusal}");
        assert!(refusal.contains("haiku, sonnet, opus, fable"), "{refusal}");
        assert!(missing_definition(&Route::Spawn, &spec("haiku", Some("high"))).is_some());
        assert!(missing_definition(&Route::Spawn, &spec("haiku", None)).is_none());
        assert!(missing_definition(&Route::Spawn, &spec("opus", Some("max"))).is_none());
    }

    #[test]
    fn every_name_a_shipped_pair_can_print_has_a_plugin_file() {
        let files = crate::install::plugin::embedded_paths();
        for (model, effort) in greenlift_core::native::worker_agent_types() {
            let agent_type = greenlift_core::native::worker_agent_type(&model, effort.as_deref());
            assert!(
                files.contains(&format!("agents/{agent_type}.md").as_str()),
                "{agent_type}"
            );
        }
    }

    #[test]
    fn a_continuation_that_asked_another_effort_says_the_agent_kept_its_own() {
        let known = agent("sonnet", Some("medium"));
        let Route::Continue { effort_note, .. } =
            route_for(Some(&known), &spec("sonnet", Some("high")))
        else {
            panic!("a continuation");
        };
        let note = effort_note.expect("a note");
        assert!(note.contains("medium") && note.contains("high"), "{note}");
    }

    #[test]
    fn a_spawn_line_names_the_plugin_agent_the_worktree_and_carries_no_marker() {
        let spec = spec("sonnet", Some("medium"));
        let ask = ask_for(&Route::Spawn, &spec);
        let line = serde_json::to_string(&request_for("run-1", &spec, &ask)).expect("json");
        let input: serde_json::Value = serde_json::from_str(&line).expect("json");
        assert_eq!(input["greenlift"], "spawn");
        assert_eq!(input["run"], "run-1");
        assert_eq!(input["dispatch"], "d1");
        assert_eq!(input["agent_kind"], "worker");
        assert_eq!(
            input["subagent_type"],
            "greenlift:greenlift-worker-sonnet-medium"
        );
        assert_eq!(input["model"], "sonnet");
        assert_eq!(input["description"], "greenlift d1");
        assert_eq!(input["cwd"], "/trees/task");
        assert_eq!(input["prompt"], "do the work");
        assert!(!line.contains("greenlift-dispatch"), "{line}");
        assert!(!line.contains('\n'));
    }

    #[test]
    fn a_spawn_line_carries_a_prompt_past_the_ordinary_request_cap() {
        let spec = LaunchSpec {
            prompt: "x".repeat(100 * 1024),
            ..spec("sonnet", None)
        };
        let ask = ask_for(&Route::Spawn, &spec);
        let line = serde_json::to_string(&request_for("run-1", &spec, &ask)).expect("json");
        let input: serde_json::Value = serde_json::from_str(&line).expect("json");
        assert_eq!(input["prompt"].as_str().map(str::len), Some(100 * 1024));
    }

    #[test]
    fn a_reviewer_and_a_planner_spawn_as_their_own_kind_and_are_never_continued() {
        let known = agent("sonnet", Some("medium"));
        for (kind, word) in [
            (AgentKind::Reviewer, "reviewer"),
            (AgentKind::Planner, "planner"),
        ] {
            let spec = LaunchSpec {
                agent: kind,
                ..spec("sonnet", Some("medium"))
            };
            assert_eq!(route_for(Some(&known), &spec), Route::Spawn);
            let ask = ask_for(&Route::Spawn, &spec);
            let line = serde_json::to_string(&request_for("run-1", &spec, &ask)).expect("json");
            let input: serde_json::Value = serde_json::from_str(&line).expect("json");
            assert_eq!(input["agent_kind"], word);
            assert_eq!(
                input["subagent_type"],
                format!("greenlift:greenlift-{word}-sonnet-medium")
            );
        }
    }

    #[test]
    fn a_refusal_names_the_kind_that_has_no_definition() {
        let reviewer = LaunchSpec {
            agent: AgentKind::Reviewer,
            ..spec("claude-sonnet-5-5", None)
        };
        let refusal = missing_definition(&Route::Spawn, &reviewer).expect("not shipped");
        assert!(
            refusal.contains("greenlift ships no native reviewer for model claude-sonnet-5-5"),
            "{refusal}"
        );
    }

    #[test]
    fn a_continue_line_names_the_agent_and_the_dispatch() {
        let spec = spec("sonnet", None);
        let route = Route::Continue {
            agent_id: "a1".into(),
            effort_note: None,
        };
        let line = serde_json::to_string(&request_for("run-1", &spec, &ask_for(&route, &spec)))
            .expect("json");
        let input: serde_json::Value = serde_json::from_str(&line).expect("json");
        assert_eq!(input["greenlift"], "continue");
        assert_eq!(input["dispatch"], "d1");
        assert_eq!(input["agent"], "a1");
        assert_eq!(input["message"], "do the work");
    }

    #[test]
    fn usage_sums_the_new_records_and_prices_them_as_an_estimate() {
        let records = [
            record("m1", "sonnet-x", 10, 5),
            record("m2", "sonnet-x", 20, 7),
        ];
        let booked = usage_of(&records, Some(&table()));
        assert_eq!(booked.usage.input_tokens, Some(30));
        assert_eq!(booked.usage.output_tokens, Some(12));
        assert_eq!(booked.usage.cache_write_tokens, Some(14));
        // 30 input at $1/M and 12 output at $2/M.
        assert_eq!(
            booked.usage.cost,
            Cost::Estimated {
                micros: MicroUsd::from_micros(30 + 24)
            }
        );
        assert_eq!(booked.effective_model.as_deref(), Some("sonnet-x"));
    }

    #[test]
    fn reported_usage_is_priced_and_names_the_model_that_ran() {
        let usage = AgentUsage {
            input_tokens: Some(10),
            output_tokens: Some(5),
            cache_read_input_tokens: Some(0),
            cache_creation_input_tokens: Some(2),
            model: Some("sonnet-x".into()),
        };
        let booked = usage_of_report(Some(&usage), Some(&table()));
        assert_eq!(booked.usage.input_tokens, Some(10));
        assert_eq!(booked.usage.cache_write_tokens, Some(2));
        assert_eq!(
            booked.usage.cost,
            Cost::Estimated {
                micros: MicroUsd::from_micros(10 + 10)
            }
        );
        assert_eq!(booked.effective_model.as_deref(), Some("sonnet-x"));
        let unreported = usage_of_report(None, Some(&table()));
        assert_eq!(unreported.usage, UsageReport::unknown());
        let modelless = usage_of_report(Some(&AgentUsage::default()), Some(&table()));
        assert_eq!(modelless.usage.cost, Cost::Unknown);
        assert_eq!(modelless.effective_model, None);
        assert_eq!(modelless.unpriced.len(), 1);
        let tokenless = usage_of_report(
            Some(&AgentUsage {
                model: Some("sonnet-x".into()),
                ..AgentUsage::default()
            }),
            Some(&table()),
        );
        assert_eq!(tokenless.usage.cost, Cost::Unknown);
        assert_eq!(tokenless.effective_model.as_deref(), Some("sonnet-x"));
    }

    /// Repairs raise effort on the same model by default, and a
    /// continuation keeps the effort its agent was spawned with: after two
    /// raised repairs, the note still names the effort the agent runs at.
    #[test]
    fn the_agent_keeps_its_spawn_effort_across_continuations() {
        let harness = crate::adapter::mock::MockBackend::new(|_| panic!("no launch"));
        let gate = greenlift_admission::admission::LocalGate::new(
            greenlift_policy::policy::ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        );
        let backend = backend_in(&harness, &gate, None);
        let stop = |asked: &str| {
            backend.stopped_result(
                &spec("sonnet", Some(asked)),
                reported("a1", AgentStatus::Completed, None),
                Vec::new(),
            )
        };
        stop("medium");
        let route_for_ask = |asked: &str| {
            let known = backend
                .memory()
                .agents
                .get(Path::new("/trees/task"))
                .cloned();
            route_for(known.as_ref(), &spec("sonnet", Some(asked)))
        };
        assert!(matches!(
            route_for_ask("high"),
            Route::Continue { effort_note: Some(ref note), .. } if note.contains("(medium)")
        ));
        stop("high");
        assert!(matches!(
            route_for_ask("xhigh"),
            Route::Continue { effort_note: Some(ref note), .. } if note.contains("(medium)")
        ));
    }

    #[test]
    fn a_failed_or_killed_agent_has_no_result_and_is_not_continued() {
        let harness = crate::adapter::mock::MockBackend::new(|_| panic!("no launch"));
        let gate = greenlift_admission::admission::LocalGate::new(
            greenlift_policy::policy::ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        );
        let backend = backend_in(&harness, &gate, None);
        for (status, word) in [
            (AgentStatus::Failed, "failed"),
            (AgentStatus::Killed, "killed"),
        ] {
            let result = backend.stopped_result(
                &spec("sonnet", None),
                reported("a1", status, None),
                Vec::new(),
            );
            assert_eq!(result.ended, Ended::Exited(1));
            assert_eq!(result.result_text, None);
            assert!(
                result
                    .failure_detail
                    .as_deref()
                    .is_some_and(|detail| detail.contains(word)),
                "{result:?}"
            );
        }
        assert!(backend.memory().agents.is_empty());
    }

    /// An agent greenlift asked to stop (a timed-out or cancelled attempt) is
    /// forgotten, so the next attempt spawns afresh instead of continuing
    /// it: its late, empty last turn would read as the repair's end.
    #[test]
    fn a_stopped_agent_is_not_continued() {
        let harness = crate::adapter::mock::MockBackend::new(|_| panic!("no launch"));
        let gate = greenlift_admission::admission::LocalGate::new(
            greenlift_policy::policy::ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        );
        let backend = backend_in(&harness, &gate, None);
        let worker = spec("sonnet", None);
        backend.stopped_result(
            &worker,
            reported("a1", AgentStatus::Completed, None),
            Vec::new(),
        );
        let known = backend.memory().agents.get(&worker.work_dir).cloned();
        assert!(matches!(
            route_for(known.as_ref(), &worker),
            Route::Continue { .. }
        ));
        backend.stop_agent(&worker, Some("a1"));
        let known = backend.memory().agents.get(&worker.work_dir).cloned();
        assert_eq!(route_for(known.as_ref(), &worker), Route::Spawn);
    }

    /// The ids are those of the agent's transcript, found by session and
    /// agent under any project slug; a missing file has none.
    #[test]
    fn an_agents_transcript_gives_its_message_ids() {
        let harness = crate::adapter::mock::MockBackend::new(|_| panic!("no launch"));
        let gate = greenlift_admission::admission::LocalGate::new(
            greenlift_policy::policy::ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        );
        let dir = greenlift_core::test_support::short_temp_dir("native-ids");
        let subagents = dir.join("-slug").join("s1").join("subagents");
        std::fs::create_dir_all(&subagents).expect("dirs");
        let line = |id: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"2026-10-06T10:00:00Z","message":{{"id":"{id}","model":"sonnet-x","usage":{{"input_tokens":1,"output_tokens":1,"cache_read_input_tokens":0,"cache_creation":{{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":0}}}}}}}}"#
            )
        };
        std::fs::write(
            subagents.join("agent-a1.jsonl"),
            format!("{}\n{}\n", line("m1"), line("m2")),
        )
        .expect("written");
        let backend = backend_in(&harness, &gate, Some(dir.to_path_buf()));
        assert_eq!(backend.rollback_ids("a1"), ["m1", "m2"]);
        assert!(backend.rollback_ids("a2").is_empty());
        let nowhere = backend_in(&harness, &gate, Some(dir.join("absent")));
        assert!(nowhere.rollback_ids("a1").is_empty());
        let unknown = backend_in(&harness, &gate, None);
        assert!(unknown.rollback_ids("a1").is_empty());
    }

    const WORKER_LINE: &str = r#"{"type":"assistant","timestamp":"2026-10-06T10:00:00Z","message":{"id":"m1","model":"sonnet-x","usage":{"input_tokens":100,"output_tokens":10,"cache_read_input_tokens":0,"iterations":[{"type":"advisor_message","model":"opus-x","input_tokens":1000,"output_tokens":100}]}}}"#;

    /// A ledger holding dispatch `d1` of run `run-n`, a backend that books
    /// advisor calls into it, and the projects directory it reads.
    fn advisor_world(
        tag: &str,
        transcript: Option<&str>,
    ) -> (
        greenlift_core::test_support::TempDir,
        greenlift_ledger::Ledger,
        PathBuf,
        Option<PathBuf>,
    ) {
        use greenlift_core::ids::{DispatchId, RunId, TaskId};
        let dir = greenlift_core::test_support::short_temp_dir(tag);
        let db = dir.join("ledger.sqlite");
        let ledger = greenlift_ledger::Ledger::open(&db).expect("ledger");
        let run = RunId::from_stored("run-n");
        ledger
            .insert_run(
                &run,
                "/repo",
                Some("s1"),
                &TaskId::from_stored("run-n"),
                "rk",
            )
            .expect("run");
        ledger
            .record_dispatch_intent(
                &DispatchId::from_stored("d1"),
                &run,
                None,
                &serde_json::json!({ "kind": "initial", "model": "sonnet-x" }),
                0,
                greenlift_ledger::RoutedBy::RiskFloor,
            )
            .expect("dispatch");
        let projects = dir.join("projects");
        if let Some(text) = transcript {
            let subagents = projects.join("-slug").join("s1").join("subagents");
            std::fs::create_dir_all(&subagents).expect("dirs");
            std::fs::write(subagents.join("agent-a1.jsonl"), text).expect("written");
        }
        (dir, ledger, db, Some(projects))
    }

    fn advisor_prices() -> PriceTable {
        let mut prices = table();
        prices.models.push(ModelPrice {
            ids: vec!["opus-x".into()],
            input: 5_000_000,
            output: 10_000_000,
            cache_read: 0,
            cache_write_5m: 0,
            cache_write_1h: 0,
            fast_input: None,
            fast_output: None,
        });
        prices
    }

    fn worker_usage() -> Option<AgentUsage> {
        Some(AgentUsage {
            input_tokens: Some(100),
            output_tokens: Some(10),
            model: Some("sonnet-x".into()),
            ..AgentUsage::default()
        })
    }

    fn advisor_rows(db: &std::path::Path) -> (i64, i64, i64) {
        rusqlite::Connection::open(db)
            .expect("conn")
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(cost_micros), 0), COALESCE(SUM(input_tokens), 0)
                 FROM usage_events WHERE event_id LIKE 'advisor:%'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("rows")
    }

    #[test]
    fn a_stopped_dispatch_books_its_advisor_calls_once_at_their_own_rate() {
        let (_dir, ledger, db, projects) = advisor_world(
            "native-adv",
            Some(&format!("{WORKER_LINE}\n{WORKER_LINE}\n")),
        );
        let harness = crate::adapter::mock::MockBackend::new(|_| panic!("no launch"));
        let gate = greenlift_admission::admission::LocalGate::new(
            greenlift_policy::policy::ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        );
        let mut backend = backend_in(&harness, &gate, projects).with_advisor_ledger(db.clone());
        backend.prices = Some(advisor_prices());
        let worker = spec("sonnet-x", None);
        for _ in 0..2 {
            let result = backend.stopped_result(
                &worker,
                reported("a1", AgentStatus::Completed, worker_usage()),
                Vec::new(),
            );
            // The plugin's figures are the worker's alone, at its own model.
            assert_eq!(result.effective_model.as_deref(), Some("sonnet-x"));
            assert_eq!(result.usage.input_tokens, Some(100));
            assert!(result.unpriced.is_empty());
        }
        // 1000 in at 5 and 100 out at 10 USD per million tokens, once.
        assert_eq!(advisor_rows(&db), (1, 6_000, 1000));
        assert!(ledger
            .model_observations()
            .expect("observations")
            .is_empty());
        assert_eq!(
            ledger
                .models_used(&greenlift_core::ids::RunId::from_stored("run-n"))
                .expect("models"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_planners_advisor_rows_take_the_phase_its_final_booking_repairs() {
        use greenlift_core::ids::{DispatchId, RunId};
        use greenlift_core::lifecycle::UsagePhase;
        let (_dir, ledger, _db, _projects) = advisor_world("native-adv5", None);
        let run = RunId::from_stored("run-n");
        ledger
            .record_dispatch_intent(
                &DispatchId::from_stored("p1"),
                &run,
                None,
                &serde_json::json!({ "kind": "plan", "model": "sonnet-x" }),
                0,
                greenlift_ledger::RoutedBy::RiskFloor,
            )
            .expect("planner dispatch");
        let prices = advisor_prices();
        let advisor = parse_transcript(WORKER_LINE)
            .into_iter()
            .filter(|record| record.source == UsageSource::Advisor)
            .collect::<Vec<_>>();
        book_advisor_usage(&ledger, "p1", &advisor, Some(&prices)).expect("advisor booked");
        let booking = ledger
            .dispatch_booking("p1")
            .expect("booking")
            .expect("some");
        assert_eq!(booking.phase, None, "`plan` is no usage phase");
        let final_row = greenlift_ledger::UsageEvent {
            event_id: "p1".into(),
            run_id: run.clone(),
            attempt_id: booking.attempt_id,
            parent_event_id: None,
            model: Some("sonnet-x".into()),
            input_tokens: Some(100),
            output_tokens: Some(10),
            cache_read_tokens: None,
            cache_write_tokens: None,
            cost: Some(greenlift_core::money::MicroUsd::from_micros(2_000)),
            cost_kind: greenlift_core::money::CostKind::EstimatedApiEquivalent,
            completeness: greenlift_core::money::CostCompleteness::Actual,
            inclusive: false,
            at: ledger.now(),
            phase: Some(UsagePhase::Planning),
            duration_ms: None,
            requested_model: None,
            requested_effort: None,
            harness: None,
        };
        ledger
            .record_usage_delta(&final_row, &[], greenlift_ledger::Booking::Final)
            .expect("final booking");
        let by_phase = ledger.run_cost_by_phase(&run).expect("by phase");
        let cost_of = |phase: Option<UsagePhase>| {
            by_phase
                .iter()
                .find(|entry| entry.phase == phase)
                .map(|entry| entry.cost.to_micros())
        };
        // The advisor's 1000 in and 100 out: 6_000 on top of the 2_000.
        assert_eq!(cost_of(Some(UsagePhase::Planning)), Some(8_000));
        assert_eq!(cost_of(None), None, "nothing is left unattributed");
    }

    #[test]
    fn a_continued_agent_books_an_advisor_call_once_across_dispatches() {
        let (_dir, ledger, db, projects) = advisor_world("native-adv2", Some(WORKER_LINE));
        ledger
            .record_dispatch_intent(
                &greenlift_core::ids::DispatchId::from_stored("d2"),
                &greenlift_core::ids::RunId::from_stored("run-n"),
                None,
                &serde_json::json!({ "kind": "initial", "model": "sonnet-x" }),
                0,
                greenlift_ledger::RoutedBy::RiskFloor,
            )
            .expect("second dispatch");
        let harness = crate::adapter::mock::MockBackend::new(|_| panic!("no launch"));
        let gate = greenlift_admission::admission::LocalGate::new(
            greenlift_policy::policy::ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        );
        let mut backend = backend_in(&harness, &gate, projects).with_advisor_ledger(db.clone());
        backend.prices = Some(advisor_prices());
        let notes = backend.book_advisors("d1", "a1").expect("booked");
        assert!(notes.is_empty());
        // A later dispatch of the same agent finds the same transcript line.
        assert!(backend
            .book_advisors("d2", "a1")
            .expect("booked")
            .is_empty());
        assert_eq!(advisor_rows(&db).0, 1);
    }

    #[test]
    fn an_unpriced_advisor_call_is_booked_unknown_and_noted() {
        let (_dir, _ledger, db, projects) = advisor_world("native-adv3", Some(WORKER_LINE));
        let harness = crate::adapter::mock::MockBackend::new(|_| panic!("no launch"));
        let gate = greenlift_admission::admission::LocalGate::new(
            greenlift_policy::policy::ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        );
        let mut backend = backend_in(&harness, &gate, projects).with_advisor_ledger(db.clone());
        backend.prices = Some(table());
        let notes = backend.book_advisors("d1", "a1").expect("booked");
        assert_eq!(notes, ["opus-x has no [[pricing.models]] entry"]);
        assert_eq!(advisor_rows(&db), (1, 0, 1000));
    }

    #[test]
    fn an_advisor_call_that_cannot_be_booked_is_an_error_not_a_pricing_note() {
        let (_dir, _ledger, db, projects) = advisor_world("native-adv4", Some(WORKER_LINE));
        let harness = crate::adapter::mock::MockBackend::new(|_| panic!("no launch"));
        let gate = greenlift_admission::admission::LocalGate::new(
            greenlift_policy::policy::ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        );
        let mut backend = backend_in(&harness, &gate, projects).with_advisor_ledger(db.clone());
        backend.prices = Some(advisor_prices());
        let booked = backend.book_advisors("no-such-dispatch", "a1");
        assert!(
            matches!(booked, Err(AdvisorBookingError::NoSuchDispatch(ref d)) if d == "no-such-dispatch"),
            "{booked:?}"
        );
        assert_eq!(advisor_rows(&db).0, 0);
    }

    #[test]
    fn a_missing_transcript_books_executor_usage_as_before() {
        let (_dir, _ledger, db, projects) = advisor_world("native-adv4", None);
        let harness = crate::adapter::mock::MockBackend::new(|_| panic!("no launch"));
        let gate = greenlift_admission::admission::LocalGate::new(
            greenlift_policy::policy::ConcurrencyLimits::default(),
            greenlift_ledger::now_rfc3339,
        );
        let mut backend = backend_in(&harness, &gate, projects).with_advisor_ledger(db.clone());
        backend.prices = Some(advisor_prices());
        let result = backend.stopped_result(
            &spec("sonnet-x", None),
            reported("a1", AgentStatus::Completed, worker_usage()),
            Vec::new(),
        );
        assert_eq!(result.usage.input_tokens, Some(100));
        assert_eq!(result.effective_model.as_deref(), Some("sonnet-x"));
        assert!(result.unpriced.is_empty());
        assert_eq!(advisor_rows(&db).0, 0);
    }

    /// The reasons are said record by record, never inferred from the
    /// total: a fast-mode record of a priced model lacks a fast rate, it
    /// does not lack an entry; and an unpriced model followed by a priced
    /// one is the one named.
    #[test]
    fn unpriced_records_are_named_with_their_own_reason() {
        let mut fast = record("m1", "sonnet-x", 10, 5);
        fast.speed = Speed::Other("fast".into());
        let booked = usage_of(&[fast], Some(&table()));
        assert_eq!(booked.usage.cost, Cost::Unknown);
        assert_eq!(
            booked.unpriced,
            vec![
                "sonnet-x's price has no fast-mode rate: its [[pricing.models]] entry needs fast_input \
                 and fast_output"
                    .to_string()
            ]
        );
        let mixed = [record("m1", "other", 1, 1), record("m2", "sonnet-x", 10, 5)];
        let booked = usage_of(&mixed, Some(&table()));
        assert_eq!(booked.effective_model.as_deref(), Some("sonnet-x"));
        assert_eq!(
            booked.unpriced,
            vec!["other has no [[pricing.models]] entry".to_string()]
        );
        let priced = usage_of(&[record("m1", "sonnet-x", 10, 5)], Some(&table()));
        assert!(priced.unpriced.is_empty());
    }

    #[test]
    fn a_cost_without_a_price_is_unknown_never_zero() {
        let records = [record("m1", "sonnet-x", 10, 5)];
        assert_eq!(usage_of(&records, None).usage.cost, Cost::Unknown);
        let unpriced = [record("m1", "sonnet-x", 10, 5), record("m2", "other", 1, 1)];
        let booked = usage_of(&unpriced, Some(&table()));
        assert_eq!(booked.usage.cost, Cost::Unknown);
        assert_eq!(
            booked.usage.input_tokens,
            Some(11),
            "tokens are still known"
        );
        assert_eq!(usage_of(&[], Some(&table())).usage, UsageReport::unknown());
    }
}
