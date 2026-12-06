//! Wiring [`decide`](super::decide) to a live coordinator, a live
//! stdout and a journal (SPEC §23).
//!
//! [`handle`] is what `relais hook` runs for real: parse the payload,
//! ask the coordinator when — and only when — it names a spawn
//! [`decide`](super::decide::decide) can still refuse, apply the pure
//! decision, and release whatever a refused spawn's own request may
//! have reserved before the caller prints anything. This is the one
//! caller `decide.rs`'s module doc used to say did not exist yet.

use std::io::Write;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::decide::{decide_or_silent, decide_session_start, CoordinatorAnswer, HookAnswer};
use super::event::{self, HookEvent, ToolCallPhase};
use crate::programme::claim;
use crate::runner::ADMISSION_POLL;
use crate::shared_state::node::{self, SessionPass};
use crate::shared_state::SharedState;
use greenlift_admission::admission::{
    Decision, DispatchRequest, DispatchSource, Gate, Provenance, Refusal, ResourceClass,
    RunRegistration,
};
use greenlift_core::ids;
use greenlift_policy::policy::{HookAdmissionSettings, QueueBehaviour};

/// What one hook firing did, end to end: the event a payload classified
/// as, whatever the coordinator answered (only ever `Some` for a
/// `PreToolUse` spawn), and the decision that came of it.
#[derive(Debug)]
pub struct Handled {
    pub event: HookEvent,
    pub coordinator: CoordinatorAnswer,
    pub answer: HookAnswer,
    /// How long [`ask_coordinator`] waited for a seat before this
    /// answer, via [`wait_for_a_seat`]. Zero for every firing that was
    /// never queued at all.
    pub waited: Duration,
    /// What reading the ready tickets came of, for a session start that
    /// asked for them.
    pub gather: Gather,
}

/// How long a session start waits for the ready tickets before it starts
/// without them: the hook's own timeout must never be the limit.
pub const GATHER_DEADLINE: Duration = Duration::from_secs(3);

/// How long a claim pass waits for the shared state before it goes on with
/// the claim files alone: well inside [`GATHER_DEADLINE`], so a primary that
/// does not answer never holds a session's start or end.
pub const SHARED_CLAIM_DEADLINE: Duration = Duration::from_secs(1);

/// The shared state the hook's claim passes go through, built by the CLI
/// (the hook never picks an implementation itself).
#[derive(Clone)]
pub struct SharedClaims {
    pub state: std::sync::Arc<dyn SharedState>,
    /// One stderr line said on each claim event: the CLI fell back to the
    /// claim files alone, and why.
    pub warning: Option<String>,
}

/// Why a session start went without context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// The gatherer had not answered when the deadline passed.
    Deadline,
    /// It answered with nothing: the repository holds no programme, or
    /// nothing in it is ready.
    Nothing,
    /// It could not read the repository or its programmes.
    Error,
    /// Its thread died or could not start.
    Failed,
}

impl SkipReason {
    fn label(self) -> &'static str {
        match self {
            SkipReason::Deadline => "deadline",
            SkipReason::Nothing => "nothing",
            SkipReason::Error => "error",
            SkipReason::Failed => "failed",
        }
    }
}

/// Why a gatherer answered with no context: the reason, and for
/// [`SkipReason::Error`] (or a deadline that met unreadable repositories),
/// the text of what failed, which the journal keeps as `gather_error`. The text travels beside the reason so that the reason
/// stays `Copy`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    pub(crate) why: SkipReason,
    /// Built only through [`Skip::from_parts`], which bounds it.
    pub(crate) error: Option<String>,
}

/// The longest `gather_error` a journal line keeps: git's stderr can run
/// long, and one line is one write.
pub const GATHER_ERROR_MAX: usize = 512;

impl Skip {
    /// A [`SkipReason::Error`] carrying what failed.
    pub fn error(text: impl Into<String>) -> Self {
        Skip::from_parts(SkipReason::Error, Some(text.into()))
    }

    /// A skip with its text cut to [`GATHER_ERROR_MAX`] bytes, on a char
    /// boundary, ending `…` when cut.
    pub fn from_parts(why: SkipReason, error: Option<String>) -> Self {
        let error = error.map(|mut text| {
            if text.len() > GATHER_ERROR_MAX {
                let mut end = GATHER_ERROR_MAX;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
                text.push('…');
            }
            text
        });
        Skip { why, error }
    }
}

impl From<SkipReason> for Skip {
    fn from(why: SkipReason) -> Self {
        Skip { why, error: None }
    }
}

/// The record of one gather, for the journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gather {
    /// This event never asks: only a fresh session start does.
    NotAsked,
    Context {
        elapsed: Duration,
        /// How many repositories were read and left unread, for a gather
        /// outside any repository; `None` inside one.
        coverage: Option<Coverage>,
    },
    Skipped {
        why: SkipReason,
        /// What failed, when known: always for [`SkipReason::Error`], and
        /// for a deadline that also met unreadable repositories.
        error: Option<String>,
        elapsed: Duration,
    },
}

/// What a gather outside a repository covered: the child repositories read
/// in time and those not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage {
    pub read: usize,
    pub unread: usize,
}

/// What a gatherer returns: the context text, and its coverage when it
/// read several repositories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gathered {
    pub text: String,
    pub coverage: Option<Coverage>,
}

impl From<String> for Gathered {
    fn from(text: String) -> Self {
        Gathered {
            text,
            coverage: None,
        }
    }
}

/// The name of the gather thread, whose panics stay silent. Resume's
/// per-repository readers reuse the name on purpose, so their panics stay
/// silent too.
pub(super) const GATHER_THREAD_NAME: &str = "relais-hook-gather";

/// Keep a panic on a gather thread off stderr: on the gather thread itself,
/// on resume's per-repository readers (which share its name), and on the
/// scoped programme workers they start ([`crate::programme::WORKER_THREAD_NAME`]).
/// Each is caught, a worker's at its join and the gather thread's at its
/// `catch_unwind`, and journalled as `skipped(failed)`; a hook says nothing
/// it was not asked to. Every other thread's panic still reaches the
/// previous hook.
pub fn silence_gather_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !is_quiet_thread(std::thread::current().name()) {
            previous(info);
        }
    }));
}

/// Whether a panic on the thread of this name stays off stderr.
fn is_quiet_thread(name: Option<&str>) -> bool {
    matches!(
        name,
        Some(GATHER_THREAD_NAME | crate::programme::WORKER_THREAD_NAME)
    )
}

/// Run `gatherer` on a worker thread and wait at most `deadline` for it.
/// A thread still running at the deadline is left to finish on its own:
/// the git children it started take no locks (`GIT_OPTIONAL_LOCKS`), and
/// the process exits right after answering. A gatherer that panics is
/// caught on its thread and counts as [`SkipReason::Failed`]; see
/// [`silence_gather_panics`] for keeping stderr clean.
fn gather_within<G>(gatherer: G, cwd: &Path, deadline: Duration) -> (Option<String>, Gather)
where
    G: FnOnce(&Path) -> Result<Gathered, Skip> + Send + 'static,
{
    let started = Instant::now();
    let (sender, receiver) = mpsc::channel();
    let directory = cwd.to_path_buf();
    let spawned = std::thread::Builder::new()
        .name(GATHER_THREAD_NAME.into())
        .spawn(move || {
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gatherer(&directory)))
                    .unwrap_or(Err(SkipReason::Failed.into()));
            let _ = sender.send(outcome); // the receiver is gone once the deadline passed
        });
    let skipped = |skip: Skip| {
        (
            None,
            Gather::Skipped {
                why: skip.why,
                error: skip.error,
                elapsed: started.elapsed(),
            },
        )
    };
    if spawned.is_err() {
        return skipped(SkipReason::Failed.into());
    }
    match receiver.recv_timeout(deadline) {
        Ok(Ok(gathered)) => (
            Some(gathered.text),
            Gather::Context {
                elapsed: started.elapsed(),
                coverage: gathered.coverage,
            },
        ),
        Ok(Err(why)) => skipped(why),
        Err(mpsc::RecvTimeoutError::Timeout) => skipped(SkipReason::Deadline.into()),
        Err(mpsc::RecvTimeoutError::Disconnected) => skipped(SkipReason::Failed.into()),
    }
}

/// Handle one hook payload: parse it, ask the coordinator about a
/// spawn, apply the existing pure decision, and then keep the seat's
/// record in step with the agent — the request itself withdrawn on a
/// refusal, the seat bound to the agent a spawn launched, and the seat
/// and the reservation given back once that agent has ended — so a
/// session's cap counts agents that are running rather than agents that
/// ever started.
///
/// Wrapped in `catch_unwind` for the same reason [`decide_or_silent`]
/// is: a hook that dies mid-answer would otherwise leave the tool call
/// it was watching unanswered, and this is the one place that reaches
/// a real socket and a real clock, neither of which `decide` itself
/// touches.
pub fn handle(
    payload: &[u8],
    settings: &HookAdmissionSettings,
    gate: &dyn Gate,
    shared: &SharedClaims,
) -> Handled {
    let claims = claim::Store::from_environment();
    let for_gather = claims.clone();
    handle_with(
        payload,
        settings,
        gate,
        move |cwd: &Path| super::resume::gather_with(cwd, for_gather),
        GATHER_DEADLINE,
        claims.as_ref(),
        shared,
    )
}

/// [`handle`] with the session-start gatherer and its deadline named, and
/// the claim store the session's own claims are kept in (`None`: none is
/// kept, so none is refreshed or deleted).
pub fn handle_with<G>(
    payload: &[u8],
    settings: &HookAdmissionSettings,
    gate: &dyn Gate,
    gatherer: G,
    deadline: Duration,
    claims: Option<&claim::Store>,
    shared: &SharedClaims,
) -> Handled
where
    G: FnOnce(&Path) -> Result<Gathered, Skip> + Send + 'static,
{
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handle_inner(payload, settings, gate, gatherer, deadline, claims, shared)
    }))
    .unwrap_or(Handled {
        event: HookEvent::NotOurs,
        coordinator: None,
        answer: HookAnswer::Silent,
        waited: Duration::ZERO,
        gather: Gather::NotAsked,
    })
}

fn handle_inner<G>(
    payload: &[u8],
    settings: &HookAdmissionSettings,
    gate: &dyn Gate,
    gatherer: G,
    deadline: Duration,
    claims: Option<&claim::Store>,
    shared: &SharedClaims,
) -> Handled
where
    G: FnOnce(&Path) -> Result<Gathered, Skip> + Send + 'static,
{
    let event = event::parse(payload);
    if let HookEvent::SessionStart(start) = &event {
        refresh_claims_of_a_continued_session(start, claims, shared);
        let Some(cwd) = start.fresh_session_cwd() else {
            return Handled {
                event,
                coordinator: None,
                answer: HookAnswer::Silent,
                waited: Duration::ZERO,
                gather: Gather::NotAsked,
            };
        };
        let (gathered, gather) = gather_within(gatherer, cwd, deadline);
        let answer = decide_session_start(start, gathered);
        return Handled {
            event,
            coordinator: None,
            answer,
            waited: Duration::ZERO,
            gather,
        };
    }
    let (coordinator, waited) = ask_coordinator(&event, settings, gate);
    let answer = decide_or_silent(&event, settings, coordinator.clone(), waited);
    follow_agent_lifecycle(&event, gate, claims, shared);
    if matches!(answer, HookAnswer::Refuse { .. }) {
        if let HookEvent::AgentToolCall(call) = &event {
            let dispatch_id = ids::derive_dispatch_id(&call.session_id, &call.tool_use_id);
            // Best effort, and often a no-op: `decide` only refuses a
            // spawn the coordinator itself refused, and a refusal never
            // reserves anything (`admission::AdmissionState::request`
            // checks the hard limits before admitting). Called anyway
            // — a refusal that DID leave something held is exactly the
            // leak this guards against, and a hook cannot fail on the
            // cleanup call any more than on the decision itself.
            let _ = gate.withdraw(dispatch_id.as_str());
        }
    }
    Handled {
        event,
        coordinator,
        answer,
        waited,
        gather: Gather::NotAsked,
    }
}

/// Keep a spawn's seat for exactly as long as the AGENT runs: admitted
/// on `PreToolUse`, bound to its agent on `PostToolUse`, given back on
/// `SubagentStop`.
///
/// The seat follows the agent, not the tool call, because the two end at
/// different moments. A real Claude Code 2.1.282 session showed an Agent
/// `PostToolUse` arriving ~100ms after its `PreToolUse` with
/// `duration_ms: 8`, `tool_response.isAsync: true` and `status:
/// "async_launched"` — the call returns at LAUNCH — while the agent it
/// launched ran 6–16 seconds more (`tests/fixtures/hooks/0009`). Giving
/// the seat back on `PostToolUse` therefore gave it back at launch, and
/// `max_active_agents_per_session` stopped binding: every agent past the
/// cap was admitted, its predecessors' seats already free.
///
/// `SubagentStop` is the agent's real end, but it names the agent
/// (`agent_id`), never the tool call, so the dispatch id — derived from
/// `session_id` and `tool_use_id` — cannot be recomputed from it. The
/// join exists in one payload only: the `PostToolUse`, whose
/// `tool_response.agentId` names the agent this `tool_use_id` launched.
/// So the `Post` binds the dispatch to that agent, and the `Stop` asks
/// the coordinator to settle whatever is bound to its agent. The order
/// of the two does not matter — a synchronous spawn's `SubagentStop`
/// arrives BEFORE its `PostToolUse` (`tests/fixtures/hooks-concurrent`),
/// and the coordinator remembers a stop that found nothing bound, so
/// the late bind ends the dispatch at once.
///
/// An agent whose `SubagentStop` never arrives holds its seat until its
/// lease lapses (`binding_lease_secs`): the cap over-counts for that
/// long, and never under-counts. A `PostToolUse` that names no agent (a
/// `PostToolUseFailure`, which launched nothing, or a payload from a
/// harness that does not carry `agentId`) binds nothing, and that seat
/// too goes back when the unbound dispatch lapses.
///
/// Settled with `None` rather than a figure: a hook payload carries no
/// usage, and `None` books the reservation as a lower bound and marks the
/// run uncertain, which is what not knowing looks like when it is
/// recorded honestly. Zero would be a claim that the agent was free.
/// Both ends together let the coordinator forget the entry.
fn follow_agent_lifecycle(
    event: &HookEvent,
    gate: &dyn Gate,
    claims: Option<&claim::Store>,
    shared: &SharedClaims,
) {
    match event {
        HookEvent::AgentToolCall(call) => match &call.phase {
            ToolCallPhase::Post {
                launched_agent: Some(agent_id),
            } => {
                let dispatch_id = ids::derive_dispatch_id(&call.session_id, &call.tool_use_id);
                // Best effort, and `UnknownDispatch` much of the time: an
                // agent this relais never admitted — spawned before the
                // hook was wired, or while the coordinator was down —
                // returns its call like any other, and there is no seat to
                // bind. A hook cannot fail on bookkeeping any more than on
                // the decision itself, so the result changes nothing the
                // session is told. `Known`: the payload itself names both
                // the tool call and the agent, so the join is observed.
                let _ = gate.bind_agent_lease(
                    dispatch_id.as_str(),
                    agent_id.as_str(),
                    &Provenance::Known,
                );
            }
            // Nothing launched, or nothing named: no agent to bind the
            // seat to. Not released either — `Post` is not the agent's
            // end — so it waits for its lease to lapse.
            ToolCallPhase::Post {
                launched_agent: None,
            }
            | ToolCallPhase::PostFailure
            | ToolCallPhase::Pre => {}
        },
        HookEvent::SubagentStop(stop) => {
            // Best effort for the same reason as the bind above, and
            // `NothingBound` is an ordinary answer rather than a failure:
            // an agent relais never admitted ends like any other.
            let _ = gate.settle_by_agent(stop.session_id.as_str(), stop.agent_id.as_str(), None);
        }
        HookEvent::SessionEnd(end) => {
            if let Some(store) = claims {
                // A hook cannot fail on bookkeeping, so a failure is one stderr
                // line and the claim left behind expires after N.
                report_claim_pass(
                    node::end_session(
                        &shared.state,
                        store,
                        end.session_id.as_str(),
                        claim::now_unix(),
                        Some(SHARED_CLAIM_DEADLINE),
                    ),
                    shared,
                );
            }
        }
        HookEvent::SessionStart(_) | HookEvent::SubagentStart(_) | HookEvent::NotOurs => {}
    }
}

/// A session that continues (`resume` or `compact`) is still working what
/// it claimed: move its `work` claims' refresh time to now, before the
/// early return a non-fresh start takes. The pass waits for the programme
/// locks up to `ONCE_GRACE` in total and logs one still busy as skipped, so it
/// stays far inside [`GATHER_DEADLINE`].
fn refresh_claims_of_a_continued_session(
    start: &event::SessionStart,
    claims: Option<&claim::Store>,
    shared: &SharedClaims,
) {
    let continued = matches!(
        start.source,
        Some(event::SessionSource::Resume | event::SessionSource::Compact)
    );
    if let (true, Some(store)) = (continued, claims) {
        // A hook cannot fail on bookkeeping, so a failure is one stderr line
        // and the next claim, commit or resume refreshes the claim.
        report_claim_pass(
            node::refresh_session(
                &shared.state,
                store,
                start.session_id.as_str(),
                claim::now_unix(),
                Some(SHARED_CLAIM_DEADLINE),
            ),
            shared,
        );
    }
}

/// Writes what went wrong in a hook's pass over a session's claims to the
/// hook's stderr, one line per programme and one for a store that could not
/// be read, each naming where and why; before them the CLI's fallback line
/// and the shared half's failure, when there is one.
fn report_claim_pass(pass: SessionPass, shared: &SharedClaims) {
    if let Some(warning) = &shared.warning {
        eprintln!("{warning}");
    }
    if let Err(error) = pass.shared {
        eprintln!("relais: shared claims: {error}; the local claims were updated");
    }
    match pass.local {
        Ok(pass) => {
            for line in pass.failure_lines() {
                eprintln!("relais: {line}");
            }
        }
        Err(error) => eprintln!("relais: claims: {error}"),
    }
}

/// Ask the coordinator about one spawn, and — when it queues — wait for a
/// seat. Only a `PreToolUse` on the Agent tool is ever asked about: every
/// other event is answered `None` without a call, because
/// [`decide`](super::decide::decide) never refuses one, and the agent's
/// later life is followed by [`follow_agent_lifecycle`] rather than by
/// asking anything.
///
/// Returns the coordinator's final answer alongside how long this firing
/// waited for it: the sleeping happens entirely in [`wait_for_a_seat`],
/// never in `decide`.
fn ask_coordinator(
    event: &HookEvent,
    settings: &HookAdmissionSettings,
    gate: &dyn Gate,
) -> (CoordinatorAnswer, Duration) {
    let HookEvent::AgentToolCall(call) = event else {
        return (None, Duration::ZERO);
    };
    if call.phase != ToolCallPhase::Pre {
        return (None, Duration::ZERO);
    }
    let dispatch_id = ids::derive_dispatch_id(&call.session_id, &call.tool_use_id);
    let run_id = ids::derive_run_id(&call.session_id);
    let request = DispatchRequest {
        disk: None,
        dispatch_id: dispatch_id.as_str().to_string(),
        run_id: run_id.as_str().to_string(),
        session_id: call.session_id.as_str().to_string(),
        // `parent_dispatch` is never set here — this hook has no dispatch
        // id for its caller, only an agent id — but that is not the same
        // claim `hook::event`'s module doc used to make about a single
        // payload joining nothing at all. As of Claude Code 2.1.283 a
        // nested spawn's own `PreToolUse` carries `call.caller_agent_id`
        // (`tests/fixtures/hooks/README.md`), and the coordinator resolves
        // that agent id into the dispatch it is bound to and uses THAT as
        // this request's effective parent
        // (`admission::AdmissionState::resolve_caller`) — so depth is
        // enforced on this path whenever the caller resolves, through the
        // one `effective_depth` calculation every other dispatch already
        // goes through.
        parent_dispatch: None,
        depth: 0,
        resource: ResourceClass::ModelWork,
        reserve_micros: settings.dispatch_reserve_micros.to_micros(),
        source: DispatchSource::HookAdmitted,
        caller_agent_id: call
            .caller_agent_id
            .as_ref()
            .map(|id| id.as_str().to_string()),
        weight: 1,
    };
    // Any failure to reach the coordinator — no daemon, a stale
    // socket, a protocol mismatch — is exactly `CoordinatorAnswer`'s
    // `None`: "could not be reached at all", handled by
    // `HookAdmissionSettings::on_coordinator_unreachable` inside
    // `decide` rather than here.
    let Some(first) = gate.admit(&request).ok() else {
        return (None, Duration::ZERO);
    };
    let Decision::Refused {
        code: Refusal::UnknownRun,
        ..
    } = &first
    else {
        return wait_for_a_seat(first, settings, gate, &request);
    };
    // The first spawn of a session finds no run on record — nothing
    // registers one before it — so this fills in the record its own
    // question needs, deriving the run id from the session in hand
    // (never one a caller handed it, which is what keeps this from
    // laundering a run relais never derived itself) and retries once.
    // No limits or budget are named here: the caps in force are the
    // machine's own `[concurrency]` limits, already applied by the
    // coordinator to any run it holds no narrower registration for.
    let registration = RunRegistration {
        run_id: run_id.as_str().to_string(),
        session_id: call.session_id.as_str().to_string(),
        budget_micros: None,
        max_agents: None,
        max_depth: None,
    };
    // A coordinator that has gone away between the first answer and
    // this call is UNREACHABLE, not a coordinator that has no record of
    // the run: reporting the stored `UnknownRun` here would tell the
    // session to restart itself over what is actually an outage, and
    // `on_coordinator_unreachable` — silence or refusal, the machine's
    // choice — would never get to decide. `None` is how this function
    // says "could not be reached at all".
    if gate.register_run(&registration).is_err() {
        return (None, Duration::ZERO);
    }
    // At most one retry per firing: whatever this second call answers
    // — admitted, still unknown, or something else entirely — is what
    // the hook waits on (or is told at once). No third attempt.
    let Some(retried) = gate.admit(&request).ok() else {
        return (None, Duration::ZERO);
    };
    wait_for_a_seat(retried, settings, gate, &request)
}

/// Poll for a seat behind a `Queued` answer, re-asking with the same
/// dispatch ID at `runner::ADMISSION_POLL` cadence — the protocol
/// `admission::AdmissionState::request` already speaks for `relais run`'s
/// own managed dispatch, reused here rather than invented a second time —
/// for up to `settings.queue_behaviour()`'s bound.
///
/// Measured on Claude Code 2.1.282 (SPEC §23): a `PreToolUse` hook holds
/// its tool call open for as long as it runs, so this sleeping is exactly
/// what a hook can do that `decide` cannot decide to do — it is not pure,
/// it touches the clock and the socket, and it lives here rather than
/// there for that reason. `RefuseImmediately` and anything that is not
/// `Queued` return at once with no wait at all.
///
/// Gives up at its own deadline, withdrawing the request so a caller that
/// reaches this line does not strand its own seat — the same seat
/// `admission::UNCLAIMED_GRACE` reaps regardless, for the caller that
/// cannot reach this line at all (killed mid-wait).
fn wait_for_a_seat(
    mut decision: Decision,
    settings: &HookAdmissionSettings,
    gate: &dyn Gate,
    request: &DispatchRequest,
) -> (CoordinatorAnswer, Duration) {
    if !matches!(decision, Decision::Queued { .. }) {
        return (Some(decision), Duration::ZERO);
    }
    let max_wait = match settings.queue_behaviour() {
        QueueBehaviour::RefuseImmediately => return (Some(decision), Duration::ZERO),
        QueueBehaviour::WaitUpTo(max) => max,
    };
    let started = Instant::now();
    let deadline = started + max_wait;
    while matches!(decision, Decision::Queued { .. }) && Instant::now() < deadline {
        std::thread::sleep(ADMISSION_POLL);
        let Some(next) = gate.admit(request).ok() else {
            return (None, started.elapsed());
        };
        decision = next;
    }
    if matches!(decision, Decision::Queued { .. }) {
        // Deliberately duplicated: `handle_inner`'s refusal path also
        // withdraws, and today that covers this case, because `decide`
        // renders every `Queued` as a refusal. Delete this and no test
        // fails — the one that looks like it would, passes on the other
        // withdrawal. It is kept because the coupling is the fragile
        // part: the day `Queued` stops meaning refuse, or a wait gives
        // up into some other answer, this entry has to leave the queue
        // regardless, and the seat it holds is not free until it does.
        let _ = gate.withdraw(request.dispatch_id.as_str());
    }
    (Some(decision), started.elapsed())
}

/// What this firing's wait came of, distinguished so backpressure and
/// stalling do not collapse into one number in the journal — the only
/// record either of them leaves.
fn wait_outcome(handled: &Handled) -> &'static str {
    if handled.waited.is_zero() {
        return "immediate";
    }
    match &handled.answer {
        HookAnswer::Silent => "admitted_after_waiting",
        HookAnswer::Refuse { .. } => "refused_after_waiting",
        HookAnswer::Context(_) => "immediate",
    }
}

/// `Refusal`'s availability, spelled the way a journal reader — or
/// `relais doctor` — groups by it: `Some` on a refusal, `None` on silence,
/// never a third string standing in for "not applicable".
fn availability_label(availability: &super::decide::Availability) -> &'static str {
    match availability {
        super::decide::Availability::Decided => "decided",
        super::decide::Availability::Unknown => "unknown",
    }
}

/// What one firing is journalled as: what arrived, what the
/// coordinator answered (when it was asked), how long it waited and what
/// came of that, and what was decided. Pure — it builds the record,
/// [`append_journal`] writes it.
pub fn journal_entry(payload: &[u8], handled: &Handled) -> serde_json::Value {
    // The raw payload, not a re-serialization of the typed event: a
    // payload this crate does not model (a future harness field, or
    // something that failed to parse at all) is still what arrived,
    // and `event` below already records what relais made of it.
    let payload_value = serde_json::from_slice::<serde_json::Value>(payload).unwrap_or_else(|_| {
        serde_json::Value::String(String::from_utf8_lossy(payload).into_owned())
    });
    let (decision, reason, rule, availability) = match &handled.answer {
        HookAnswer::Silent => ("silent", None, None, None),
        HookAnswer::Context(_) => ("context", None, None, None),
        HookAnswer::Refuse { refusal } => (
            "refuse",
            Some(refusal.sentence()),
            Some(refusal.rule.label()),
            Some(availability_label(&refusal.rule.availability())),
        ),
    };
    serde_json::json!({
        "recorded_at": chrono::Utc::now().to_rfc3339(),
        "payload": payload_value,
        // `Debug`, deliberately, and only as a human-readable gloss: the
        // structured record of what arrived is `payload` beside it, which
        // is the harness's own JSON unaltered. Nothing should parse these
        // two strings — `Debug` output is not a format anything may
        // depend on — and they exist because a person reading a line
        // wants to see how relais UNDERSTOOD the payload, not only what
        // it received. If a reader ever needs to query them, they should
        // be given a serialized shape rather than have this one parsed.
        "event_debug": format!("{:?}", handled.event),
        "coordinator_debug": handled
            .coordinator
            .as_ref()
            .map(|decision| format!("{decision:?}")),
        "decision": decision,
        "reason": reason,
        "rule": rule,
        "availability": availability,
        "waited_ms": handled.waited.as_millis() as u64,
        "outcome": match handled.gather {
            Gather::NotAsked => wait_outcome(handled).to_string(),
            Gather::Context { .. } => "context".to_string(),
            Gather::Skipped { why, .. } => format!("skipped({})", why.label()),
        },
        "gather_ms": match handled.gather {
            Gather::NotAsked => None,
            Gather::Context { elapsed, .. } | Gather::Skipped { elapsed, .. } => {
                Some(elapsed.as_millis() as u64)
            }
        },
        "gather_coverage": match handled.gather {
            Gather::Context {
                coverage: Some(coverage),
                ..
            } => Some(format!("read {}, unread {}", coverage.read, coverage.unread)),
            Gather::NotAsked | Gather::Context { .. } | Gather::Skipped { .. } => None,
        },
        "gather_error": match &handled.gather {
            Gather::Skipped { error, .. } => error.clone(),
            Gather::NotAsked | Gather::Context { .. } => None,
        },
    })
}

/// Append one journal entry as a single JSON line, creating the file
/// owner-only if it does not exist yet. A payload names a person's
/// transcript path and working directory (SPEC §23), so the file this
/// writes to is never created with group or other access.
///
/// The line is rendered into one buffer, newline included, and handed to
/// a single `write_all`. `O_APPEND` makes each individual write atomic in
/// where it lands, never a group of them, and `writeln!` on a `File` goes
/// through `Write::write_fmt`, which issues one write per formatted
/// fragment — `Display for serde_json::Value` streams a record as braces,
/// keys, colons and values, so a single line left dozens of syscalls
/// behind, not two. Two firings at the same instant interleaved those
/// fragments and left lines that were not JSON (issue #78). Folding the
/// newline into the `writeln!` would have fixed nothing; what matters is
/// that the whole record is one write.
pub fn append_journal(path: &Path, entry: &serde_json::Value) -> std::io::Result<()> {
    append_journal_capped(path, entry, JOURNAL_MAX)
}

fn append_journal_capped(
    path: &Path,
    entry: &serde_json::Value,
    max_bytes: u64,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = open_owner_only(path)?;
    let mut line = entry.to_string();
    line.push('\n');
    file.write_all(line.as_bytes())?;
    // Rotation is best effort (SPEC §23): a failed or skipped one costs
    // nothing now and is tried again by the next append.
    if file
        .metadata()
        .is_ok_and(|metadata| metadata.len() > max_bytes)
    {
        let _ = greenlift_core::fsutil::rotate_if_over(path, max_bytes); // best effort, retried on the next append
    }
    Ok(())
}

/// The size past which the journal is renamed to `<journal>.1`.
const JOURNAL_MAX: u64 = 32 * 1024 * 1024;

#[cfg(unix)]
fn open_owner_only(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    // `.mode` is masked by the process umask at creation, and this file
    // is appended to across separate hook invocations, so a permissive
    // umask could leave an EXISTING file wider than 0600 from its very
    // first line. Set through the open file, not the path: a rotation may
    // have renamed the journal since it was opened, and the path would
    // then name a different file.
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

/// On Windows the journal inherits the state directory's ACL and this
/// function narrows nothing — the name promises more than the platform
/// arm delivers, and it is written here rather than left for a reader to
/// infer from an absent call.
///
/// Restricting it properly needs a DACL built through `windows-sys`,
/// which only `procs` is allowed to name (`scripts/check-module-cycles.py`),
/// so doing it here would either breach that boundary or move
/// journalling into a module that has no business owning it. The
/// payloads carry a transcript path and a working directory, so this is
/// a real gap on that target, not a cosmetic one: a Windows user's
/// journal is as readable as the directory relais put it in.
#[cfg(windows)]
fn open_owner_only(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The claim passes through `LocalState`, as the CLI builds them on a
    /// machine with no `shared_state` key.
    fn local_claims() -> SharedClaims {
        SharedClaims {
            state: std::sync::Arc::new(crate::shared_state::LocalState::new()),
            warning: None,
        }
    }

    fn handle(payload: &[u8], settings: &HookAdmissionSettings, gate: &dyn Gate) -> Handled {
        super::handle(payload, settings, gate, &local_claims())
    }
    use greenlift_admission::admission::{LocalGate, RunRegistration};
    use greenlift_core::ids::{SessionId, ToolUseId};
    use greenlift_policy::policy::{ConcurrencyLimits, CoordinatorUnreachableBehavior};

    /// Set in the child run of [`a_panicking_programme_worker_writes_nothing_to_stderr`]:
    /// `worker` panics on a programme worker, `unnamed` on a plain scoped
    /// thread (the control).
    const PANIC_CHILD_ENV: &str = "RELAIS_TEST_GATHER_PANIC_CHILD";

    /// A load whose scoped worker panics, read on the gather thread the way
    /// the session-start hook reads `programmes_of` and `frontier::ready`:
    /// the worker panics, and its join re-raises the panic.
    fn panicking_load(named: bool) -> Result<Gathered, Skip> {
        std::thread::scope(|scope| {
            let worker = if named {
                crate::programme::spawn_worker(scope, || -> Gathered { panic!("a load broke") })
            } else {
                scope.spawn(|| -> Gathered { panic!("a load broke") })
            };
            Ok(worker
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
        })
    }

    // The panic hook is process-wide, so the check runs in a child copy of
    // this test binary: installing it here would race every other test.
    // `--nocapture` matters: libtest's capture would swallow the panic
    // message and leave stderr empty whatever the hook did.
    #[test]
    fn a_panicking_programme_worker_writes_nothing_to_stderr() {
        if let Ok(mode) = std::env::var(PANIC_CHILD_ENV) {
            silence_gather_panics();
            let named = mode == "worker";
            let (text, gather) = gather_within(
                move |_: &Path| panicking_load(named),
                Path::new("."),
                Duration::from_secs(10),
            );
            assert!(text.is_none());
            assert!(
                matches!(
                    gather,
                    Gather::Skipped {
                        why: SkipReason::Failed,
                        ..
                    }
                ),
                "{gather:?}"
            );
            return;
        }
        let run = |mode: &str| {
            let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
                .args([
                    "--exact",
                    "hook::respond::tests::a_panicking_programme_worker_writes_nothing_to_stderr",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(PANIC_CHILD_ENV, mode)
                .output()
                .expect("run the child");
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(output.status.success(), "{mode}: {stdout}\n{stderr}");
            assert!(
                stdout.contains("1 passed"),
                "{mode}: the child ran no test: {stdout}"
            );
            stderr
        };
        let quiet = run("worker");
        assert!(
            !quiet.contains("panicked"),
            "a worker's panic reached stderr: {quiet}"
        );
        // The control: the same panic on an unnamed scoped thread still
        // reaches the previous hook, so the child's stderr is really read.
        let control = run("unnamed");
        assert!(
            control.contains("panicked"),
            "the control printed nothing: {control}"
        );
    }

    // Zero: every existing test here predates the wait and expects an
    // immediate refusal at a cap. The wait itself gets its own settings
    // and its own tests, below.
    fn settings() -> HookAdmissionSettings {
        HookAdmissionSettings {
            binding_lease_secs: 120,
            dispatch_reserve_micros: greenlift_core::money::MicroUsd::ZERO,
            on_coordinator_unreachable: CoordinatorUnreachableBehavior::CarryOn,
            queue_wait_secs: 0,
        }
    }

    /// A short, real wait — long enough for a background thread to free a
    /// seat mid-poll, short enough that a test which exhausts it stays
    /// fast.
    fn waiting_settings(queue_wait_secs: u64) -> HookAdmissionSettings {
        HookAdmissionSettings {
            queue_wait_secs,
            ..settings()
        }
    }

    fn spawn_payload(session: &str, tool_use: &str) -> Vec<u8> {
        serde_json::json!({
            "hook_event_name": "PreToolUse",
            "session_id": session,
            "tool_name": "Agent",
            "tool_use_id": tool_use,
        })
        .to_string()
        .into_bytes()
    }

    /// A spawn made FROM INSIDE a subagent — the shape a nested `Agent`
    /// `PreToolUse` carries on Claude Code 2.1.283, `agent_id` naming the
    /// caller rather than being absent (`0004-PreToolUse.json`,
    /// `tests/fixtures/hooks/README.md`).
    fn nested_spawn_payload(session: &str, tool_use: &str, caller_agent: &str) -> Vec<u8> {
        serde_json::json!({
            "hook_event_name": "PreToolUse",
            "session_id": session,
            "tool_name": "Agent",
            "tool_use_id": tool_use,
            "agent_id": caller_agent,
        })
        .to_string()
        .into_bytes()
    }

    /// The spawn's own tool call returning, the way a real async launch
    /// does (`tests/fixtures/hooks/0009-PostToolUse.json`): at once, with
    /// the agent still running, naming the agent it launched. Same
    /// `tool_use_id` as the spawn, so the same derived dispatch id.
    fn launched_payload(session: &str, tool_use: &str, agent: &str) -> Vec<u8> {
        serde_json::json!({
            "hook_event_name": "PostToolUse",
            "session_id": session,
            "tool_name": "Agent",
            "tool_use_id": tool_use,
            "duration_ms": 8,
            "tool_response": {
                "isAsync": true,
                "status": "async_launched",
                "agentId": agent,
            },
        })
        .to_string()
        .into_bytes()
    }

    /// The agent's real end (`tests/fixtures/hooks/0010-SubagentStop.json`):
    /// it names the agent, and no tool call.
    fn stop_payload(session: &str, agent: &str) -> Vec<u8> {
        serde_json::json!({
            "hook_event_name": "SubagentStop",
            "session_id": session,
            "agent_id": agent,
            "agent_type": "general-purpose",
            "background_tasks": [],
        })
        .to_string()
        .into_bytes()
    }

    /// The first spawn of a session the coordinator has never heard of
    /// is admitted on its merits rather than refused for having no
    /// record: the hook derives and registers that session's own run
    /// and retries the admission once, silently, against a real
    /// coordinator that was never told about the session beforehand.
    #[test]
    fn a_spawn_in_an_unheard_of_session_registers_its_run_and_is_admitted_silently() {
        let gate = LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339);
        let payload = spawn_payload("session-unknown", "tool-1");
        let handled = handle(&payload, &settings(), &gate);
        assert_eq!(handled.answer, HookAnswer::Silent);
        assert!(matches!(
            handled.coordinator,
            Some(greenlift_admission::admission::Decision::Granted)
        ));
    }

    /// A coordinator that keeps answering `UnknownRun` — even after a
    /// registration — is retried at most once: exactly one
    /// registration, and the SECOND refusal is what reaches stdout, not
    /// a third attempt.
    #[test]
    fn the_retry_happens_at_most_once_per_firing() {
        struct AlwaysUnknownRun {
            inner: LocalGate,
            registrations: std::sync::atomic::AtomicUsize,
        }
        impl Gate for AlwaysUnknownRun {
            fn register_run(
                &self,
                registration: &RunRegistration,
            ) -> Result<(), greenlift_admission::admission::GateError> {
                self.registrations
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                self.inner.register_run(registration)
            }
            fn admit(
                &self,
                request: &DispatchRequest,
            ) -> Result<
                greenlift_admission::admission::Decision,
                greenlift_admission::admission::GateError,
            > {
                // Passed through so the inner state still sees the
                // request — the point of this stub is the ANSWER, not
                // starving the state underneath it — and its own answer
                // is dropped on purpose, because this gate exists to
                // answer `UnknownRun` however often it is asked.
                let _ = self.inner.admit(request);
                Ok(greenlift_admission::admission::Decision::Refused {
                    code: Refusal::UnknownRun,
                    detail: format!("run {} is not registered", request.run_id),
                })
            }
            fn bind(
                &self,
                _: &str,
                _: Option<&str>,
                _: Option<u32>,
            ) -> Result<
                greenlift_admission::admission::BindOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn heartbeat(
                &self,
                _: &str,
            ) -> Result<
                greenlift_admission::admission::HeartbeatStatus,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn mark_waiting(
                &self,
                _: &str,
            ) -> Result<
                greenlift_admission::admission::WaitOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn resume(
                &self,
                _: &str,
            ) -> Result<
                greenlift_admission::admission::ResumeOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn release(
                &self,
                _: &str,
            ) -> Result<
                greenlift_admission::admission::LifecycleOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn settle(
                &self,
                _: &str,
                _: Option<i64>,
            ) -> Result<
                greenlift_admission::admission::LifecycleOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn withdraw(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::WithdrawOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.withdraw(dispatch_id)
            }
            fn enforcement(&self) -> greenlift_admission::admission::Enforcement {
                greenlift_admission::admission::Enforcement::InProcess
            }
        }
        let gate = AlwaysUnknownRun {
            inner: LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339),
            registrations: std::sync::atomic::AtomicUsize::new(0),
        };
        let payload = spawn_payload("session-stubborn", "tool-1");
        let handled = handle(&payload, &settings(), &gate);
        assert_eq!(
            gate.registrations.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "must register at most once per firing"
        );
        let reason = match &handled.answer {
            HookAnswer::Refuse { refusal } => refusal.sentence(),
            other => panic!("expected a refusal, got {other:?}"),
        };
        assert!(reason.contains("is not registered"), "{reason}");
        let stdout = handled.answer.stdout_payload().expect("refusal on stdout");
        assert!(stdout.contains("is not registered"));
    }

    /// Which call an outage lands on. Not a flag: the two cases are
    /// different moments in the same sequence, and the answer the hook
    /// must give is the same for both — which is the point.
    #[derive(Clone, Copy)]
    enum OutageAt {
        /// The very first `admit`: nothing is known yet.
        FirstAdmit,
        /// `admit` answered `UnknownRun`, and the coordinator went away
        /// before the registration that answer prompts.
        Registration,
    }

    struct Unreachable {
        at: OutageAt,
        registrations: std::sync::atomic::AtomicUsize,
    }

    impl Unreachable {
        fn unavailable<T>(
            operation: &'static str,
        ) -> Result<T, greenlift_admission::admission::GateError> {
            Err(greenlift_admission::admission::GateError::Unavailable {
                operation,
                socket: "test".into(),
                cause: Box::new(std::io::Error::other("no daemon")),
            })
        }
    }

    impl Gate for Unreachable {
        fn register_run(
            &self,
            _: &RunRegistration,
        ) -> Result<(), greenlift_admission::admission::GateError> {
            self.registrations
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            match self.at {
                OutageAt::FirstAdmit => Ok(()),
                OutageAt::Registration => Self::unavailable("register_run"),
            }
        }
        fn admit(
            &self,
            request: &DispatchRequest,
        ) -> Result<
            greenlift_admission::admission::Decision,
            greenlift_admission::admission::GateError,
        > {
            match self.at {
                OutageAt::FirstAdmit => Self::unavailable("admit"),
                OutageAt::Registration => Ok(greenlift_admission::admission::Decision::Refused {
                    code: Refusal::UnknownRun,
                    detail: format!("run {} is not registered", request.run_id),
                }),
            }
        }
        fn bind(
            &self,
            _: &str,
            _: Option<&str>,
            _: Option<u32>,
        ) -> Result<
            greenlift_admission::admission::BindOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn heartbeat(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::HeartbeatStatus,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn mark_waiting(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::WaitOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn resume(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::ResumeOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn release(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::LifecycleOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn settle(
            &self,
            _: &str,
            _: Option<i64>,
        ) -> Result<
            greenlift_admission::admission::LifecycleOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        /// Answered rather than `unreachable!()`, and the difference
        /// matters: the refusal path calls `withdraw`, so a panicking
        /// stub here would be caught by `handle`'s `catch_unwind` and
        /// turned into `Silent` — which is what these tests assert, so
        /// they would pass for a reason that has nothing to do with the
        /// behaviour under test. A down coordinator cannot take a
        /// withdrawal either, so this is also what really happens.
        fn withdraw(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::WithdrawOutcome,
            greenlift_admission::admission::GateError,
        > {
            Self::unavailable("withdraw")
        }
        fn enforcement(&self) -> greenlift_admission::admission::Enforcement {
            greenlift_admission::admission::Enforcement::InProcess
        }
    }
    /// A coordinator that cannot be reached at all is never registered
    /// against: `admit` returning an outage keeps today's behaviour
    /// (silent under `carry_on`) and attempts no registration.
    #[test]
    fn an_unreachable_coordinator_is_never_registered_against() {
        let gate = Unreachable {
            at: OutageAt::FirstAdmit,
            registrations: std::sync::atomic::AtomicUsize::new(0),
        };
        let handled = handle(&spawn_payload("session-down", "tool-1"), &settings(), &gate);
        assert_eq!(handled.answer, HookAnswer::Silent);
        assert_eq!(handled.coordinator, None);
        assert_eq!(
            gate.registrations.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "an unreachable coordinator must not be registered against"
        );
    }

    /// an-t28, a named gap: a spawn admitted under `carry_on` with no
    /// coordinator books nothing to the shared counter, from its spawn to its
    /// end, even with a reservation set. It misses the ledger too, so the
    /// counter-versus-ledger check is not skewed; the journal marks it
    /// (`silent` with no coordinator answer). FALSIFY: book the reservation
    /// to the counter on this path and `spent` is no longer zero.
    #[test]
    fn a_carry_on_spawn_with_no_coordinator_is_metered_nowhere() {
        let fake = crate::shared_state::fake::FakeState::new();
        let claims = SharedClaims {
            state: std::sync::Arc::new(fake.clone()),
            warning: None,
        };
        let gate = Unreachable {
            at: OutageAt::FirstAdmit,
            registrations: std::sync::atomic::AtomicUsize::new(0),
        };
        let settings = HookAdmissionSettings {
            dispatch_reserve_micros: greenlift_core::money::MicroUsd::from_micros(500),
            ..settings()
        };
        let payload = spawn_payload("session-unmetered", "tool-1");
        let spawned = super::handle(&payload, &settings, &gate, &claims);
        assert_eq!(spawned.answer, HookAnswer::Silent);
        let entry = journal_entry(&payload, &spawned);
        assert_eq!(entry["decision"], "silent");
        assert_eq!(entry["coordinator_debug"], serde_json::Value::Null);
        let stopped = super::handle(
            &stop_payload("session-unmetered", "agent-1"),
            &settings,
            &gate,
            &claims,
        );
        assert_eq!(stopped.answer, HookAnswer::Silent);
        assert_eq!(fake.spent().to_micros(), 0, "the counter books nothing");
    }

    /// An outage that arrives BETWEEN the first answer and the
    /// registration it prompts is still an outage, and is answered like
    /// one: silent under `carry_on`. Folding it into the stored
    /// `UnknownRun` instead would tell the session to restart itself over
    /// a coordinator that is merely down, and would take the choice
    /// `on_coordinator_unreachable` exists to make away from the machine
    /// that configured it.
    #[test]
    fn a_coordinator_that_dies_during_registration_is_an_outage_not_an_unknown_run() {
        let gate = Unreachable {
            at: OutageAt::Registration,
            registrations: std::sync::atomic::AtomicUsize::new(0),
        };
        let handled = handle(
            &spawn_payload("session-dying", "tool-1"),
            &settings(),
            &gate,
        );
        assert_eq!(
            handled.answer,
            HookAnswer::Silent,
            "carry_on answers an outage with silence, whenever in the sequence it lands"
        );
        assert_eq!(
            handled.coordinator, None,
            "and records that the coordinator could not be reached, not a refusal it gave"
        );
        assert_eq!(
            gate.registrations.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "the registration was attempted exactly once before the outage was seen"
        );
    }

    /// Registering cannot resurrect a cancelled run: the hook only ever
    /// registers the run id it derives from the session in hand, so a
    /// run cancelled after registration stays refused as cancelled
    /// rather than coming back to life on the next spawn's retry.
    #[test]
    fn a_cancelled_run_stays_refused_after_a_registration() {
        let gate = LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339);
        let session = SessionId::new("session-cancelled");
        let run_id = ids::derive_run_id(&session);
        gate.register_run(&RunRegistration {
            run_id: run_id.as_str().to_string(),
            session_id: session.as_str().to_string(),
            budget_micros: None,
            max_agents: None,
            max_depth: None,
        })
        .expect("register");
        gate.cancel_run(run_id.as_str());
        let payload = spawn_payload(session.as_str(), "tool-1");
        let handled = handle(&payload, &settings(), &gate);
        match &handled.answer {
            HookAnswer::Refuse { refusal } => {
                assert!(
                    refusal.sentence().contains("cancelled"),
                    "{}",
                    refusal.sentence()
                )
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
        assert!(matches!(
            handled.coordinator,
            Some(greenlift_admission::admission::Decision::Refused {
                code: Refusal::RunCancelled,
                ..
            })
        ));
    }

    /// The other side of that answer, and the reason the test above is
    /// named for a registration rather than for a cancellation that
    /// holds: a cancelled run with nothing outstanding is REAPED at the
    /// next reconcile, and afterwards the derived run id is simply
    /// unknown — indistinguishable, to a hook, from a session it has
    /// never seen, which is exactly the state that makes it register the
    /// run and be admitted. So `relais cancel` on a session's own run
    /// stops its spawns for as long as the coordinator remembers it and
    /// no longer; README and SPEC §23 say so in those terms.
    ///
    /// Driven against `AdmissionState` directly because the reap belongs
    /// to reconciliation, which no gate exposes — but the fact is about
    /// the hook, so it is recorded here beside the answer it undoes.
    #[test]
    fn a_reaped_cancellation_leaves_the_run_unknown_again() {
        use greenlift_admission::admission::AdmissionState;
        use std::time::{Duration, Instant};

        let session = SessionId::new("session-reaped");
        let run_id = ids::derive_run_id(&session);
        let start = Instant::now();
        let mut state = AdmissionState::new(ConcurrencyLimits::default());
        state.register_run(
            &RunRegistration {
                run_id: run_id.as_str().to_string(),
                session_id: session.as_str().to_string(),
                budget_micros: None,
                max_agents: None,
                max_depth: None,
            },
            start,
        );
        let _signals = state.cancel_run(run_id.as_str(), start);

        let request = |tool_use: &str| DispatchRequest {
            dispatch_id: ids::derive_dispatch_id(&session, &ToolUseId::new(tool_use))
                .as_str()
                .to_string(),
            run_id: run_id.as_str().to_string(),
            session_id: session.as_str().to_string(),
            parent_dispatch: None,
            depth: 0,
            resource: ResourceClass::ModelWork,
            reserve_micros: 0,
            source: DispatchSource::HookAdmitted,
            caller_agent_id: None,
            weight: 1,
            disk: None,
        };

        assert!(
            matches!(
                state.request(&request("tool-1"), start),
                Decision::Refused {
                    code: Refusal::RunCancelled,
                    ..
                }
            ),
            "while the coordinator remembers the cancellation, it refuses"
        );

        // One reconcile later the terminal run is gone, and with it every
        // trace of the cancellation.
        state.reconcile(start + Duration::from_secs(1), &|_| true);
        assert!(
            matches!(
                state.request(&request("tool-2"), start + Duration::from_secs(1)),
                Decision::Refused {
                    code: Refusal::UnknownRun,
                    ..
                }
            ),
            "after the reap the run is unknown, which is what the hook then registers afresh"
        );
    }

    /// A machine whose per-session agent cap is small enough to bind:
    /// the first N spawns of one session are silent, and the (N+1)th is
    /// refused with a message that names the limit and a remedy — never
    /// `UnknownRun`, which would prove nothing about the cap itself.
    #[test]
    fn a_cap_is_observed_refusing_a_spawn_through_the_command() {
        let limits = ConcurrencyLimits {
            max_active_agents_per_session: Some(2),
            ..ConcurrencyLimits::default()
        };
        let gate = LocalGate::new(limits, greenlift_ledger::now_rfc3339);
        let session = "session-capped";
        for tool_use in ["tool-1", "tool-2"] {
            let payload = spawn_payload(session, tool_use);
            let handled = handle(&payload, &settings(), &gate);
            assert_eq!(
                handled.answer,
                HookAnswer::Silent,
                "spawn {tool_use} should be under the cap"
            );
        }
        let payload = spawn_payload(session, "tool-3");
        let handled = handle(&payload, &settings(), &gate);
        let reason = match &handled.answer {
            HookAnswer::Refuse { refusal } => refusal.sentence(),
            other => panic!("expected the capped spawn to be refused, got {other:?}"),
        };
        assert!(
            !reason.contains("is not registered"),
            "the cap refusal must not be UnknownRun: {reason}"
        );
        assert!(
            reason.contains("limit") || reason.contains("queued"),
            "the refusal must name the cap: {reason}"
        );
    }

    /// What makes that cap a cap on RUNNING agents: a seat is held from
    /// the spawn until the AGENT stops, and the tool call returning in
    /// between frees nothing. A real async launch returns its
    /// `PostToolUse` ~100ms after the spawn while the agent runs on, so
    /// the assertion that matters here is the refusal AFTER both
    /// `PostToolUse`s: release-on-`PostToolUse` passes every other line
    /// of this test and fails exactly that one — the cap would have
    /// stopped binding the moment each agent launched.
    #[test]
    fn a_seat_is_held_until_its_agent_stops_not_until_its_call_returns() {
        let limits = ConcurrencyLimits {
            max_active_agents_per_session: Some(2),
            ..ConcurrencyLimits::default()
        };
        let gate = LocalGate::new(limits, greenlift_ledger::now_rfc3339);
        let session = "session-freed";
        for (tool_use, agent) in [("tool-1", "agent-1"), ("tool-2", "agent-2")] {
            assert_eq!(
                handle(&spawn_payload(session, tool_use), &settings(), &gate).answer,
                HookAnswer::Silent,
                "spawn {tool_use} is under the cap"
            );
            // The call returns at launch, naming the agent it launched.
            assert_eq!(
                handle(
                    &launched_payload(session, tool_use, agent),
                    &settings(),
                    &gate
                )
                .answer,
                HookAnswer::Silent,
                "the return of a call is never refused"
            );
        }
        assert!(
            matches!(
                handle(&spawn_payload(session, "tool-3"), &settings(), &gate).answer,
                HookAnswer::Refuse { .. }
            ),
            "both calls have returned but both agents still run: the third spawn is over the cap"
        );

        // agent-1 ends. Its `SubagentStop` names no tool call; the seat is
        // found through the binding its `PostToolUse` made.
        let stopped = handle(&stop_payload(session, "agent-1"), &settings(), &gate);
        assert_eq!(
            stopped.answer,
            HookAnswer::Silent,
            "an agent's end is never refused"
        );

        assert_eq!(
            handle(&spawn_payload(session, "tool-4"), &settings(), &gate).answer,
            HookAnswer::Silent,
            "with the stopped agent's seat given back, the next spawn is admitted"
        );
    }

    /// A synchronous spawn's `SubagentStop` arrives BEFORE its own
    /// `PostToolUse` (`tests/fixtures/hooks-concurrent`), so when the
    /// stop fires nothing is bound to its agent yet. The seat is still
    /// given back — by the bind that follows — rather than held until the
    /// lease lapses.
    #[test]
    fn an_agent_that_stops_before_its_call_returns_still_gives_its_seat_back() {
        let limits = ConcurrencyLimits {
            max_active_agents_per_session: Some(1),
            ..ConcurrencyLimits::default()
        };
        let gate = LocalGate::new(limits, greenlift_ledger::now_rfc3339);
        let session = "session-sync";
        assert_eq!(
            handle(&spawn_payload(session, "tool-1"), &settings(), &gate).answer,
            HookAnswer::Silent
        );
        handle(&stop_payload(session, "agent-1"), &settings(), &gate);
        handle(
            &launched_payload(session, "tool-1", "agent-1"),
            &settings(),
            &gate,
        );
        assert_eq!(
            handle(&spawn_payload(session, "tool-2"), &settings(), &gate).answer,
            HookAnswer::Silent,
            "the agent is over, whichever of its two ends arrived first"
        );
    }

    /// The wiring this module owns: a `PreToolUse`'s `agent_id` — absent
    /// on a top-level spawn, present on one made from inside a subagent
    /// (`hook::event::AgentToolCall::caller_agent_id`) — reaches the
    /// `DispatchRequest` the coordinator resolves against, rather than
    /// being dropped on the way as `parent_dispatch: None` used to mean
    /// "not knowable here" for every hook-admitted request. What the
    /// coordinator DOES with a resolved caller is `admission::mod`'s own
    /// tests (`a_nested_spawn_naming_a_bound_caller_...`); this one is
    /// about the one field this module is responsible for setting.
    #[test]
    fn a_nested_spawns_caller_agent_id_reaches_the_dispatch_request() {
        struct CapturingGate {
            inner: LocalGate,
            last_caller_agent_id: std::sync::Mutex<Option<Option<String>>>,
        }
        impl Gate for CapturingGate {
            fn register_run(
                &self,
                registration: &RunRegistration,
            ) -> Result<(), greenlift_admission::admission::GateError> {
                self.inner.register_run(registration)
            }
            fn admit(
                &self,
                request: &DispatchRequest,
            ) -> Result<
                greenlift_admission::admission::Decision,
                greenlift_admission::admission::GateError,
            > {
                *self.last_caller_agent_id.lock().unwrap() = Some(request.caller_agent_id.clone());
                self.inner.admit(request)
            }
            fn bind(
                &self,
                dispatch_id: &str,
                agent_id: Option<&str>,
                pid: Option<u32>,
            ) -> Result<
                greenlift_admission::admission::BindOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.bind(dispatch_id, agent_id, pid)
            }
            fn heartbeat(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::HeartbeatStatus,
                greenlift_admission::admission::GateError,
            > {
                self.inner.heartbeat(dispatch_id)
            }
            fn mark_waiting(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::WaitOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.mark_waiting(dispatch_id)
            }
            fn resume(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::ResumeOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.resume(dispatch_id)
            }
            fn release(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::LifecycleOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.release(dispatch_id)
            }
            fn settle(
                &self,
                dispatch_id: &str,
                spent_micros: Option<i64>,
            ) -> Result<
                greenlift_admission::admission::LifecycleOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.settle(dispatch_id, spent_micros)
            }
            fn withdraw(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::WithdrawOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.withdraw(dispatch_id)
            }
            fn enforcement(&self) -> greenlift_admission::admission::Enforcement {
                self.inner.enforcement()
            }
        }
        let gate = CapturingGate {
            inner: LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339),
            last_caller_agent_id: std::sync::Mutex::new(None),
        };
        handle(&spawn_payload("session-a", "tool-top"), &settings(), &gate);
        assert_eq!(
            *gate.last_caller_agent_id.lock().unwrap(),
            Some(None),
            "a top-level spawn's payload carries no agent_id and reports no caller"
        );

        handle(
            &nested_spawn_payload("session-a", "tool-nested", "caller-agent-1"),
            &settings(),
            &gate,
        );
        assert_eq!(
            *gate.last_caller_agent_id.lock().unwrap(),
            Some(Some("caller-agent-1".to_string())),
            "a nested spawn's payload names its caller, and this module forwards it"
        );
    }

    /// A `PostToolUseFailure` launched nothing and names no agent: it
    /// binds nothing and releases nothing, so the seat stays held (until
    /// the unbound dispatch lapses) rather than the cap under-counting.
    #[test]
    fn a_post_tool_use_failure_gives_nothing_back() {
        let limits = ConcurrencyLimits {
            max_active_agents_per_session: Some(1),
            ..ConcurrencyLimits::default()
        };
        let gate = LocalGate::new(limits, greenlift_ledger::now_rfc3339);
        let session = "session-failed";
        assert_eq!(
            handle(&spawn_payload(session, "tool-1"), &settings(), &gate).answer,
            HookAnswer::Silent
        );
        let failure = serde_json::json!({
            "hook_event_name": "PostToolUseFailure",
            "session_id": session,
            "tool_name": "Agent",
            "tool_use_id": "tool-1",
        })
        .to_string()
        .into_bytes();
        assert_eq!(
            handle(&failure, &settings(), &gate).answer,
            HookAnswer::Silent
        );
        assert!(matches!(
            handle(&spawn_payload(session, "tool-2"), &settings(), &gate).answer,
            HookAnswer::Refuse { .. }
        ));
    }

    /// A registered run with room grants, and `decide` renders that as
    /// silence: no stdout payload at all.
    #[test]
    fn a_registered_run_with_room_is_silent() {
        let gate = LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339);
        let session = SessionId::new("session-granted");
        let run_id = ids::derive_run_id(&session);
        gate.register_run(&RunRegistration {
            run_id: run_id.as_str().to_string(),
            session_id: session.as_str().to_string(),
            budget_micros: None,
            max_agents: None,
            max_depth: None,
        })
        .expect("register");
        let payload = spawn_payload(session.as_str(), "tool-2");
        let handled = handle(&payload, &settings(), &gate);
        assert_eq!(handled.answer, HookAnswer::Silent);
        assert_eq!(handled.answer.stdout_payload(), None);
        assert!(matches!(
            handled.coordinator,
            Some(greenlift_admission::admission::Decision::Granted)
        ));
    }

    /// The refusal path calls `withdraw` for the dispatch it asked
    /// about, so a spawn relais refuses is never left holding whatever
    /// its own request reserved — the property SPEC §23 exists to
    /// guard, proven through the command's own wiring rather than by
    /// inspecting admission state directly.
    #[test]
    fn a_refusal_withdraws_the_dispatch_it_asked_about() {
        struct CountingWithdraw {
            inner: LocalGate,
            withdrawals: std::sync::atomic::AtomicUsize,
        }
        impl Gate for CountingWithdraw {
            fn register_run(
                &self,
                registration: &RunRegistration,
            ) -> Result<(), greenlift_admission::admission::GateError> {
                self.inner.register_run(registration)
            }
            fn admit(
                &self,
                request: &DispatchRequest,
            ) -> Result<
                greenlift_admission::admission::Decision,
                greenlift_admission::admission::GateError,
            > {
                self.inner.admit(request)
            }
            fn bind(
                &self,
                dispatch_id: &str,
                agent_id: Option<&str>,
                pid: Option<u32>,
            ) -> Result<
                greenlift_admission::admission::BindOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.bind(dispatch_id, agent_id, pid)
            }
            fn heartbeat(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::HeartbeatStatus,
                greenlift_admission::admission::GateError,
            > {
                self.inner.heartbeat(dispatch_id)
            }
            fn mark_waiting(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::WaitOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.mark_waiting(dispatch_id)
            }
            fn resume(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::ResumeOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.resume(dispatch_id)
            }
            fn release(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::LifecycleOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.release(dispatch_id)
            }
            fn settle(
                &self,
                dispatch_id: &str,
                spent_micros: Option<i64>,
            ) -> Result<
                greenlift_admission::admission::LifecycleOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.inner.settle(dispatch_id, spent_micros)
            }
            fn withdraw(
                &self,
                dispatch_id: &str,
            ) -> Result<
                greenlift_admission::admission::WithdrawOutcome,
                greenlift_admission::admission::GateError,
            > {
                self.withdrawals
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                self.inner.withdraw(dispatch_id)
            }
            fn enforcement(&self) -> greenlift_admission::admission::Enforcement {
                self.inner.enforcement()
            }
        }
        let gate = CountingWithdraw {
            inner: LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339),
            withdrawals: std::sync::atomic::AtomicUsize::new(0),
        };
        // Registered, then cancelled: the auto-registration this module
        // now does only fires on `UnknownRun`, so a cancelled run's
        // refusal is reached directly, on the first `admit`, and still
        // has to be withdrawn.
        let session = SessionId::new("session-refused");
        let run_id = ids::derive_run_id(&session);
        gate.register_run(&RunRegistration {
            run_id: run_id.as_str().to_string(),
            session_id: session.as_str().to_string(),
            budget_micros: None,
            max_agents: None,
            max_depth: None,
        })
        .expect("register");
        gate.inner.cancel_run(run_id.as_str());
        let payload = spawn_payload(session.as_str(), "tool-3");
        let handled = handle(&payload, &settings(), &gate);
        assert!(matches!(handled.answer, HookAnswer::Refuse { .. }));
        assert_eq!(
            gate.withdrawals.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "the refusal path must withdraw the dispatch it asked about"
        );
    }

    /// A gate that fails the test if it is consulted at all — the way
    /// "this path must not reach the coordinator" is asserted, since a
    /// seat reserved on a path with no later release leaks silently.
    /// Shared: three copies differing only in this comment drift apart,
    /// and a `Gate` method added later would want editing three times.
    struct PanicsIfAsked;
    impl Gate for PanicsIfAsked {
        fn register_run(
            &self,
            _: &RunRegistration,
        ) -> Result<(), greenlift_admission::admission::GateError> {
            unreachable!()
        }
        fn admit(
            &self,
            _: &DispatchRequest,
        ) -> Result<
            greenlift_admission::admission::Decision,
            greenlift_admission::admission::GateError,
        > {
            panic!("must not be asked")
        }
        fn bind(
            &self,
            _: &str,
            _: Option<&str>,
            _: Option<u32>,
        ) -> Result<
            greenlift_admission::admission::BindOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn heartbeat(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::HeartbeatStatus,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn mark_waiting(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::WaitOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn resume(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::ResumeOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn release(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::LifecycleOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn settle(
            &self,
            _: &str,
            _: Option<i64>,
        ) -> Result<
            greenlift_admission::admission::LifecycleOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn withdraw(
            &self,
            _: &str,
        ) -> Result<
            greenlift_admission::admission::WithdrawOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn bind_agent_lease(
            &self,
            _: &str,
            _: &str,
            _: &Provenance,
        ) -> Result<
            greenlift_admission::admission::BindOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn settle_by_agent(
            &self,
            _: &str,
            _: &str,
            _: Option<i64>,
        ) -> Result<
            greenlift_admission::admission::AgentSettleOutcome,
            greenlift_admission::admission::GateError,
        > {
            unreachable!()
        }
        fn enforcement(&self) -> greenlift_admission::admission::Enforcement {
            greenlift_admission::admission::Enforcement::InProcess
        }
    }

    /// A `PostToolUse` that names no launched agent, and a
    /// `PostToolUseFailure`, never reach the coordinator at all: there
    /// is nothing to admit (asking about a phase `decide` never refuses
    /// would reserve a seat nothing later gives back) and no agent to
    /// bind. The event is asserted too — `handle` turns a panic into
    /// `NotOurs`, so without it a gate that WAS asked would pass here.
    #[test]
    fn a_post_naming_no_agent_never_asks_the_coordinator() {
        for event_name in ["PostToolUse", "PostToolUseFailure"] {
            let payload = serde_json::json!({
                "hook_event_name": event_name,
                "session_id": "session-x",
                "tool_name": "Agent",
                "tool_use_id": "tool-4",
            })
            .to_string()
            .into_bytes();
            let handled = handle(&payload, &settings(), &PanicsIfAsked);
            assert!(
                matches!(handled.event, HookEvent::AgentToolCall(_)),
                "{event_name}: the gate was asked, and the panic was caught"
            );
            assert_eq!(handled.answer, HookAnswer::Silent);
            assert_eq!(handled.coordinator, None);
        }
    }

    /// A payload that is not JSON never reaches the coordinator and
    /// answers silent — the same "not ours" path `decide` already
    /// covers, exercised here through the wiring.
    #[test]
    fn a_non_json_payload_is_silent_and_unasked() {
        let handled = handle(b"not json at all {{{", &settings(), &PanicsIfAsked);
        assert_eq!(handled.answer, HookAnswer::Silent);
        assert_eq!(handled.event, HookEvent::NotOurs);
    }

    /// A panic anywhere inside `handle_inner` — here, inside the gate
    /// it was handed — never escapes `handle`: the hook this backs
    /// cannot leave the tool call it was watching unanswered.
    #[test]
    fn a_panicking_gate_still_answers_silent_rather_than_unwinding() {
        struct PanickingGate;
        impl Gate for PanickingGate {
            fn register_run(
                &self,
                _: &RunRegistration,
            ) -> Result<(), greenlift_admission::admission::GateError> {
                unreachable!()
            }
            fn admit(
                &self,
                _: &DispatchRequest,
            ) -> Result<
                greenlift_admission::admission::Decision,
                greenlift_admission::admission::GateError,
            > {
                panic!("the coordinator connection panicked")
            }
            fn bind(
                &self,
                _: &str,
                _: Option<&str>,
                _: Option<u32>,
            ) -> Result<
                greenlift_admission::admission::BindOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn heartbeat(
                &self,
                _: &str,
            ) -> Result<
                greenlift_admission::admission::HeartbeatStatus,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn mark_waiting(
                &self,
                _: &str,
            ) -> Result<
                greenlift_admission::admission::WaitOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn resume(
                &self,
                _: &str,
            ) -> Result<
                greenlift_admission::admission::ResumeOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn release(
                &self,
                _: &str,
            ) -> Result<
                greenlift_admission::admission::LifecycleOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn settle(
                &self,
                _: &str,
                _: Option<i64>,
            ) -> Result<
                greenlift_admission::admission::LifecycleOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn withdraw(
                &self,
                _: &str,
            ) -> Result<
                greenlift_admission::admission::WithdrawOutcome,
                greenlift_admission::admission::GateError,
            > {
                unreachable!()
            }
            fn enforcement(&self) -> greenlift_admission::admission::Enforcement {
                greenlift_admission::admission::Enforcement::InProcess
            }
        }
        let payload = spawn_payload("session-panics", "tool-5");
        let handled = handle(&payload, &settings(), &PanickingGate);
        assert_eq!(handled.answer, HookAnswer::Silent);
    }

    #[test]
    fn journal_entry_carries_the_raw_payload_and_the_decision() {
        use super::super::decide::{Refusal, RefusalRule};

        let payload = spawn_payload("session-j", "tool-j");
        let refusal = Refusal {
            rule: RefusalRule::Admission(greenlift_admission::admission::Refusal::UnknownRun),
            reason: "run r1 is not registered".into(),
            remedy: "restart the session that started it".into(),
        };
        let handled = Handled {
            event: event::parse(&payload),
            coordinator: Some(greenlift_admission::admission::Decision::Refused {
                code: greenlift_admission::admission::Refusal::UnknownRun,
                detail: "run r1 is not registered".into(),
            }),
            answer: HookAnswer::Refuse {
                refusal: refusal.clone(),
            },
            waited: Duration::ZERO,
            gather: Gather::NotAsked,
        };
        let entry = journal_entry(&payload, &handled);
        assert_eq!(entry["decision"], "refuse");
        // The journalled reason must be exactly what `stdout_payload`
        // tells the session, not a paraphrase of it.
        assert_eq!(
            entry["reason"].as_str().expect("reason"),
            refusal.sentence()
        );
        assert!(entry["reason"]
            .as_str()
            .expect("reason")
            .contains("not registered"));
        // The rule and availability the criteria asks for: present on a
        // refusal, and naming the admission code that actually fired.
        assert_eq!(entry["rule"], "admission_unknown_run");
        assert_eq!(entry["availability"], "decided");
        assert_eq!(entry["payload"]["session_id"], "session-j");
        assert!(entry["recorded_at"].as_str().is_some());
        assert_eq!(entry["waited_ms"], 0);
        assert_eq!(entry["outcome"], "immediate");
    }

    #[test]
    fn journal_entry_falls_back_to_a_lossy_string_for_non_json_payloads() {
        let handled = Handled {
            event: HookEvent::NotOurs,
            coordinator: None,
            answer: HookAnswer::Silent,
            waited: Duration::ZERO,
            gather: Gather::NotAsked,
        };
        let entry = journal_entry(b"not json {{{", &handled);
        assert_eq!(entry["payload"], "not json {{{");
        assert_eq!(entry["decision"], "silent");
        assert!(entry["reason"].is_null());
    }

    /// A firing that waited and was then admitted is journalled as
    /// `admitted_after_waiting`, distinct from a firing that waited and
    /// was refused: without the two being told apart in the record,
    /// backpressure and stalling look identical in the only place either
    /// one is visible.
    #[test]
    fn journal_entry_distinguishes_admitted_after_waiting_from_refused_after_waiting() {
        let payload = spawn_payload("session-wait", "tool-wait");
        let admitted = Handled {
            event: event::parse(&payload),
            coordinator: Some(greenlift_admission::admission::Decision::Granted),
            answer: HookAnswer::Silent,
            waited: Duration::from_millis(900),
            gather: Gather::NotAsked,
        };
        let entry = journal_entry(&payload, &admitted);
        assert_eq!(entry["waited_ms"], 900);
        assert_eq!(entry["outcome"], "admitted_after_waiting");

        let refused = Handled {
            event: event::parse(&payload),
            coordinator: Some(greenlift_admission::admission::Decision::Queued { position: 1 }),
            answer: HookAnswer::Refuse {
                refusal: super::super::decide::Refusal {
                    rule: super::super::decide::RefusalRule::QueueTimeout,
                    reason: "relais waited 2.0s for a seat before giving up".into(),
                    remedy: "retry when a running agent finishes".into(),
                },
            },
            waited: Duration::from_secs(2),
            gather: Gather::NotAsked,
        };
        let entry = journal_entry(&payload, &refused);
        assert_eq!(entry["waited_ms"], 2_000);
        assert_eq!(entry["outcome"], "refused_after_waiting");
    }

    #[cfg(unix)]
    #[test]
    fn append_journal_creates_an_owner_only_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("hook-journal");
        let path = dir.join("hook_journal.jsonl");
        let entry = serde_json::json!({"a": 1});
        append_journal(&path, &entry).expect("append");
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "journal must be owner-only");
        let text = std::fs::read_to_string(&path).expect("read");
        assert_eq!(text.trim(), entry.to_string());

        // A second firing appends a second line rather than truncating,
        // and the file stays owner-only.
        let second = serde_json::json!({"a": 2});
        append_journal(&path, &second).expect("append");
        let text = std::fs::read_to_string(&path).expect("read");
        assert_eq!(text.lines().count(), 2);
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    // The test above calls `append_journal` sequentially, one write
    // fully finished before the next starts, so it could never observe
    // two firings landing at the same instant — which is exactly how the
    // interleaved-write bug reached a real session (issue #78: two
    // spawns whose firings collided wrote two lines that were not JSON).
    // This test instead fires many threads at the same file concurrently,
    // the way two hooks racing actually do.
    //
    // Confirmed red before it was trusted: with the body restored to
    // `writeln!(file, "{entry}")` this failed on five runs out of five.
    // A concurrency test that has only ever been seen green proves
    // nothing about the race it claims to cover.
    //
    // Not gated to unix: the Windows arm opens the same file with
    // `append(true)` and `FILE_APPEND_DATA` is per-write atomic in the
    // same way, so the race — and this regression — belong to both
    // platforms. Nothing in the body is platform-specific, unlike the
    // permission-mode test above.
    #[test]
    fn append_journal_survives_concurrent_writers() {
        let dir = greenlift_core::test_support::temp_dir("hook-journal-concurrent");
        let path = dir.join("hook_journal.jsonl");
        const THREADS: usize = 8;
        const PER_THREAD: usize = 50;
        std::thread::scope(|scope| {
            for thread_id in 0..THREADS {
                let path = &path;
                scope.spawn(move || {
                    for i in 0..PER_THREAD {
                        let entry = serde_json::json!({"thread": thread_id, "i": i});
                        append_journal(path, &entry).expect("append");
                    }
                });
            }
        });
        let text = std::fs::read_to_string(&path).expect("read");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines.len(),
            THREADS * PER_THREAD,
            "every write must land as its own line"
        );
        for line in lines {
            serde_json::from_str::<serde_json::Value>(line)
                .unwrap_or_else(|err| panic!("line is not valid JSON: {err}: {line:?}"));
        }
    }

    fn journal_entry_of(thread: usize, i: usize) -> serde_json::Value {
        serde_json::json!({"thread": thread, "i": i})
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777
    }

    #[cfg(unix)]
    #[test]
    fn a_journal_past_its_cap_is_renamed_and_both_files_are_owner_only() {
        let dir = greenlift_core::test_support::temp_dir("journal-rotate");
        let path = dir.join("hook_journal.jsonl");
        let rotated = dir.join("hook_journal.jsonl.1");
        for i in 0..20 {
            append_journal_capped(&path, &journal_entry_of(0, i), 100).expect("append");
            if rotated.exists() {
                break;
            }
        }
        assert!(rotated.exists(), "the journal went past its cap");
        assert!(!path.exists(), "the rename leaves no live file yet");
        append_journal_capped(&path, &journal_entry_of(0, 99), 100).expect("append");
        assert_eq!(mode_of(&path), 0o600);
        assert_eq!(mode_of(&rotated), 0o600);
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    #[cfg(unix)]
    #[test]
    fn eight_threads_across_one_rotation_lose_no_line() {
        let dir = greenlift_core::test_support::temp_dir("journal-rotate-threads");
        let path = dir.join("hook_journal.jsonl");
        std::thread::scope(|scope| {
            for thread_id in 0..8 {
                let path = &path;
                scope.spawn(move || {
                    for i in 0..50 {
                        append_journal_capped(path, &journal_entry_of(thread_id, i), 5000)
                            .expect("append");
                    }
                });
            }
        });
        let mut lines = 0;
        for file in [path.clone(), dir.join("hook_journal.jsonl.1")] {
            for line in std::fs::read_to_string(&file).expect("read").lines() {
                serde_json::from_str::<serde_json::Value>(line)
                    .unwrap_or_else(|err| panic!("not JSON: {err}: {line:?}"));
                lines += 1;
            }
        }
        assert_eq!(lines, 400);
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    #[cfg(unix)]
    #[test]
    fn a_held_rotation_lock_skips_the_rotation_and_the_append_lands() {
        let dir = greenlift_core::test_support::temp_dir("journal-rotate-held");
        let path = dir.join("hook_journal.jsonl");
        let _held =
            greenlift_core::procs::LockFile::try_acquire(&dir.join("hook_journal.jsonl.lock"))
                .expect("acquire")
                .expect("free");
        for i in 0..10 {
            append_journal_capped(&path, &journal_entry_of(0, i), 50).expect("append");
        }
        assert!(!dir.join("hook_journal.jsonl.1").exists());
        assert_eq!(
            std::fs::read_to_string(&path)
                .expect("read")
                .lines()
                .count(),
            10
        );
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    #[cfg(unix)]
    #[test]
    fn a_writer_that_opened_before_a_rename_lands_its_line_in_the_rotated_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("journal-stale-fd");
        let path = dir.join("hook_journal.jsonl");
        std::fs::write(&path, b"old\n").expect("write");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("mode");
        let mut file = open_owner_only(&path).expect("open");
        let rotated = dir.join("hook_journal.jsonl.1");
        std::fs::rename(&path, &rotated).expect("rotate");
        file.write_all(b"late\n").expect("write");
        assert_eq!(mode_of(&rotated), 0o600);
        assert_eq!(
            std::fs::read_to_string(&rotated).expect("read"),
            "old\nlate\n"
        );
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    #[cfg(unix)]
    #[test]
    fn an_oversized_journal_is_rotated_twice_and_stays_under_twice_the_cap() {
        let dir = greenlift_core::test_support::temp_dir("journal-rotate-twice");
        let path = dir.join("hook_journal.jsonl");
        let rotated = dir.join("hook_journal.jsonl.1");
        let cap = 200;
        std::fs::write(&path, vec![b'x'; 300]).expect("seed");
        append_journal_capped(&path, &journal_entry_of(0, 0), cap).expect("first");
        assert!(!path.exists(), "first rotation");
        let mut second = false;
        for i in 1..100 {
            append_journal_capped(&path, &journal_entry_of(0, i), cap).expect("append");
            if !path.exists() {
                second = true;
                break;
            }
        }
        assert!(second, "second rotation");
        assert!(std::fs::metadata(&rotated).expect("rotated").len() < 2 * cap);
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    /// A queued spawn a freed seat admits MID-WAIT comes back silent —
    /// the polling protocol works, not just its timeout path — and the
    /// polling that got it there never created a duplicate queue entry
    /// or a second reservation: afterward exactly one seat is held for
    /// the session and nothing is left queued.
    #[test]
    fn a_queued_spawn_a_freed_seat_admits_mid_wait_comes_back_silent() {
        let limits = ConcurrencyLimits {
            max_active_agents_per_session: Some(1),
            ..ConcurrencyLimits::default()
        };
        let gate = std::sync::Arc::new(LocalGate::new(limits, greenlift_ledger::now_rfc3339));
        let session = "session-waits";

        let first = handle(
            &spawn_payload(session, "tool-1"),
            &settings(),
            gate.as_ref(),
        );
        assert_eq!(first.answer, HookAnswer::Silent, "tool-1 takes the seat");

        let first_dispatch =
            ids::derive_dispatch_id(&SessionId::new(session), &ToolUseId::new("tool-1"));
        let releaser_gate = gate.clone();
        let releaser = std::thread::spawn(move || {
            // Well inside the two-second wait budget below, and well
            // past `runner::ADMISSION_POLL` (250 ms), so the second
            // spawn is certainly still polling when this lands.
            std::thread::sleep(std::time::Duration::from_millis(300));
            releaser_gate
                .settle(first_dispatch.as_str(), None)
                .expect("settle");
            releaser_gate
                .release(first_dispatch.as_str())
                .expect("release");
        });

        let second = handle(
            &spawn_payload(session, "tool-2"),
            &waiting_settings(2),
            gate.as_ref(),
        );
        releaser.join().expect("releaser thread");

        assert_eq!(
            second.answer,
            HookAnswer::Silent,
            "the freed seat admits it before the wait runs out"
        );
        assert!(
            second.waited >= std::time::Duration::from_millis(200),
            "it actually waited rather than being admitted at once: {:?}",
            second.waited
        );
        assert!(
            second.waited < std::time::Duration::from_secs(2),
            "it was admitted before its budget ran out: {:?}",
            second.waited
        );

        let after = gate.status();
        assert_eq!(after.queued, 0, "no duplicate queue entry remains");
        assert_eq!(
            after.active_by_class.get(ResourceClass::ModelWork.as_str()),
            Some(&1),
            "exactly one seat is held afterward — no second reservation"
        );
    }

    /// A queued spawn that exhausts its whole wait budget is refused, and
    /// withdraws its own queue entry rather than leaving it behind for
    /// `admission::UNCLAIMED_GRACE` to clean up.
    #[test]
    fn a_queued_spawn_that_exhausts_its_wait_is_refused_and_withdraws_itself() {
        let limits = ConcurrencyLimits {
            max_active_agents_per_session: Some(1),
            ..ConcurrencyLimits::default()
        };
        let gate = LocalGate::new(limits, greenlift_ledger::now_rfc3339);
        let session = "session-gives-up";
        let first = handle(&spawn_payload(session, "tool-1"), &settings(), &gate);
        assert_eq!(first.answer, HookAnswer::Silent);

        // Nothing ever frees tool-1's seat: the second spawn waits out
        // its whole budget and gives up.
        let second = handle(
            &spawn_payload(session, "tool-2"),
            &waiting_settings(1),
            &gate,
        );
        match &second.answer {
            HookAnswer::Refuse { refusal } => {
                let reason = refusal.sentence();
                assert!(reason.contains("waited"), "{reason}");
                assert!(!reason.contains("cannot hold a tool call open"), "{reason}");
                assert_eq!(
                    refusal.rule,
                    super::super::decide::RefusalRule::QueueTimeout
                );
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
        assert!(
            second.waited >= std::time::Duration::from_millis(900),
            "it waited out its whole budget: {:?}",
            second.waited
        );

        let status = gate.status();
        assert_eq!(
            status.queued, 0,
            "the exhausted wait withdrew its own queue entry"
        );
    }

    /// `queue_wait_secs = 0` refuses at once, exactly as before this
    /// package existed: no sleep, no poll.
    #[test]
    fn a_zero_queue_wait_refuses_at_once_with_no_wait() {
        let limits = ConcurrencyLimits {
            max_active_agents_per_session: Some(1),
            ..ConcurrencyLimits::default()
        };
        let gate = LocalGate::new(limits, greenlift_ledger::now_rfc3339);
        let session = "session-refuses-at-once";
        let first = handle(&spawn_payload(session, "tool-1"), &settings(), &gate);
        assert_eq!(first.answer, HookAnswer::Silent);

        let started = std::time::Instant::now();
        let second = handle(&spawn_payload(session, "tool-2"), &settings(), &gate);
        assert!(
            started.elapsed() < std::time::Duration::from_millis(100),
            "queue_wait_secs = 0 must not sleep at all: {:?}",
            started.elapsed()
        );
        assert!(matches!(second.answer, HookAnswer::Refuse { .. }));
        assert_eq!(second.waited, std::time::Duration::ZERO);
    }

    /// The plugin owns worktrees and continuations: a `WorktreeCreate` and
    /// a `SendMessage` call, in every phase, get no decision and never
    /// reach the coordinator.
    #[test]
    fn a_worktree_create_and_a_send_message_call_get_no_decision() {
        let gate = PanicsIfAsked;
        let mut payloads = vec![serde_json::json!({
            "hook_event_name": "WorktreeCreate",
            "session_id": "s1",
            "name": "agent-a1",
            "cwd": "/repo",
        })];
        for name in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
            payloads.push(serde_json::json!({
                "hook_event_name": name,
                "session_id": "s1",
                "tool_name": "SendMessage",
                "tool_use_id": "t1",
                "tool_input": { "to": "a1", "message": "go on" },
            }));
        }
        for payload in payloads {
            let handled = handle(payload.to_string().as_bytes(), &settings(), &gate);
            assert_eq!(handled.event, HookEvent::NotOurs, "{payload}");
            assert_eq!(handled.answer, HookAnswer::Silent, "{payload}");
        }
    }

    fn start_payload(source: &str) -> Vec<u8> {
        format!(
            r#"{{"hook_event_name":"SessionStart","session_id":"s1","source":"{source}","cwd":"/repo"}}"#
        )
        .into_bytes()
    }

    fn two_tickets(_: &Path) -> Result<Gathered, Skip> {
        Ok("relais/programmes: 2 ready".to_string().into())
    }

    fn nothing(_: &Path) -> Result<Gathered, Skip> {
        Err(SkipReason::Nothing.into())
    }

    fn unreadable(_: &Path) -> Result<Gathered, Skip> {
        Err(Skip::error("cannot read /repo/docs/programmes: denied"))
    }

    fn panics(_: &Path) -> Result<Gathered, Skip> {
        panic!("a gatherer that dies");
    }

    fn start_with<G>(source: &str, gatherer: G, deadline: Duration) -> Handled
    where
        G: FnOnce(&Path) -> Result<Gathered, Skip> + Send + 'static,
    {
        handle_with(
            &start_payload(source),
            &settings(),
            &PanicsIfAsked,
            gatherer,
            deadline,
            None,
            &local_claims(),
        )
    }

    #[test]
    fn a_fresh_session_start_answers_with_the_gathered_context() {
        for source in ["startup", "clear"] {
            let handled = start_with(source, two_tickets, Duration::from_secs(5));
            assert_eq!(
                handled.answer,
                HookAnswer::Context("relais/programmes: 2 ready".into()),
                "{source}"
            );
            assert!(matches!(handled.gather, Gather::Context { .. }));
            let entry = journal_entry(&start_payload(source), &handled);
            assert_eq!(entry["decision"], "context");
            assert_eq!(entry["outcome"], "context");
            assert!(entry["gather_ms"].is_u64(), "{entry}");
        }
    }

    #[test]
    fn the_journal_records_how_many_repositories_were_read_and_left_unread() {
        fn covering(_: &Path) -> Result<Gathered, Skip> {
            Ok(Gathered {
                text: "relais/programmes: 1 ready".into(),
                coverage: Some(Coverage { read: 5, unread: 1 }),
            })
        }
        let handled = start_with("clear", covering, Duration::from_secs(5));
        let entry = journal_entry(&start_payload("clear"), &handled);
        assert_eq!(entry["gather_coverage"], "read 5, unread 1");
        let inside = start_with("clear", two_tickets, Duration::from_secs(5));
        let entry = journal_entry(&start_payload("clear"), &inside);
        assert!(entry["gather_coverage"].is_null(), "{entry}");
    }

    #[test]
    fn a_session_that_keeps_its_conversation_never_asks_the_gatherer() {
        fn must_not_run(_: &Path) -> Result<Gathered, Skip> {
            panic!("asked for a session that keeps its conversation");
        }
        for source in ["resume", "compact", "fork"] {
            let handled = start_with(source, must_not_run, Duration::from_secs(5));
            assert_eq!(handled.answer, HookAnswer::Silent, "{source}");
            assert_eq!(handled.gather, Gather::NotAsked, "{source}");
        }
        let no_cwd = br#"{"hook_event_name":"SessionStart","session_id":"s1","source":"clear"}"#;
        let handled = handle_with(
            no_cwd,
            &settings(),
            &PanicsIfAsked,
            must_not_run,
            Duration::from_secs(5),
            None,
            &local_claims(),
        );
        assert_eq!(handled.answer, HookAnswer::Silent);
    }

    #[test]
    fn a_gatherer_past_the_deadline_gets_silence_and_a_deadline_skip() {
        // Blocks on a channel nothing is ever sent on; the sender stays alive
        // to the end of the test so the receive does not end early.
        let (never_sent, blocked) = mpsc::channel::<()>();
        let slow = move |_: &Path| {
            let _ = blocked.recv(); // blocks until the test ends; its Err then is the point, not a failure
            Ok("too late".to_string().into())
        };
        let handled = start_with("clear", slow, Duration::from_millis(20));
        assert_eq!(handled.answer, HookAnswer::Silent);
        assert!(matches!(
            handled.gather,
            Gather::Skipped {
                why: SkipReason::Deadline,
                ..
            }
        ));
        let entry = journal_entry(&start_payload("clear"), &handled);
        assert_eq!(entry["decision"], "silent");
        assert_eq!(entry["outcome"], "skipped(deadline)");
        assert!(entry["gather_ms"].is_u64(), "{entry}");
        drop(never_sent);
    }

    #[test]
    fn a_gatherer_with_nothing_or_a_dead_thread_is_a_quiet_skip() {
        let handled = start_with("startup", nothing, Duration::from_secs(5));
        assert_eq!(handled.answer, HookAnswer::Silent);
        let entry = journal_entry(&start_payload("startup"), &handled);
        assert_eq!(entry["outcome"], "skipped(nothing)");
        assert!(entry["gather_error"].is_null(), "{entry}");

        let handled = start_with("startup", unreadable, Duration::from_secs(5));
        assert_eq!(handled.answer, HookAnswer::Silent);
        let entry = journal_entry(&start_payload("startup"), &handled);
        assert_eq!(entry["outcome"], "skipped(error)");
        assert_eq!(
            entry["gather_error"], "cannot read /repo/docs/programmes: denied",
            "{entry}"
        );

        let handled = start_with("startup", panics, Duration::from_secs(5));
        assert_eq!(handled.answer, HookAnswer::Silent);
        let entry = journal_entry(&start_payload("startup"), &handled);
        assert_eq!(entry["outcome"], "skipped(failed)");
        assert!(entry["gather_error"].is_null(), "{entry}");
    }

    #[test]
    fn a_long_gather_error_is_cut_on_a_char_boundary() {
        // Byte GATHER_ERROR_MAX falls inside a two-byte `é`.
        let skip = Skip::error(format!("a{}", "é".repeat(GATHER_ERROR_MAX)));
        let text = skip.error.expect("text");
        assert!(text.ends_with('…'), "{text}");
        assert_eq!(text.len(), GATHER_ERROR_MAX - 1 + '…'.len_utf8());
        assert_eq!(Skip::error("short").error.as_deref(), Some("short"));
    }

    mod claims {
        use super::*;
        use crate::programme::claim::{ClaimKey, ClaimRecord, Contest, Kind, Store, LOCK_WAIT};

        const SESSION: &str = "session-aaaa";

        fn key() -> ClaimKey {
            ClaimKey {
                repo_key: "k".into(),
                slug: "p".into(),
            }
        }

        fn lifecycle(event: &str, source: Option<&str>, session: &str) -> Vec<u8> {
            let source = source.map_or(String::new(), |s| {
                format!(r#","source":"{s}","cwd":"/repo""#)
            });
            format!(r#"{{"hook_event_name":"{event}","session_id":"{session}"{source}}}"#)
                .into_bytes()
        }

        fn run(payload: &[u8], store: &Store) -> Handled {
            fn must_not_run(_: &Path) -> Result<Gathered, Skip> {
                panic!("asked for a session that keeps its conversation");
            }
            handle_with(
                payload,
                &settings(),
                &PanicsIfAsked,
                must_not_run,
                Duration::from_secs(5),
                Some(store),
                &local_claims(),
            )
        }

        fn store_with_claims(
            tag: &str,
            refreshed_ago: i64,
        ) -> (greenlift_core::test_support::TempDir, Store) {
            let scratch = greenlift_core::test_support::short_temp_dir(tag);
            let store = Store::in_state_dir(&scratch);
            let then = claim::now_unix() - refreshed_ago;
            let lock = store.lock(&key(), LOCK_WAIT, claim::now_unix()).unwrap();
            lock.claim_work("t1", SESSION, "/r", Contest::Refuse, then)
                .unwrap();
            assert!(lock.reserve_handoff("t2", SESSION, "/r", then).unwrap());
            lock.claim_work("t3", "someone-else", "/r", Contest::Refuse, then)
                .unwrap();
            drop(lock);
            (scratch, store)
        }

        fn claim_ids(store: &Store) -> Vec<String> {
            store.records(&key()).unwrap().into_keys().collect()
        }

        #[test]
        fn a_shared_state_that_does_not_answer_never_holds_the_session_end() {
            let (_scratch, store) = store_with_claims("hook-slow", 0);
            let fake = crate::shared_state::fake::FakeState::new();
            fake.set_slow(Some(Duration::from_secs(10)));
            let shared = SharedClaims {
                state: std::sync::Arc::new(fake),
                warning: None,
            };
            fn must_not_run(_: &Path) -> Result<Gathered, Skip> {
                panic!("a session end gathers nothing");
            }
            let started = Instant::now();
            let handled = handle_with(
                &lifecycle("SessionEnd", None, SESSION),
                &settings(),
                &PanicsIfAsked,
                must_not_run,
                Duration::from_secs(5),
                Some(&store),
                &shared,
            );
            assert!(
                started.elapsed() < SHARED_CLAIM_DEADLINE + Duration::from_secs(1),
                "{:?}",
                started.elapsed()
            );
            assert_eq!(handled.answer, HookAnswer::Silent);
            assert_eq!(claim_ids(&store), ["t2", "t3"], "the local pass still ran");
        }

        #[test]
        fn a_session_end_deletes_the_sessions_work_claims_and_keeps_its_handoff_claims() {
            let (_scratch, store) = store_with_claims("hook-end", 0);
            let handled = run(&lifecycle("SessionEnd", None, SESSION), &store);
            assert_eq!(handled.answer, HookAnswer::Silent);
            assert_eq!(claim_ids(&store), ["t2", "t3"]);
        }

        #[test]
        fn a_resume_or_compact_start_refreshes_the_sessions_work_claims_before_it_returns() {
            for source in ["resume", "compact"] {
                let (_scratch, store) = store_with_claims("hook-refresh", 3_600);
                let handled = run(&lifecycle("SessionStart", Some(source), SESSION), &store);
                assert_eq!(handled.gather, Gather::NotAsked, "{source}");
                let records = store.records(&key()).unwrap();
                let age = |id: &str| match &records[id] {
                    ClaimRecord::Parsed(c) => claim::now_unix() - c.refreshed_at,
                    ClaimRecord::Unparsed { .. } => panic!("claim {id} does not parse"),
                };
                assert!(
                    age("t1") < 60,
                    "{source}: the session's work claim is fresh"
                );
                assert!(
                    age("t3") >= 3_600 - 5,
                    "{source}: another session's claim is untouched"
                );
                assert!(
                    matches!(&records["t2"], ClaimRecord::Parsed(c) if c.kind == Kind::Handoff)
                );
            }
        }

        #[test]
        fn a_fresh_start_refreshes_nothing() {
            let (_scratch, store) = store_with_claims("hook-fresh", 3_600);
            let handled = run_fresh(&store);
            assert!(
                matches!(handled.gather, Gather::Skipped { .. }),
                "{:?}",
                handled.gather
            );
            let records = store.records(&key()).unwrap();
            assert!(
                matches!(&records["t1"], ClaimRecord::Parsed(c) if claim::now_unix() - c.refreshed_at >= 3_600 - 5)
            );
        }

        fn run_fresh(store: &Store) -> Handled {
            handle_with(
                &lifecycle("SessionStart", Some("clear"), SESSION),
                &settings(),
                &PanicsIfAsked,
                nothing,
                Duration::from_secs(5),
                Some(store),
                &local_claims(),
            )
        }

        /// What a busy lock may cost a hook here: far above the pass's
        /// grace, half of [`LOCK_WAIT`]. The pass's file writes are not
        /// bounded by the grace, and on a loaded CI disk an append or a
        /// create took 25–95 ms (f09: 110 and 124 ms against a 100 ms bound),
        /// so a bound near 100 ms tests the disk, not the hook. The grace's
        /// own limit is checked at compile time in `claim::store`.
        const BUSY_LOCK_BOUND: Duration = Duration::from_millis(1_000);
        const _: () = assert!(BUSY_LOCK_BOUND.as_millis() < LOCK_WAIT.as_millis());

        #[test]
        fn a_session_start_with_the_lock_held_elsewhere_returns_before_the_lock_wait_and_logs_a_skip(
        ) {
            let (scratch, store) = store_with_claims("hook-busy", 3_600);
            let (held, release) = std::sync::mpsc::channel::<()>();
            let (locked, locked_signal) = std::sync::mpsc::channel::<()>();
            let state = scratch.to_path_buf();
            let holder = std::thread::spawn(move || {
                let own_handle = Store::in_state_dir(&state);
                let _lock = own_handle
                    .lock(&key(), LOCK_WAIT, claim::now_unix())
                    .unwrap();
                locked.send(()).unwrap();
                let _ = release.recv(); // held until the main thread has measured
            });
            locked_signal.recv().unwrap();
            let started = Instant::now();
            run(&lifecycle("SessionStart", Some("resume"), SESSION), &store);
            let elapsed = started.elapsed();
            drop(held);
            holder.join().unwrap();
            assert!(elapsed < BUSY_LOCK_BOUND, "{elapsed:?}");
            let log =
                std::fs::read_to_string(scratch.to_path_buf().join("claims/log.jsonl")).unwrap();
            assert!(log.contains("\"event\":\"skipped\""), "{log}");
        }

        #[test]
        fn a_session_end_with_the_lock_held_elsewhere_leaves_a_tombstone_the_next_locked_write_applies(
        ) {
            let (scratch, store) = store_with_claims("hook-end-busy", 0);
            let state = scratch.to_path_buf();
            let (held, release) = std::sync::mpsc::channel::<()>();
            let (locked, locked_signal) = std::sync::mpsc::channel::<()>();
            let holder = std::thread::spawn(move || {
                let own_handle = Store::in_state_dir(&state);
                let _lock = own_handle
                    .lock(&key(), LOCK_WAIT, claim::now_unix())
                    .unwrap();
                locked.send(()).unwrap();
                let _ = release.recv(); // held until the end has been handled
            });
            locked_signal.recv().unwrap();
            let started = Instant::now();
            run(&lifecycle("SessionEnd", None, SESSION), &store);
            let elapsed = started.elapsed();
            assert!(elapsed < BUSY_LOCK_BOUND, "{elapsed:?}");
            drop(held);
            holder.join().unwrap();
            assert_eq!(
                claim_ids(&store),
                ["t1", "t2", "t3"],
                "nothing deleted under a busy lock"
            );
            assert!(scratch
                .to_path_buf()
                .join("claims/ended")
                .join(SESSION)
                .exists());
            drop(store.lock(&key(), LOCK_WAIT, claim::now_unix()).unwrap());
            assert_eq!(claim_ids(&store), ["t2", "t3"]);
        }
    }
}
