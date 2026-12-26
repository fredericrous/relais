// -- greenlift run, native workers (SPEC §23, §29) ------------------------
//
// The engine over a `NativeBackend`, a real `LocalGate`, and a scripted
// greenlift plugin: a thread that reads the protocol lines the run writes and
// calls the gate the way `greenlift native` does.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::mpsc;
use std::sync::Arc;

use super::*;
use crate::adapter::native::{Link, NativeBackend, Waits};
use greenlift_admission::admission::{
    AgentStatus, AgentUsage, BoundOutcome, LocalGate, StoppedOutcome, StoppedReport,
};
use greenlift_core::orchestration::{ModelPrice, PriceTable};
use greenlift_core::protocol::Wire;

const SESSION: &str = "test-session";

/// Every flush is one protocol line, sent to the scripted plugin.
struct LineSink {
    lines: mpsc::Sender<String>,
    pending: Vec<u8>,
}

impl LineSink {
    fn wire() -> (Wire, mpsc::Receiver<String>) {
        let (lines, rx) = mpsc::channel();
        let sink = Self {
            lines,
            pending: Vec::new(),
        };
        (Wire::to(sink), rx)
    }
}

impl Write for LineSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.pending.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let line = String::from_utf8_lossy(&self.pending)
            .trim_end()
            .to_string();
        self.pending.clear();
        self.lines.send(line).map_err(std::io::Error::other)
    }
}

/// What the plugin was asked, and did.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Seen {
    Spawn {
        dispatch_id: String,
        agent_id: String,
        agent_kind: String,
        subagent_type: String,
        model: String,
        cwd: PathBuf,
    },
    Continue {
        dispatch_id: String,
        agent_id: String,
    },
    Stop {
        dispatch_id: String,
        /// `None` when greenlift stops a dispatch whose agent it never saw bound.
        agent_id: Option<String>,
    },
}

/// How the scripted plugin treats a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plugin {
    /// Spawns or continues as asked, works, binds and reports the stop.
    Obeys,
    /// The agent's run ends `failed`.
    AgentFails,
    /// Spawns and binds, and the agent never stops.
    NeverStops,
    /// Binds, then cancels the run.
    CancelsAfterBound,
    /// Reports the stop before the bind.
    StopsBeforeBound,
    /// Reports the stop twice, the second time with other numbers.
    StopsTwice,
    /// The agent leaves no transcript behind.
    LeavesNoTranscript,
    /// The first agent repeats one failing command and never stops by
    /// itself; it reports stopped once greenlift asks it to. Later agents obey.
    LoopsUntilStopped,
    /// The first agent repeats one failing command and ignores every stop.
    LoopsAndIgnoresStop,
    /// The first agent fails the same command three times and stops; the
    /// continuation adds one more failure of it while it runs.
    OlderLoopThenOneMoreFailure,
    /// The first agent completes its first turn; asked to continue, it
    /// repeats one failing command and stops only when greenlift asks.
    ContinuationLoops,
    /// Like `LoopsAndIgnoresStop`, and the run is cancelled as the stop
    /// arrives.
    LoopsAndCancelsOnStop,
    /// The first agent repeats one failing command, and reports stopped once
    /// the backend has said its shadow line: no wall clock decides the test.
    LoopsUntilShadowThenStops,
    /// Like `LoopsUntilStopped`, with a bearer token in the command.
    LoopsOnASecret,
    /// Like `LoopsUntilStopped`; when the second agent is asked to spawn,
    /// the first one, long since reported stopped, writes one more
    /// transcript message and a file in its tree.
    WritesAfterItsStop,
    /// Binds and never stops by itself; it reports stopped when asked.
    NeverStopsAcksStop,
    /// Binds and never stops, and writes no transcript at all.
    NeverStopsWithoutTranscript,
}

impl Plugin {
    /// The first agent loops from its spawn and reports stopped when asked.
    fn loops_until_stopped(self) -> bool {
        matches!(
            self,
            Self::LoopsUntilStopped | Self::LoopsOnASecret | Self::WritesAfterItsStop
        )
    }
}

/// The input tokens of the message the first agent writes after its stop.
const LATE_INPUT_TOKENS: u64 = 7777;

const SECRET_COMMAND: &str =
    "curl -H 'Authorization: Bearer s3cretToken9z' https://example.test/build";

/// Failing runs of one Bash command appended to a transcript, the way
/// Claude Code writes them: a `tool_use` line, then its `tool_result`.
fn append_failing_runs(file: &Path, label: &str, runs: u32) {
    append_failing_command(file, label, "make test", runs);
}

fn append_failing_command(file: &Path, label: &str, command: &str, runs: u32) {
    std::fs::create_dir_all(file.parent().expect("a parent")).expect("mkdir");
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .expect("transcript opens");
    for run in 0..runs {
        let id = format!("{label}-{run}");
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"assistant","message":{"content":[
                {"type":"tool_use","id":id,"name":"Bash","input":{"command":command}}
            ]}})
        )
        .expect("tool use line");
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"user","message":{"content":[
                {"type":"tool_result","tool_use_id":id,"is_error":true,"content":"boom"}
            ]}})
        )
        .expect("tool result line");
    }
}

/// Nothing on the first attempt, the fix on a repair.
fn fixes_on_repair(tree: &Path, prompt: &str) {
    if prompt.contains("repair addendum") {
        std::fs::remove_file(tree.join("src/main.rs")).expect("fix");
    }
}

/// Nothing for the first agent of a tree, the fix for the next one: a
/// stopped worker leaves no failure for a repair addendum to carry.
fn fixes_for_the_second_agent(tree: &Path, _prompt: &str) {
    let seen = tree.with_extension("first-agent-seen");
    if seen.exists() {
        std::fs::remove_file(tree.join("src/main.rs")).expect("fix");
    } else {
        std::fs::write(seen, "").expect("mark");
    }
}

/// The agent's work on its tree, given the prompt it was sent: the task
/// fixture's change worker, fixing on the first attempt only when the
/// prompt says so.
type Work = fn(&Path, &str);

fn fixes_at_once(tree: &Path, _prompt: &str) {
    std::fs::remove_file(tree.join("src/main.rs")).expect("fix");
}

/// Nothing at first, something on a repair, the fix on an escalation.
fn fixes_on_escalation(tree: &Path, prompt: &str) {
    if prompt.contains("escalation addendum") {
        std::fs::remove_file(tree.join("src/main.rs")).expect("remove");
    } else if prompt.contains("repair addendum") {
        std::fs::write(tree.join("src/notes.txt"), "investigation\n").expect("write");
    }
}

struct Agent {
    kind: String,
    tree: PathBuf,
    model: String,
    messages: u32,
}

/// The messages an agent's turn adds to its transcript. Each message is
/// written twice, its output growing, as Claude Code does.
const SPAWN_MESSAGES: u32 = 2;
const CONTINUE_MESSAGES: u32 = 1;

fn append_messages(file: &Path, agent_id: &str, agent: &mut Agent, count: u32) {
    std::fs::create_dir_all(file.parent().expect("a parent")).expect("mkdir");
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .expect("transcript opens");
    for _ in 0..count {
        agent.messages += 1;
        for output in [5, 9] {
            writeln!(
                out,
                r#"{{"type":"assistant","timestamp":"2026-10-06T00:00:00Z","message":{{"id":"{agent_id}-m{}","model":"{}","usage":{{"input_tokens":10,"output_tokens":{output},"cache_read_input_tokens":0}}}}}}"#,
                agent.messages, agent.model
            )
            .expect("transcript line");
        }
    }
}

/// The concrete id Claude Code reports for an alias.
fn concrete(model: &str) -> String {
    format!("claude-{model}-5")
}

/// What the scripted plugin saw and answered.
#[derive(Default)]
struct Scripted {
    seen: Vec<Seen>,
    /// Every line the run wrote, parsed.
    lines: Vec<serde_json::Value>,
    bound: Vec<BoundOutcome>,
    stopped: Vec<StoppedOutcome>,
    /// The prompt of every spawn and continue, in order.
    prompts: Vec<String>,
}

fn record_bound(script: &mut Scripted, gate: &LocalGate, dispatch: &str, agent: &str) {
    script
        .bound
        .push(gate.native_bound(dispatch, agent).expect("bound"));
}

fn record_stop(script: &mut Scripted, gate: &LocalGate, dispatch: &str, report: &StoppedReport) {
    script
        .stopped
        .push(gate.native_stopped(dispatch, report).expect("stopped"));
}

/// Waits for `ready`, polling. A failure panics at the caller's line. The
/// deadline only bounds a failure, so it is long enough for a loaded host.
#[track_caller]
fn wait_for(ready: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while !ready() {
        assert!(
            std::time::Instant::now() < deadline,
            "the backend did not reach the awaited state in time"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Sets the flag when dropped.
struct RunOver(Arc<std::sync::atomic::AtomicBool>);

impl Drop for RunOver {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// What the backend under test shows a scripted plugin of its own state.
struct Observed {
    offsets: Arc<std::sync::Mutex<BTreeMap<PathBuf, u64>>>,
    guard_off_lines: Arc<std::sync::Mutex<Vec<String>>>,
    shadow_lines: Arc<std::sync::Mutex<Vec<String>>>,
    /// Set once the run has written its last line.
    over: Arc<std::sync::atomic::AtomicBool>,
}

fn run_plugin(
    gate: Arc<LocalGate>,
    lines: mpsc::Receiver<String>,
    projects: PathBuf,
    plugin: Plugin,
    work: Work,
    observed: Observed,
) -> Scripted {
    let followed_offsets = |transcript: &Path| {
        observed
            .offsets
            .lock()
            .expect("offsets lock")
            .get(transcript)
            .copied()
    };
    let mut script = Scripted::default();
    let mut agents: BTreeMap<String, Agent> = BTreeMap::new();
    let mut spawned = 0;
    // Until the run is over: the engine's thread sets `over` after its last
    // write, so every line is already queued and the loop drains them, then
    // ends. A worker thread may still hold the wire, so the wire closing is
    // not the signal, and a fixed grace after `done` fails on a loaded host.
    // The run's guard sets `over` on every exit, so this only bounds a hung engine call.
    let hung = std::time::Instant::now() + Duration::from_secs(300);
    loop {
        assert!(
            std::time::Instant::now() < hung,
            "the run never ended: the scripted plugin waited 300 s"
        );
        let line = match lines.recv_timeout(Duration::from_millis(20)) {
            Ok(line) => line,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !observed.over.load(std::sync::atomic::Ordering::Acquire) {
                    continue;
                }
                match lines.try_recv() {
                    Ok(line) => line,
                    // Empty: everything the run wrote is read. Disconnected: no more can come.
                    Err(_) => break,
                }
            }
        };
        let value: serde_json::Value =
            serde_json::from_str(&line).expect("every line on the wire is json");
        script.lines.push(value.clone());
        let text = |key: &str| value[key].as_str().map(str::to_string);
        let word = text("greenlift").expect("every line is a protocol object");
        let (dispatch_id, agent_id, prompt, fresh) = match word.as_str() {
            "event" => continue,
            "done" => continue,
            "stop" => {
                let dispatch = text("dispatch").expect("dispatch");
                let stopped_agent = text("agent");
                script.seen.push(Seen::Stop {
                    dispatch_id: dispatch.clone(),
                    agent_id: stopped_agent.clone(),
                });
                if let (true, Some(agent_id)) = (
                    plugin.loops_until_stopped()
                        || matches!(
                            plugin,
                            Plugin::ContinuationLoops | Plugin::NeverStopsAcksStop
                        ),
                    stopped_agent,
                ) {
                    let killed = StoppedReport {
                        agent_id,
                        status: AgentStatus::Killed,
                        usage: None,
                        answer: None,
                    };
                    record_stop(&mut script, &gate, &dispatch, &killed);
                }
                if plugin == Plugin::LoopsAndCancelsOnStop {
                    let runs: Vec<String> = gate.status().runs.keys().cloned().collect();
                    for run in runs {
                        gate.cancel_run(&run);
                    }
                }
                continue;
            }
            "spawn" => {
                spawned += 1;
                let agent_id = format!("ag{spawned}");
                let cwd = PathBuf::from(text("cwd").expect("cwd"));
                assert!(cwd.is_dir(), "the spawn names the attempt's worktree");
                assert!(!text("prompt")
                    .expect("prompt")
                    .contains("greenlift-dispatch"));
                let model = text("model").expect("model");
                let kind = text("agent_kind").expect("agent_kind");
                script.seen.push(Seen::Spawn {
                    dispatch_id: text("dispatch").expect("dispatch"),
                    agent_id: agent_id.clone(),
                    agent_kind: kind.clone(),
                    subagent_type: text("subagent_type").expect("subagent_type"),
                    model: model.clone(),
                    cwd: cwd.clone(),
                });
                agents.insert(
                    agent_id.clone(),
                    Agent {
                        kind,
                        tree: cwd,
                        model: concrete(&model),
                        messages: 0,
                    },
                );
                (
                    text("dispatch").expect("dispatch"),
                    agent_id,
                    text("prompt").expect("prompt"),
                    true,
                )
            }
            "continue" => {
                let agent_id = text("agent").expect("agent");
                script.seen.push(Seen::Continue {
                    dispatch_id: text("dispatch").expect("dispatch"),
                    agent_id: agent_id.clone(),
                });
                (
                    text("dispatch").expect("dispatch"),
                    agent_id,
                    text("message").expect("message"),
                    false,
                )
            }
            other => panic!("an unknown request {other}"),
        };
        script.prompts.push(prompt.clone());
        if plugin == Plugin::WritesAfterItsStop && agent_id == "ag2" {
            let first = agents.get("ag1").expect("the first agent");
            let first_transcript = projects
                .join("-slug")
                .join(SESSION)
                .join("subagents")
                .join("agent-ag1.jsonl");
            let mut out = std::fs::OpenOptions::new()
                .append(true)
                .open(first_transcript)
                .expect("the first transcript opens");
            writeln!(
                out,
                r#"{{"type":"assistant","timestamp":"2026-10-06T00:00:00Z","message":{{"id":"ag1-late","model":"{}","usage":{{"input_tokens":{LATE_INPUT_TOKENS},"output_tokens":3333,"cache_read_input_tokens":0}}}}}}"#,
                first.model
            )
            .expect("the late transcript line");
            std::fs::write(first.tree.join("late.txt"), "written after the stop\n")
                .expect("the late file");
        }
        let agent = agents.get_mut(&agent_id).expect("a known agent");
        // Only a worker changes its tree; a reviewer and a planner read.
        if agent.kind == "worker" {
            work(&agent.tree, &prompt);
        }
        let count = if fresh {
            SPAWN_MESSAGES
        } else {
            CONTINUE_MESSAGES
        };
        let transcript = projects
            .join("-slug")
            .join(SESSION)
            .join("subagents")
            .join(format!("agent-{agent_id}.jsonl"));
        if matches!(
            plugin,
            Plugin::LeavesNoTranscript | Plugin::NeverStopsWithoutTranscript
        ) {
            agent.messages += count;
        } else {
            append_messages(&transcript, &agent_id, agent, count);
        }
        let first_agent = agent_id == "ag1";
        if first_agent
            && fresh
            && matches!(
                plugin,
                Plugin::LoopsUntilStopped
                    | Plugin::LoopsOnASecret
                    | Plugin::WritesAfterItsStop
                    | Plugin::LoopsAndIgnoresStop
                    | Plugin::LoopsAndCancelsOnStop
                    | Plugin::LoopsUntilShadowThenStops
                    | Plugin::OlderLoopThenOneMoreFailure
            )
        {
            let command = if plugin == Plugin::LoopsOnASecret {
                SECRET_COMMAND
            } else {
                "make test"
            };
            append_failing_command(&transcript, "old", command, 3);
        }
        let report = |factor: u64, status: AgentStatus| StoppedReport {
            agent_id: agent_id.clone(),
            status,
            usage: Some(AgentUsage {
                input_tokens: Some(10 * u64::from(count) * factor),
                output_tokens: Some(9 * u64::from(count) * factor),
                cache_read_input_tokens: Some(0),
                cache_creation_input_tokens: Some(0),
                model: Some(agent.model.clone()),
            }),
            answer: Some(answer_of(&agent.kind).into()),
        };
        match plugin {
            Plugin::StopsBeforeBound => {
                let stopped = report(1, AgentStatus::Completed);
                record_stop(&mut script, &gate, &dispatch_id, &stopped);
                record_bound(&mut script, &gate, &dispatch_id, &agent_id);
            }
            Plugin::LoopsUntilStopped | Plugin::LoopsOnASecret | Plugin::WritesAfterItsStop
                if first_agent =>
            {
                record_bound(&mut script, &gate, &dispatch_id, &agent_id);
            }
            Plugin::ContinuationLoops if first_agent && !fresh => {
                record_bound(&mut script, &gate, &dispatch_id, &agent_id);
                wait_for(|| followed_offsets(&transcript).is_some());
                append_failing_runs(&transcript, "again", 3);
            }
            Plugin::LoopsAndIgnoresStop | Plugin::LoopsAndCancelsOnStop => {
                record_bound(&mut script, &gate, &dispatch_id, &agent_id);
            }
            Plugin::LoopsUntilShadowThenStops => {
                record_bound(&mut script, &gate, &dispatch_id, &agent_id);
                wait_for(|| {
                    !observed
                        .shadow_lines
                        .lock()
                        .expect("shadow lines lock")
                        .is_empty()
                });
                record_stop(
                    &mut script,
                    &gate,
                    &dispatch_id,
                    &report(1, AgentStatus::Completed),
                );
            }
            Plugin::OlderLoopThenOneMoreFailure if !fresh => {
                record_bound(&mut script, &gate, &dispatch_id, &agent_id);
                // The backend follows the transcript from its end, so the
                // three older failures are never counted. Counted from the
                // start they would meet the new one and make four, and the
                // backend would stop it. For that to be observable the new
                // failure must land while the tail is open and be read
                // before the stop is reported.
                wait_for(|| followed_offsets(&transcript).is_some());
                append_failing_runs(&transcript, "new", 1);
                let written = std::fs::metadata(&transcript).expect("transcript").len();
                wait_for(|| followed_offsets(&transcript).is_some_and(|read| read >= written));
                record_stop(
                    &mut script,
                    &gate,
                    &dispatch_id,
                    &report(1, AgentStatus::Completed),
                );
            }
            Plugin::NeverStopsWithoutTranscript => {
                record_bound(&mut script, &gate, &dispatch_id, &agent_id);
                wait_for(|| {
                    !observed
                        .guard_off_lines
                        .lock()
                        .expect("guard-off lines lock")
                        .is_empty()
                });
                record_stop(
                    &mut script,
                    &gate,
                    &dispatch_id,
                    &report(1, AgentStatus::Completed),
                );
            }
            Plugin::NeverStops | Plugin::NeverStopsAcksStop | Plugin::CancelsAfterBound => {
                record_bound(&mut script, &gate, &dispatch_id, &agent_id);
                if plugin == Plugin::CancelsAfterBound {
                    // Long enough for the backend's poll to see the bind.
                    std::thread::sleep(Duration::from_millis(700));
                    let runs: Vec<String> = gate.status().runs.keys().cloned().collect();
                    for run in runs {
                        gate.cancel_run(&run);
                    }
                }
            }
            Plugin::Obeys
            | Plugin::LoopsUntilStopped
            | Plugin::LoopsOnASecret
            | Plugin::WritesAfterItsStop
            | Plugin::ContinuationLoops
            | Plugin::OlderLoopThenOneMoreFailure
            | Plugin::AgentFails
            | Plugin::StopsTwice
            | Plugin::LeavesNoTranscript => {
                record_bound(&mut script, &gate, &dispatch_id, &agent_id);
                let status = if plugin == Plugin::AgentFails {
                    AgentStatus::Failed
                } else {
                    AgentStatus::Completed
                };
                record_stop(&mut script, &gate, &dispatch_id, &report(1, status));
                if plugin == Plugin::StopsTwice {
                    record_stop(&mut script, &gate, &dispatch_id, &report(2, status));
                }
            }
        }
    }
    script
}

#[test]
fn the_scripted_plugin_reads_a_line_written_long_after_done() {
    let gate = Arc::new(LocalGate::new(
        ConcurrencyLimits::default(),
        greenlift_ledger::now_rfc3339,
    ));
    let (lines, rx) = mpsc::channel();
    let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observed = Observed {
        offsets: Arc::default(),
        guard_off_lines: Arc::default(),
        shadow_lines: Arc::default(),
        over: Arc::clone(&over),
    };
    let plugin = std::thread::spawn(move || {
        run_plugin(
            gate,
            rx,
            PathBuf::new(),
            Plugin::Obeys,
            fixes_at_once,
            observed,
        )
    });
    lines
        .send(r#"{"greenlift":"done"}"#.to_string())
        .expect("done");
    // A loaded host can write the next line later than any fixed grace; the
    // sender stays alive, as a worker thread's does.
    std::thread::sleep(Duration::from_millis(500));
    lines
        .send(r#"{"greenlift":"event"}"#.to_string())
        .expect("the plugin still reads after done");
    over.store(true, std::sync::atomic::Ordering::Release);
    let script = plugin.join().expect("the scripted plugin");
    assert_eq!(script.lines.len(), 2, "{:?}", script.lines);
    drop(lines);
}

/// What an agent of this kind ends its turn with.
fn answer_of(kind: &str) -> &'static str {
    match kind {
        "reviewer" => "review ok\nFINDINGS: none",
        "planner" => r#"{"packages":[],"integration_acceptance":[]}"#,
        _ => "DONE",
    }
}

fn prices() -> PriceTable {
    // One micro-dollar per input token and two per output token.
    PriceTable {
        version: "test".into(),
        models: ["sonnet", "fable"]
            .iter()
            .map(|model| ModelPrice {
                ids: vec![concrete(model)],
                input: 1_000_000,
                output: 2_000_000,
                cache_read: 0,
                cache_write_5m: 0,
                cache_write_1h: 0,
                fast_input: None,
                fast_output: None,
            })
            .collect(),
    }
}

/// The scripted plugin: how it treats requests, and the agent's work.
#[derive(Clone, Copy)]
struct Cast {
    plugin: Plugin,
    work: Work,
}

/// What a native run left behind.
struct Native {
    outcome: RunOutcome,
    script: Scripted,
    /// The `greenlift: shadow:` lines the backend said.
    shadow: Vec<String>,
    /// The `greenlift: loop guard off` lines the backend said.
    guard_off: Vec<String>,
}

impl Native {
    fn seen(&self) -> &[Seen] {
        &self.script.seen
    }
}

fn waits(hello_lapse: Duration) -> Waits {
    Waits {
        spawn: Duration::from_secs(30),
        hello_lapse,
        transcript_lookups: 3,
    }
}

fn run_native(
    fixture: &Fixture,
    review: Review,
    attempts: u32,
    plugin: Plugin,
    work: Work,
    prices: Option<PriceTable>,
    configure: impl FnOnce(&mut RepoPolicy),
) -> Native {
    let cast = Cast { plugin, work };
    run_native_waiting(
        fixture,
        review,
        attempts,
        cast,
        prices,
        waits(Duration::from_secs(60)),
        configure,
    )
}

fn run_native_waiting(
    fixture: &Fixture,
    review: Review,
    attempts: u32,
    cast: Cast,
    prices: Option<PriceTable>,
    waits: Waits,
    configure: impl FnOnce(&mut RepoPolicy),
) -> Native {
    run_native_contract(
        fixture,
        &fixture.contract(review),
        attempts,
        cast,
        prices,
        waits,
        configure,
    )
}

fn run_native_contract(
    fixture: &Fixture,
    contract: &TaskContract,
    attempts: u32,
    cast: Cast,
    prices: Option<PriceTable>,
    waits: Waits,
    configure: impl FnOnce(&mut RepoPolicy),
) -> Native {
    run_native_launching(
        fixture,
        contract,
        attempts,
        cast,
        prices,
        Launching {
            waits,
            refusal: Refusal::Never,
        },
        configure,
    )
}

/// How a run waits on the session, and whether its first dispatch ends early.
struct Launching {
    waits: Waits,
    refusal: Refusal,
}

/// Whether the first dispatch ends before the backend waits on the session.
#[derive(Clone, Copy, PartialEq)]
enum Refusal {
    Never,
    TheFirstDispatch,
}

/// Ends the first launch the way a dispatch does that never reaches the
/// session (a refused registration), reporting a finished worker that
/// changed nothing, and hands every later one to the native backend.
struct RefusesTheFirst<'a> {
    inner: &'a NativeBackend<'a>,
    refusal: Refusal,
    refused: std::sync::atomic::AtomicBool,
}

impl greenlift_policy::backend::Harness for RefusesTheFirst<'_> {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn probe(&self) -> Option<greenlift_policy::backend::Capabilities> {
        self.inner.probe()
    }
}

impl Backend for RefusesTheFirst<'_> {
    fn launch(
        &self,
        spec: &greenlift_policy::backend::LaunchSpec,
    ) -> Result<greenlift_policy::backend::LaunchResult, greenlift_policy::backend::BackendError>
    {
        let first = !self.refused.swap(true, std::sync::atomic::Ordering::SeqCst);
        if first && self.refusal == Refusal::TheFirstDispatch {
            return Ok(greenlift_policy::backend::LaunchResult {
                dispatch_id: spec.dispatch_id.clone(),
                ended: greenlift_core::procs::Ended::Exited(0),
                stdout: String::new(),
                stderr: String::new(),
                result_text: Some("done".into()),
                session_id: None,
                effective_model: Some(spec.model.clone()),
                usage: greenlift_policy::backend::UsageReport::unknown(),
                worker_claims_blockage: false,
                failure_detail: None,
                booked_message_ids: Vec::new(),
                unpriced: Vec::new(),
                lost_worker: None,
                looped: None,
                timed_out_stop: None,
            });
        }
        self.inner.launch(spec)
    }

    fn transcript_of(&self, agent_id: &str) -> Option<String> {
        self.inner.transcript_of(agent_id)
    }
}

fn run_native_launching(
    fixture: &Fixture,
    contract: &TaskContract,
    attempts: u32,
    cast: Cast,
    prices: Option<PriceTable>,
    launching: Launching,
    configure: impl FnOnce(&mut RepoPolicy),
) -> Native {
    let mut repo = fixture.repo_policy(vec![main_gone_check()], attempts);
    configure(&mut repo);
    let machine = fixture.machine_for(&repo);
    let gate = Arc::new(LocalGate::new(
        ConcurrencyLimits::default(),
        greenlift_ledger::now_rfc3339,
    ));
    gate.native_hello(SESSION).expect("hello");
    let harness = MockBackend::new(|_| MockOutcome::default());
    let (wire, rx) = LineSink::wire();
    let projects = fixture.dir.join("projects");
    let backend = NativeBackend::new(
        &harness,
        gate.as_ref(),
        Link {
            run_id: "run-under-test".into(),
            session_id: SESSION.to_string(),
            wire: wire.clone(),
            projects_dir: Some(projects.clone()),
        },
        launching.waits,
        prices,
    );
    let parent_gate = Arc::clone(&gate);
    let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Set on every exit path, a panic in the run included.
    let over_guard = RunOver(Arc::clone(&over));
    let observed = Observed {
        offsets: Arc::clone(&backend.followed_offsets),
        guard_off_lines: Arc::clone(&backend.guard_off_lines),
        shadow_lines: Arc::clone(&backend.shadow_lines),
        over: Arc::clone(&over),
    };
    let session = std::thread::spawn(move || {
        run_plugin(parent_gate, rx, projects, cast.plugin, cast.work, observed)
    });
    let refusing = RefusesTheFirst {
        inner: &backend,
        refusal: launching.refusal,
        refused: std::sync::atomic::AtomicBool::new(false),
    };
    let outcome = fixture.execute_presented(
        contract,
        &repo,
        &machine,
        &refusing,
        gate.as_ref(),
        Presented { wire: wire.clone() },
    );
    let shadow = backend
        .shadow_lines
        .lock()
        .expect("the shadow lines")
        .clone();
    let guard_off = backend
        .guard_off_lines
        .lock()
        .expect("the guard-off lines")
        .clone();
    // The run wrote its last line: the plugin drains what is queued and ends.
    drop(over_guard);
    drop(backend);
    drop(wire);
    let script = session.join().expect("the scripted plugin");
    Native {
        outcome,
        script,
        shadow,
        guard_off,
    }
}

fn ledger_of(fixture: &Fixture) -> rusqlite::Connection {
    rusqlite::Connection::open(fixture.dir.join("ledger.sqlite")).expect("the ledger opens")
}

/// The run's worker dispatches, oldest first: source and agent id.
fn dispatch_rows(fixture: &Fixture, run_id: &RunId) -> Vec<(String, Option<String>)> {
    let conn = ledger_of(fixture);
    let mut stmt = conn
        .prepare(
            "SELECT source, agent_id FROM dispatches
             WHERE run_id = ?1 AND attempt_id IS NOT NULL ORDER BY created_at, rowid",
        )
        .expect("prepare");
    stmt.query_map([run_id.as_str()], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("query")
        .map(|row| row.expect("row"))
        .collect()
}

/// A native run's usage rows: input, output, cost, kind and completeness.
type UsageRow = (Option<i64>, Option<i64>, Option<i64>, String, String);

fn native_usage(fixture: &Fixture, run_id: &RunId) -> Vec<UsageRow> {
    let conn = ledger_of(fixture);
    let mut stmt = conn
        .prepare(
            "SELECT input_tokens, output_tokens, cost_micros, cost_kind, completeness
             FROM usage_events
             WHERE run_id = ?1 AND attempt_id IS NOT NULL AND phase != 'review'
             ORDER BY rowid",
        )
        .expect("prepare");
    stmt.query_map([run_id.as_str()], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
        ))
    })
    .expect("query")
    .map(|row| row.expect("row"))
    .collect()
}

/// The message ids the run recorded as booked.
fn booked_ids(fixture: &Fixture) -> Vec<String> {
    let conn = ledger_of(fixture);
    let mut stmt = conn
        .prepare("SELECT message_id FROM native_usage_messages ORDER BY message_id")
        .expect("prepare");
    stmt.query_map([], |row| row.get(0))
        .expect("query")
        .map(|row| row.expect("row"))
        .collect()
}

fn interrupted_detail(outcome: &RunOutcome) -> &str {
    let Terminal::Interrupted { detail } = &outcome.terminal else {
        panic!("expected an interrupted run, got {outcome:?}");
    };
    detail
}

/// Every line a run wrote is a protocol object, and the last one is `done`.
fn assert_protocol_stream(run: &Native) -> &serde_json::Value {
    assert!(!run.script.lines.is_empty());
    for line in &run.script.lines {
        assert!(
            line["greenlift"].is_string(),
            "not a protocol object: {line}"
        );
    }
    let last = run.script.lines.last().expect("a last line");
    assert_eq!(last["greenlift"], "done", "the last line ends the run");
    assert_eq!(last["run"], run.outcome.run_id.as_str());
    assert_eq!(last["outcome"], run.outcome.state().as_str());
    assert_eq!(
        run.script
            .lines
            .iter()
            .filter(|line| line["greenlift"] == "done")
            .count(),
        1,
        "one done per run"
    );
    last
}

#[test]
fn a_change_task_is_accepted_after_a_worker_spawn_and_a_reviewer_spawn() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Required,
        3,
        Plugin::Obeys,
        fixes_at_once,
        Some(prices()),
        |_| {},
    );
    assert!(
        matches!(run.outcome.terminal, Terminal::Accepted(_)),
        "expected acceptance, got {:?}",
        run.outcome
    );
    let spawns: Vec<_> = run
        .seen()
        .iter()
        .filter_map(|seen| match seen {
            Seen::Spawn {
                agent_id,
                agent_kind,
                subagent_type,
                model,
                cwd,
                ..
            } => Some((agent_id, agent_kind, subagent_type, model, cwd)),
            Seen::Continue { .. } | Seen::Stop { .. } => None,
        })
        .collect();
    let [(agent_id, worker, worker_type, model, worker_cwd), (reviewer_id, reviewer, reviewer_type, reviewer_model, reviewer_cwd)] =
        spawns.as_slice()
    else {
        panic!("a worker and a reviewer expected, saw {:?}", run.seen());
    };
    assert_eq!(worker.as_str(), "worker");
    assert_eq!(
        worker_type.as_str(),
        "greenlift:greenlift-worker-sonnet-default"
    );
    assert_eq!(model.as_str(), "sonnet");
    assert_eq!(reviewer.as_str(), "reviewer");
    assert_eq!(
        reviewer_type.as_str(),
        format!("greenlift:greenlift-reviewer-{reviewer_model}-default")
    );
    // The reviewer reads the review directory: the task worktree the
    // worker left its candidate in.
    assert_eq!(reviewer_cwd, worker_cwd);
    // The worker's dispatch row is native and names its agent.
    assert_eq!(
        dispatch_rows(&fixture, &run.outcome.run_id),
        vec![("native_run".to_string(), Some((*agent_id).clone()))]
    );
    // The reviewer's row is native too and names its agent, and its cost
    // is the price table's estimate, like the worker's.
    let conn = ledger_of(&fixture);
    let review_row: (String, Option<String>) = conn
        .query_row(
            "SELECT source, agent_id FROM dispatches WHERE run_id = ?1 AND attempt_id IS NULL",
            [run.outcome.run_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("one reviewer row");
    assert_eq!(
        review_row,
        ("native_run".to_string(), Some((*reviewer_id).clone()))
    );
    let review_kind: String = conn
        .query_row(
            "SELECT cost_kind FROM usage_events WHERE run_id = ?1 AND phase = 'review'",
            [run.outcome.run_id.as_str()],
            |row| row.get(0),
        )
        .expect("the review's usage row");
    assert!(
        review_kind.contains("EstimatedApiEquivalent"),
        "{review_kind}"
    );
    // One bind and one stop for each of the two agents.
    assert_eq!(run.script.bound, [BoundOutcome::Bound, BoundOutcome::Bound]);
    assert_eq!(
        run.script.stopped,
        [StoppedOutcome::Recorded, StoppedOutcome::Recorded]
    );
    let done = assert_protocol_stream(&run);
    let receipt = done["receipt"].as_str().expect("a receipt path");
    assert!(receipt.ends_with("receipt.json"), "{receipt}");
    assert_eq!(done["summary"]["files_changed"], 1, "{done}");
    assert_eq!(done["summary"]["insertions"], 0, "{done}");
    assert!(
        done["summary"]["deletions"].as_u64().unwrap_or(0) > 0,
        "{done}"
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_decomposed_task_spawns_its_planner_in_the_repository_before_its_worker() {
    let fixture = Fixture::new();
    let contract = TaskContract::from_json_str(
        &serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the obsolete entry point",
            "base_ref": "HEAD",
            "write_scope": ["src/**"],
            "acceptance": ["src/main.rs no longer exists"],
            "verification_profile": "profile",
            "decomposition": "propose",
        })
        .to_string(),
    )
    .expect("contract");
    let run = run_native_contract(
        &fixture,
        &contract,
        3,
        Cast {
            plugin: Plugin::Obeys,
            work: fixes_at_once,
        },
        Some(prices()),
        waits(Duration::from_secs(60)),
        |_| {},
    );
    assert!(
        matches!(run.outcome.terminal, Terminal::Accepted(_)),
        "expected acceptance, got {:?}",
        run.outcome
    );
    let spawns: Vec<_> = run
        .seen()
        .iter()
        .filter_map(|seen| match seen {
            Seen::Spawn {
                agent_kind,
                subagent_type,
                cwd,
                ..
            } => Some((agent_kind.as_str(), subagent_type.as_str(), cwd)),
            Seen::Continue { .. } | Seen::Stop { .. } => None,
        })
        .collect();
    let [("planner", planner_type, planner_cwd), ("worker", worker_type, _)] = spawns.as_slice()
    else {
        panic!("a planner then a worker expected, saw {:?}", run.seen());
    };
    assert_eq!(*planner_type, "greenlift:greenlift-planner-haiku-default");
    assert_eq!(*worker_type, "greenlift:greenlift-worker-sonnet-default");
    assert_eq!(*planner_cwd, &fixture.repo);
    // Every dispatch row of the run, the planner's included, is native
    // and names its agent; the planning usage is the price table's estimate.
    let conn = ledger_of(&fixture);
    let managed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM dispatches WHERE source != 'native_run' OR agent_id IS NULL",
            [],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(managed, 0, "every dispatch row is native with its agent");
    let planning_kind: String = conn
        .query_row(
            "SELECT cost_kind FROM usage_events WHERE phase = 'planning'",
            [],
            |row| row.get(0),
        )
        .expect("the planning usage row");
    assert!(
        planning_kind.contains("EstimatedApiEquivalent"),
        "{planning_kind}"
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_repair_continues_the_same_agent_and_an_escalation_spawns_on_the_next_model() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::Obeys,
        fixes_on_escalation,
        Some(prices()),
        |_| {},
    );
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(receipt),
    } = &run.outcome
    else {
        panic!("expected acceptance, got {:?}", run.outcome);
    };
    assert_eq!(receipt.attempts, 3);
    assert_eq!(
        receipt.models_used,
        vec!["claude-sonnet-5", "claude-fable-5"],
        "the models the agents reported"
    );
    let kinds: Vec<_> = run
        .seen()
        .iter()
        .map(|seen| match seen {
            Seen::Spawn {
                subagent_type,
                agent_id,
                ..
            } => format!("spawn {subagent_type} {agent_id}"),
            Seen::Continue { agent_id, .. } => format!("continue {agent_id}"),
            Seen::Stop { agent_id, .. } => {
                format!("stop {}", agent_id.as_deref().unwrap_or("(dispatch only)"))
            }
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            "spawn greenlift:greenlift-worker-sonnet-default ag1",
            "continue ag1",
            "spawn greenlift:greenlift-worker-fable-default ag2",
        ]
    );
    assert_eq!(
        dispatch_rows(&fixture, run_id),
        vec![
            ("native_run".to_string(), Some("ag1".to_string())),
            ("native_run".to_string(), Some("ag1".to_string())),
            ("native_run".to_string(), Some("ag2".to_string())),
        ]
    );
    assert_protocol_stream(&run);
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn usage_is_booked_from_the_reported_numbers_and_the_transcript_ids_are_recorded() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::Obeys,
        fixes_on_escalation,
        Some(prices()),
        |_| {},
    );
    assert!(matches!(run.outcome.terminal, Terminal::Accepted(_)));
    let rows = native_usage(&fixture, &run.outcome.run_id);
    // Per dispatch: the spawn reports 2 messages' worth, the continuation 1,
    // the escalation's fresh agent 2.
    let tokens: Vec<_> = rows.iter().map(|row| (row.0, row.1)).collect();
    assert_eq!(
        tokens,
        vec![
            (Some(20), Some(18)),
            (Some(10), Some(9)),
            (Some(20), Some(18))
        ],
        "each attempt books what its dispatch reported: {rows:?}"
    );
    let costs: Vec<_> = rows.iter().map(|row| row.2).collect();
    assert_eq!(costs, vec![Some(56), Some(28), Some(56)]);
    for row in &rows {
        assert!(
            row.3.contains("EstimatedApiEquivalent"),
            "booked as an estimate: {row:?}"
        );
        assert!(row.4.contains("estimated"), "{row:?}");
    }
    // The transcripts are read for their ids only, for a revert's sake.
    assert_eq!(
        booked_ids(&fixture),
        ["ag1-m1", "ag1-m2", "ag1-m3", "ag2-m1", "ag2-m2"]
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_missing_transcript_books_the_usage_and_says_rollback_ids_missing() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::LeavesNoTranscript,
        fixes_at_once,
        Some(prices()),
        |_| {},
    );
    assert!(matches!(run.outcome.terminal, Terminal::Accepted(_)));
    let rows = native_usage(&fixture, &run.outcome.run_id);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].0, rows[0].1, rows[0].2),
        (Some(20), Some(18), Some(56))
    );
    assert!(booked_ids(&fixture).is_empty());
    let events = std::fs::read_to_string(
        fixture
            .artifacts
            .join(run.outcome.run_id.as_str())
            .join("events.jsonl"),
    )
    .expect("events.jsonl");
    let missing: Vec<serde_json::Value> = events
        .lines()
        .map(|line| serde_json::from_str(line).expect("json"))
        .filter(|line: &serde_json::Value| line["event"]["what"] == "rollback_ids_missing")
        .collect();
    assert_eq!(missing.len(), 1, "{events}");
    assert_eq!(missing[0]["event"]["kind"], "decision");
    let [Seen::Spawn { dispatch_id, .. }] = run.seen() else {
        panic!("one spawn expected");
    };
    assert_eq!(missing[0]["event"]["reason"], dispatch_id.as_str());
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_stopped_reported_twice_books_once() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::StopsTwice,
        fixes_at_once,
        Some(prices()),
        |_| {},
    );
    assert!(matches!(run.outcome.terminal, Terminal::Accepted(_)));
    assert_eq!(
        run.script.stopped,
        [StoppedOutcome::Recorded, StoppedOutcome::AlreadyStopped]
    );
    let rows = native_usage(&fixture, &run.outcome.run_id);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].0, rows[0].1), (Some(20), Some(18)), "{rows:?}");
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_stopped_reported_before_the_bind_is_kept() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::StopsBeforeBound,
        fixes_at_once,
        Some(prices()),
        |_| {},
    );
    assert!(
        matches!(run.outcome.terminal, Terminal::Accepted(_)),
        "{:?}",
        run.outcome
    );
    assert_eq!(run.script.stopped, [StoppedOutcome::Recorded]);
    assert_eq!(run.script.bound, [BoundOutcome::Bound]);
    let rows = native_usage(&fixture, &run.outcome.run_id);
    assert_eq!((rows[0].0, rows[0].1), (Some(20), Some(18)), "{rows:?}");
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn without_a_price_table_the_cost_is_unknown_never_zero() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::Obeys,
        fixes_at_once,
        None,
        |_| {},
    );
    assert!(matches!(run.outcome.terminal, Terminal::Accepted(_)));
    let rows = native_usage(&fixture, &run.outcome.run_id);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, Some(20), "the tokens are still known");
    assert_eq!(rows[0].2, None, "an unpriced cost is not zero: {rows:?}");
    assert!(rows[0].4.contains("unknown"), "{rows:?}");
    std::fs::remove_dir_all(&fixture.dir).ok();
}

/// The test prices without the sonnet id: the model attempt 1 runs as.
fn prices_without_sonnet() -> PriceTable {
    let mut table = prices();
    table
        .models
        .retain(|price| price.ids != [concrete("sonnet")]);
    table
}

#[test]
fn an_unpriced_model_that_fails_verification_ends_blocked_with_no_second_dispatch() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::Obeys,
        fixes_on_escalation,
        Some(prices_without_sonnet()),
        |_| {},
    );
    let Terminal::Blocked { code, detail } = &run.outcome.terminal else {
        panic!("expected a blocked run, got {:?}", run.outcome);
    };
    assert_eq!(*code, BlockCode::NativeUnpriced);
    assert!(detail.contains("native_unpriced"), "{detail}");
    assert!(detail.contains("claude-sonnet-5"), "{detail}");
    assert!(detail.contains("[[pricing.models]]"), "{detail}");
    assert!(
        matches!(run.seen(), [Seen::Spawn { .. }]),
        "no request line after the first: {:?}",
        run.seen()
    );
    assert_eq!(
        dispatch_rows(&fixture, &run.outcome.run_id).len(),
        1,
        "no second admission request"
    );
    // The attempt itself was booked, its cost unknown.
    let rows = native_usage(&fixture, &run.outcome.run_id);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].2, None, "{rows:?}");
    assert!(
        rows[0].3.contains("EstimatedApiEquivalent"),
        "an unpriced native cost is still an estimate: {rows:?}"
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_priced_model_that_fails_verification_repairs_as_before() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::Obeys,
        fixes_on_escalation,
        Some(prices()),
        |_| {},
    );
    assert!(
        matches!(run.outcome.terminal, Terminal::Accepted(_)),
        "{:?}",
        run.outcome
    );
    assert!(
        run.seen()
            .iter()
            .any(|seen| matches!(seen, Seen::Continue { .. })),
        "the repair continued the agent: {:?}",
        run.seen()
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn an_attempt_accepted_with_an_unpriced_record_stays_accepted() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::Obeys,
        fixes_at_once,
        Some(prices_without_sonnet()),
        |_| {},
    );
    assert!(
        matches!(run.outcome.terminal, Terminal::Accepted(_)),
        "{:?}",
        run.outcome
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn an_attempt_with_no_booked_record_has_no_unpriced_model() {
    let result = LaunchResult {
        dispatch_id: "d".into(),
        ended: Ended::Exited(0),
        stdout: String::new(),
        stderr: String::new(),
        result_text: Some("done".into()),
        session_id: None,
        effective_model: Some("claude-sonnet-5".into()),
        usage: greenlift_policy::backend::UsageReport::unknown(),
        worker_claims_blockage: false,
        failure_detail: None,
        booked_message_ids: Vec::new(),
        unpriced: Vec::new(),
        lost_worker: None,
        looped: None,
        timed_out_stop: None,
    };
    assert_eq!(
        unpriced_native_model(&result),
        None,
        "no booked record, nothing to price"
    );
    let booked = LaunchResult {
        booked_message_ids: vec!["m1".into()],
        unpriced: vec!["claude-sonnet-5 has no [[pricing.models]] entry".into()],
        ..result
    };
    assert_eq!(
        unpriced_native_model(&booked),
        Some(vec![
            "claude-sonnet-5 has no [[pricing.models]] entry".to_string()
        ])
    );
}

/// The protocol requests among the lines a run wrote.
fn requests(lines: &mpsc::Receiver<String>) -> Vec<serde_json::Value> {
    lines
        .try_iter()
        .map(|line| serde_json::from_str(&line).expect("json"))
        .filter(|line: &serde_json::Value| {
            ["spawn", "continue", "stop"].contains(&line["greenlift"].as_str().unwrap_or_default())
        })
        .collect()
}

#[test]
fn no_bind_within_the_wait_ends_the_attempt_interrupted_and_the_run_stops() {
    let fixture = Fixture::new();
    let mut repo = fixture.repo_policy(vec![main_gone_check()], 3);
    repo.execution.max_wall_seconds = 60;
    let machine = fixture.machine_for(&repo);
    let gate = LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339);
    gate.native_hello(SESSION).expect("hello");
    let harness = MockBackend::new(|_| MockOutcome::default());
    let (wire, rx) = LineSink::wire();
    let backend = NativeBackend::new(
        &harness,
        &gate,
        Link {
            run_id: "run-under-test".into(),
            session_id: SESSION.to_string(),
            wire,
            projects_dir: None,
        },
        Waits {
            spawn: Duration::from_millis(600),
            hello_lapse: Duration::from_secs(60),
            transcript_lookups: 3,
        },
        Some(prices()),
    );
    let outcome = fixture.execute_presented(
        &fixture.contract(Review::Optional),
        &repo,
        &machine,
        &backend,
        &gate,
        Presented {
            wire: Wire::process(),
        },
    );
    let detail = interrupted_detail(&outcome);
    assert!(detail.contains("native_spawn_missing"), "{detail}");
    assert!(detail.contains("no session spawned it"), "{detail}");
    assert_eq!(
        requests(&rx).len(),
        1,
        "the request was asked once, and the run did not go on to a second attempt"
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_model_without_a_shipped_definition_ends_interrupted_before_any_spawn_line() {
    let fixture = Fixture::new();
    let mut repo = fixture.repo_policy(vec![main_gone_check()], 3);
    repo.models
        .get_mut(&Tier::Implementation)
        .expect("an implementation tier")
        .id = "claude-sonnet-5-5".into();
    let machine = fixture.machine_for(&repo);
    let gate = LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339);
    gate.native_hello(SESSION).expect("hello");
    let harness = MockBackend::new(|_| MockOutcome::default());
    let (wire, rx) = LineSink::wire();
    let backend = NativeBackend::new(
        &harness,
        &gate,
        Link {
            run_id: "run-under-test".into(),
            session_id: SESSION.to_string(),
            wire,
            projects_dir: None,
        },
        waits(Duration::from_secs(60)),
        Some(prices()),
    );
    let outcome = fixture.execute_presented(
        &fixture.contract(Review::Optional),
        &repo,
        &machine,
        &backend,
        &gate,
        Presented {
            wire: Wire::process(),
        },
    );
    let detail = interrupted_detail(&outcome);
    assert!(detail.contains("native_worker_missing"), "{detail}");
    assert!(detail.contains("claude-sonnet-5-5"), "{detail}");
    assert_eq!(requests(&rx).len(), 0, "nothing was written");
    std::fs::remove_dir_all(&fixture.dir).ok();
}

/// The request line cannot be written: the launch fails before any
/// agent exists, and the dispatch row still says what the
/// coordinator was told, `native_run`, with no agent.
#[test]
fn a_native_launch_that_fails_keeps_its_row_native() {
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("the plugin's pipe is gone"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::other("the plugin's pipe is gone"))
        }
    }
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let machine = fixture.machine_for(&repo);
    let gate = LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339);
    gate.native_hello(SESSION).expect("hello");
    let harness = MockBackend::new(|_| MockOutcome::default());
    let backend = NativeBackend::new(
        &harness,
        &gate,
        Link {
            run_id: "run-under-test".into(),
            session_id: SESSION.to_string(),
            wire: Wire::to(Broken),
            projects_dir: None,
        },
        waits(Duration::from_secs(60)),
        Some(prices()),
    );
    let outcome = fixture.execute_presented(
        &fixture.contract(Review::Optional),
        &repo,
        &machine,
        &backend,
        &gate,
        Presented {
            wire: Wire::process(),
        },
    );
    assert!(
        !matches!(outcome.terminal, Terminal::Accepted(_)),
        "{:?}",
        outcome.terminal
    );
    assert_eq!(
        dispatch_rows(&fixture, &outcome.run_id),
        vec![("native_run".to_string(), None)]
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn an_agent_reported_failed_ends_the_attempt_interrupted_and_the_stream_still_ends_done() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::AgentFails,
        fixes_at_once,
        Some(prices()),
        |_| {},
    );
    let detail = interrupted_detail(&run.outcome);
    assert!(detail.contains("failed"), "{detail}");
    let done = assert_protocol_stream(&run);
    assert_eq!(done["outcome"], "interrupted");
    // The failed agent's spend is still booked.
    let rows = native_usage(&fixture, &run.outcome.run_id);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, Some(20), "{rows:?}");
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn an_agent_that_never_stops_ends_at_the_wall_timeout() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::NeverStops,
        fixes_at_once,
        Some(prices()),
        // The attempt's wall time is what is left of the run's: one second.
        |repo| repo.execution.max_wall_seconds = 1,
    );
    let detail = interrupted_detail(&run.outcome);
    assert!(detail.contains("wall time"), "{detail}");
    let transitions = fixture
        .ledger
        .transitions(&run.outcome.run_id)
        .expect("history");
    assert!(
        transitions.iter().any(|transition| transition
            .detail
            .as_ref()
            .is_some_and(|detail| detail["timed_out"] == true)),
        "the wait was recorded as a timeout: {transitions:?}"
    );
    // The agent is told to stop: left running, it would go on editing the
    // attempt's worktree and spending what nothing books.
    assert!(
        run.seen()
            .iter()
            .any(|seen| matches!(seen, Seen::Stop { .. })),
        "a stop line on timeout: {:?}",
        run.seen()
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_session_whose_hello_lapses_ends_the_attempt_mod_gone() {
    let fixture = Fixture::new();
    let cast = Cast {
        plugin: Plugin::NeverStops,
        work: fixes_at_once,
    };
    let run = run_native_waiting(
        &fixture,
        Review::Optional,
        3,
        cast,
        Some(prices()),
        // The short clock: the plugin said hello once, at the start.
        waits(Duration::from_millis(400)),
        |_| {},
    );
    let detail = interrupted_detail(&run.outcome);
    assert!(detail.contains("mod_gone"), "{detail}");
    // relais#408: a lost worker may keep editing the worktree. The plugin may
    // still be reading the wire while its own calls fail, so greenlift asks it
    // to stop the dispatch's agent, as it does on a cancel or a timeout.
    let spawned: Vec<&String> = run
        .seen()
        .iter()
        .filter_map(|seen| match seen {
            Seen::Spawn { dispatch_id, .. } => Some(dispatch_id),
            _ => None,
        })
        .collect();
    assert!(
        run.seen().iter().any(|seen| matches!(
            seen,
            Seen::Stop { dispatch_id, .. } if spawned.contains(&dispatch_id)
        )),
        "a stop line for the spawned dispatch when the hello lapses: {:?}",
        run.seen()
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_run_cancelled_while_its_agent_runs_asks_the_plugin_to_stop_it() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::CancelsAfterBound,
        fixes_at_once,
        Some(prices()),
        |_| {},
    );
    assert!(
        matches!(run.outcome.terminal, Terminal::Cancelled { .. }),
        "expected a cancelled run, got {:?}",
        run.outcome
    );
    assert!(
        run.seen().iter().any(
            |seen| matches!(seen, Seen::Stop { agent_id: Some(agent_id), .. } if agent_id == "ag1")
        ),
        "the agent was asked to stop: {:?}",
        run.seen()
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

/// The mock backend is only a scripted agent: a run on it books what a
/// native run books, a dispatch row `native_run` and an estimated cost.
#[test]
fn a_run_on_the_mock_backend_books_native_rows_and_estimated_usage() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let machine = fixture.machine_for(&repo);
    let gate = LocalGate::new(ConcurrencyLimits::default(), greenlift_ledger::now_rfc3339);
    let backend = MockBackend::new(move |spec| {
        // The reviewer's tree has no such file to remove.
        std::fs::remove_file(spec.work_dir.join("src/main.rs")).ok();
        MockOutcome {
            result_text: Some("DONE\nFINDINGS: none".into()),
            exit_code: Some(0),
            usage: Some(greenlift_policy::backend::UsageReport {
                cost: greenlift_policy::backend::Cost::Estimated {
                    micros: MicroUsd::from_micros(7),
                },
                ..Default::default()
            }),
            ..Default::default()
        }
    });
    let outcome = fixture.execute_managed(
        &fixture.contract(Review::Required),
        &repo,
        &machine,
        &backend,
        &gate,
    );
    assert!(matches!(outcome.terminal, Terminal::Accepted(_)));
    let rows = dispatch_rows(&fixture, &outcome.run_id);
    assert_eq!(rows, vec![("native_run".to_string(), None)]);
    let conn = ledger_of(&fixture);
    let kinds: Vec<String> = conn
        .prepare("SELECT DISTINCT cost_kind FROM usage_events WHERE run_id = ?1")
        .expect("prepare")
        .query_map([outcome.run_id.as_str()], |row| row.get(0))
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("rows");
    assert_eq!(kinds.len(), 1, "{kinds:?}");
    assert!(kinds[0].contains("EstimatedApiEquivalent"), "{kinds:?}");
    std::fs::remove_dir_all(&fixture.dir).ok();
}

fn transitions_reasons(fixture: &Fixture, run: &Native) -> Vec<String> {
    fixture
        .ledger
        .transitions(&run.outcome.run_id)
        .expect("history")
        .iter()
        .map(|transition| transition.reason.as_str().to_string())
        .collect()
}

#[test]
fn a_looping_worker_is_stopped_and_the_next_attempt_runs() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::LoopsUntilStopped,
        fixes_for_the_second_agent,
        Some(prices()),
        |repo| {
            repo.execution.loop_threshold = Some(3);
        },
    );
    let seen = run.seen();
    let stop_at = seen
        .iter()
        .position(
            |entry| matches!(entry, Seen::Stop { agent_id: Some(agent), .. } if agent == "ag1"),
        )
        .unwrap_or_else(|| panic!("the looping agent was asked to stop: {seen:?}"));
    let second_spawn = seen
        .iter()
        .position(|entry| matches!(entry, Seen::Spawn { agent_id, .. } if agent_id == "ag2"))
        .unwrap_or_else(|| panic!("a second attempt spawned: {seen:?}"));
    assert!(stop_at < second_spawn, "{seen:?}");
    assert!(
        matches!(run.outcome.terminal, Terminal::Accepted(_)),
        "{:?}",
        run.outcome
    );
    assert!(
        transitions_reasons(&fixture, &run).contains(&"worker_looped".to_string()),
        "{:?}",
        transitions_reasons(&fixture, &run)
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_stop_that_is_never_acknowledged_ends_lost_with_no_second_attempt() {
    let fixture = Fixture::new();
    let run = run_native_waiting(
        &fixture,
        Review::Optional,
        3,
        Cast {
            plugin: Plugin::LoopsAndIgnoresStop,
            work: fixes_on_repair,
        },
        Some(prices()),
        Waits {
            spawn: Duration::from_secs(30),
            hello_lapse: Duration::from_secs(60),
            transcript_lookups: 3,
        },
        |repo| {
            repo.execution.loop_threshold = Some(3);
            // The unacknowledged stop waits until the attempt's wall time
            // ends (never past the spawn wait): a short wall keeps the test
            // quick while the spawn wait stays generous on a loaded runner.
            repo.execution.max_wall_seconds = 5;
        },
    );
    let detail = interrupted_detail(&run.outcome);
    assert!(detail.contains("stop_unacknowledged"), "{detail}");
    assert!(!detail.contains("mod_gone"), "{detail}");
    let spawns = run
        .seen()
        .iter()
        .filter(|entry| matches!(entry, Seen::Spawn { .. }))
        .count();
    assert_eq!(spawns, 1, "{:?}", run.seen());
    assert!(
        !transitions_reasons(&fixture, &run).contains(&"worker_looped".to_string()),
        "{:?}",
        transitions_reasons(&fixture, &run)
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_continuation_does_not_inherit_the_loop_of_an_earlier_attempt() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::OlderLoopThenOneMoreFailure,
        fixes_on_repair,
        Some(prices()),
        |repo| {
            repo.execution.loop_threshold = Some(4);
        },
    );
    assert!(
        run.seen()
            .iter()
            .any(|entry| matches!(entry, Seen::Continue { .. })),
        "the repair continued the agent: {:?}",
        run.seen()
    );
    assert!(
        !run.seen()
            .iter()
            .any(|entry| matches!(entry, Seen::Stop { .. })),
        "{:?}",
        run.seen()
    );
    assert!(matches!(run.outcome.terminal, Terminal::Accepted(_)));
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn with_the_threshold_unset_a_looping_transcript_runs_to_the_wall_timeout() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::LoopsAndIgnoresStop,
        fixes_on_repair,
        Some(prices()),
        // The first transcript lookup is about 1 s in (4 polls of 250 ms);
        // the run must still be live then, on a loaded runner too.
        |repo| repo.execution.max_wall_seconds = 5,
    );
    let detail = interrupted_detail(&run.outcome);
    assert!(detail.contains("wall time"), "{detail}");
    assert_eq!(run.shadow.len(), 1, "{:?}", run.shadow);
    assert!(
        run.shadow[0].starts_with("greenlift: shadow: would stop attempt 1: make test x3"),
        "{:?}",
        run.shadow
    );
    assert!(
        !transitions_reasons(&fixture, &run).contains(&"worker_looped".to_string()),
        "{:?}",
        transitions_reasons(&fixture, &run)
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

/// Fixes the tree once the prompt says the previous worker repeated itself.
fn fixes_after_a_loop(tree: &Path, prompt: &str) {
    if prompt.contains("repeat") {
        std::fs::remove_file(tree.join("src/main.rs")).expect("fix");
    }
}

/// The usage of every transcript under the projects directory, each message
/// counted once at its last (largest) write: input and output tokens.
fn transcript_usage(fixture: &Fixture) -> (i64, i64) {
    let subagents = fixture
        .dir
        .join("projects")
        .join("-slug")
        .join(SESSION)
        .join("subagents");
    let mut last: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for entry in std::fs::read_dir(subagents).expect("subagents").flatten() {
        let content = std::fs::read_to_string(entry.path()).expect("transcript");
        for line in content.lines() {
            let record: serde_json::Value = serde_json::from_str(line).expect("json");
            let usage = &record["message"]["usage"];
            if let Some(id) = record["message"]["id"].as_str() {
                last.insert(
                    id.to_string(),
                    (
                        usage["input_tokens"].as_i64().unwrap_or(0),
                        usage["output_tokens"].as_i64().unwrap_or(0),
                    ),
                );
            }
        }
    }
    last.values()
        .fold((0, 0), |(input, output), (input_tokens, output_tokens)| {
            (input + input_tokens, output + output_tokens)
        })
}

#[test]
fn a_continued_repair_that_loops_books_the_transcript_usage_once() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Off,
        3,
        Plugin::ContinuationLoops,
        fixes_after_a_loop,
        Some(prices()),
        |repo| {
            repo.execution.loop_threshold = Some(3);
        },
    );
    assert!(
        run.seen()
            .iter()
            .any(|entry| matches!(entry, Seen::Continue { agent_id, .. } if agent_id == "ag1")),
        "the repair continued the first agent: {:?}",
        run.seen()
    );
    assert!(
        transitions_reasons(&fixture, &run).contains(&"worker_looped".to_string()),
        "{:?}",
        transitions_reasons(&fixture, &run)
    );
    let rows = native_usage(&fixture, &run.outcome.run_id);
    let booked = rows.iter().fold((0, 0), |(input, output), row| {
        (input + row.0.unwrap_or(0), output + row.1.unwrap_or(0))
    });
    assert_eq!(booked, transcript_usage(&fixture), "{rows:?}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_loop_after_a_failed_verification_replaces_its_failures_in_the_next_prompt() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Off,
        3,
        Plugin::ContinuationLoops,
        fixes_after_a_loop,
        Some(prices()),
        |repo| {
            repo.execution.loop_threshold = Some(3);
        },
    );
    assert!(
        matches!(run.outcome.terminal, Terminal::Accepted(_)),
        "{:?}",
        run.outcome
    );
    let prompts = &run.script.prompts;
    assert_eq!(prompts.len(), 3, "{prompts:?}");
    assert!(prompts[1].contains("failed verification"), "{}", prompts[1]);
    let third = &prompts[2];
    assert!(third.contains("`make test`"), "{third}");
    assert!(!third.contains("failed verification"), "{third}");
    assert!(!third.contains("the same checks failed"), "{third}");
    assert!(!third.contains("mod_gone"), "{third}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_secret_in_a_looping_command_is_not_stored_in_the_transition() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Off,
        3,
        Plugin::LoopsOnASecret,
        fixes_after_a_loop,
        Some(prices()),
        |repo| {
            repo.execution.loop_threshold = Some(3);
        },
    );
    let transitions = fixture
        .ledger
        .transitions(&run.outcome.run_id)
        .expect("history");
    let looped = transitions
        .iter()
        .find(|transition| transition.reason == "worker_looped")
        .expect("a worker_looped transition");
    let stored = format!("{:?}", looped.detail);
    assert!(stored.contains("curl"), "{stored}");
    assert!(!stored.contains("s3cretToken9z"), "{stored}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_shadow_line_names_the_runners_attempt_after_a_dispatch_that_never_waited() {
    let fixture = Fixture::new();
    let contract = fixture.contract(Review::Optional);
    let run = run_native_launching(
        &fixture,
        &contract,
        3,
        Cast {
            plugin: Plugin::LoopsUntilShadowThenStops,
            work: fixes_on_repair,
        },
        Some(prices()),
        Launching {
            waits: waits(Duration::from_secs(60)),
            refusal: Refusal::TheFirstDispatch,
        },
        // A ceiling only: the plugin reports stopped once the shadow line
        // is said, so the run ends well before it.
        |repo| repo.execution.max_wall_seconds = 15,
    );
    assert_eq!(run.shadow.len(), 1, "{:?} {:?}", run.shadow, run.outcome);
    assert!(
        run.shadow[0].starts_with("greenlift: shadow: would stop attempt 2: make test x3"),
        "{:?}",
        run.shadow
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn with_the_threshold_set_a_looping_worker_is_stopped_without_a_shadow_line() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::LoopsUntilStopped,
        fixes_for_the_second_agent,
        Some(prices()),
        |repo| {
            repo.execution.loop_threshold = Some(3);
        },
    );
    assert!(
        run.seen().iter().any(
            |entry| matches!(entry, Seen::Stop { agent_id: Some(agent), .. } if agent == "ag1")
        ),
        "{:?}",
        run.seen()
    );
    assert!(run.shadow.is_empty(), "{:?}", run.shadow);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_run_cancelled_while_a_stop_is_pending_ends_cancelled_before_the_spawn_wait() {
    let fixture = Fixture::new();
    let began = std::time::Instant::now();
    let run = run_native_waiting(
        &fixture,
        Review::Off,
        3,
        Cast {
            plugin: Plugin::LoopsAndCancelsOnStop,
            work: fixes_on_repair,
        },
        Some(prices()),
        Waits {
            spawn: Duration::from_secs(60),
            hello_lapse: Duration::from_secs(120),
            transcript_lookups: 3,
        },
        |repo| {
            repo.execution.loop_threshold = Some(3);
        },
    );
    assert!(
        matches!(run.outcome.terminal, Terminal::Cancelled { .. }),
        "{:?}",
        run.outcome
    );
    assert!(
        began.elapsed() < Duration::from_secs(30),
        "the cancelled stop waited out the spawn wait: {:?}",
        began.elapsed()
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_stop_never_acknowledged_ends_at_the_wall_time_not_the_spawn_wait() {
    let fixture = Fixture::new();
    let began = std::time::Instant::now();
    let run = run_native_waiting(
        &fixture,
        Review::Off,
        3,
        Cast {
            plugin: Plugin::LoopsAndIgnoresStop,
            work: fixes_on_repair,
        },
        Some(prices()),
        Waits {
            spawn: Duration::from_secs(60),
            hello_lapse: Duration::from_secs(120),
            transcript_lookups: 3,
        },
        |repo| {
            repo.execution.loop_threshold = Some(3);
            repo.execution.max_wall_seconds = 2;
        },
    );
    assert!(
        began.elapsed() < Duration::from_secs(30),
        "{:?}",
        began.elapsed()
    );
    let detail = interrupted_detail(&run.outcome);
    assert!(detail.contains("stop_unacknowledged"), "{detail}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_contract_threshold_of_zero_turns_the_guard_off_with_no_stop_and_no_shadow_line() {
    let fixture = Fixture::new();
    let mut contract = fixture.contract(Review::Optional);
    contract.limits.loop_threshold = Some(0);
    let run = run_native_contract(
        &fixture,
        &contract,
        3,
        Cast {
            plugin: Plugin::LoopsAndIgnoresStop,
            work: fixes_on_repair,
        },
        Some(prices()),
        waits(Duration::from_secs(60)),
        |repo| {
            repo.execution.loop_threshold = Some(3);
            repo.execution.max_wall_seconds = 1;
        },
    );
    let detail = interrupted_detail(&run.outcome);
    assert!(detail.contains("wall time"), "{detail}");
    assert!(run.shadow.is_empty(), "{:?}", run.shadow);
    assert!(run.guard_off.is_empty(), "{:?}", run.guard_off);
    assert!(
        !transitions_reasons(&fixture, &run).contains(&"worker_looped".to_string()),
        "{:?}",
        transitions_reasons(&fixture, &run)
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_transcript_that_is_never_found_says_the_guard_is_off_once() {
    let fixture = Fixture::new();
    let run = run_native_waiting(
        &fixture,
        Review::Optional,
        1,
        Cast {
            plugin: Plugin::NeverStopsWithoutTranscript,
            work: fixes_on_repair,
        },
        Some(prices()),
        Waits {
            transcript_lookups: 2,
            ..waits(Duration::from_secs(60))
        },
        // The plugin reports the agent stopped as soon as the guard-off line
        // is said, so the run ends then; this wall time is only a ceiling.
        |repo| repo.execution.max_wall_seconds = 15,
    );
    assert_eq!(
        run.guard_off,
        vec!["greenlift: loop guard off for attempt 1: transcript not found".to_string()],
        "{:?}",
        run.outcome
    );
    assert!(run.shadow.is_empty(), "{:?}", run.shadow);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn what_a_stopped_agent_writes_later_is_not_booked_to_the_next_attempt() {
    let fixture = Fixture::new();
    let run = run_native(
        &fixture,
        Review::Optional,
        3,
        Plugin::WritesAfterItsStop,
        fixes_for_the_second_agent,
        Some(prices()),
        |repo| {
            repo.execution.loop_threshold = Some(3);
        },
    );
    assert!(
        transitions_reasons(&fixture, &run).contains(&"worker_looped".to_string()),
        "{:?}",
        transitions_reasons(&fixture, &run)
    );
    let rows = native_usage(&fixture, &run.outcome.run_id);
    let booked_input: i64 = rows.iter().map(|row| row.0.unwrap_or(0)).sum();
    let (written_input, _) = transcript_usage(&fixture);
    let late = i64::try_from(LATE_INPUT_TOKENS).expect("fits");
    assert_eq!(booked_input, written_input - late, "{rows:?}");
    // holds-until: the scripted plugin shares one path between both attempts' trees, so the
    // late file cannot be told from the second attempt's own; a harness with separate trees
    // asserts its absence from the second attempt's snapshot.
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

fn leaves_the_tree_alone(_tree: &Path, _prompt: &str) {}

/// Whether the policy lets greenlift answer a timed-out run itself
/// (`[execution] verify_timed_out`).
#[derive(Clone, Copy)]
enum TimeoutSettle {
    On,
    Off,
}

fn timed_out_run(plugin: Plugin, work: Work, fixture: &Fixture) -> Native {
    timed_out_run_settling(plugin, work, fixture, TimeoutSettle::Off)
}

fn timed_out_run_settling(
    plugin: Plugin,
    work: Work,
    fixture: &Fixture,
    settle: TimeoutSettle,
) -> Native {
    run_native_waiting(
        fixture,
        Review::Off,
        3,
        Cast { plugin, work },
        Some(prices()),
        Waits {
            spawn: Duration::from_secs(30),
            hello_lapse: Duration::from_secs(120),
            transcript_lookups: 3,
        },
        |repo| {
            repo.execution.max_wall_seconds = 3;
            repo.execution.verify_timed_out = matches!(settle, TimeoutSettle::On);
        },
    )
}

fn process_crash_detail(fixture: &Fixture, run: &Native) -> serde_json::Value {
    fixture
        .ledger
        .transitions(&run.outcome.run_id)
        .expect("history")
        .into_iter()
        .find(|transition| transition.reason == "process_crash")
        .and_then(|transition| transition.detail)
        .expect("a process_crash transition with a detail")
}

#[test]
fn a_worker_that_edits_then_outlives_its_wall_time_and_acks_the_stop_leaves_a_candidate() {
    let fixture = Fixture::new();
    let run = timed_out_run(Plugin::NeverStopsAcksStop, fixes_at_once, &fixture);
    interrupted_detail(&run.outcome);
    let candidates = fixture
        .ledger
        .candidate_attempts(&run.outcome.run_id)
        .expect("candidates");
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    let (index, sha) = &candidates[0];
    let artifacts = fixture.artifacts.join(run.outcome.run_id.as_str());
    assert!(artifacts.join(format!("candidate-{index}.patch")).is_file());
    assert!(artifacts.join("candidate-latest.patch").is_file());
    assert_eq!(
        std::fs::read_to_string(artifacts.join(format!("candidate-{index}.sha"))).expect("sha"),
        *sha
    );
    let detail = process_crash_detail(&fixture, &run);
    assert_eq!(detail["timed_out"], true, "{detail}");
    assert_eq!(detail["candidate"], serde_json::json!(sha), "{detail}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_timed_out_worker_with_a_candidate_is_answered_by_greenlift_with_a_verify_successor() {
    let fixture = Fixture::new();
    let run = timed_out_run_settling(
        Plugin::NeverStopsAcksStop,
        fixes_at_once,
        &fixture,
        TimeoutSettle::On,
    );
    let id = run.outcome.run_id.clone();
    assert!(
        matches!(run.outcome.terminal, Terminal::Cancelled { .. }),
        "the caller sees the resolved end: {:?}",
        run.outcome.terminal
    );
    assert_eq!(
        fixture.ledger.run_status(&id).expect("status"),
        Some(State::Cancelled)
    );
    let decision = fixture
        .ledger
        .decision_of_run(&id)
        .expect("read")
        .expect("a decision row");
    assert_eq!(decision.resolution, Some(Reason::DecisionRevised));
    assert_eq!(decision.actor.as_deref(), Some("greenlift"));
    assert!(
        decision
            .note
            .as_deref()
            .is_some_and(|note| note.starts_with("timed_out_verify_queued: ")),
        "{decision:?}"
    );
    let intent = fixture
        .ledger
        .intent_of_decision(&id)
        .expect("read")
        .expect("a successor intent");
    let contract = TaskContract::from_json_str(&intent.contract_json).expect("contract");
    assert!(contract.is_verify());
    assert!(contract.review >= Review::Required);
    assert!(intent.scope_delta.is_empty());
    let candidates = fixture.ledger.candidate_attempts(&id).expect("candidates");
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    assert_eq!(
        intent
            .candidate
            .as_ref()
            .map(|candidate| candidate.source_run.as_str()),
        Some(id.as_str())
    );
    let worktree = crate::runner::worktree_root(&fixture.artifacts).join(id.as_str());
    assert!(
        !worktree.join("task").exists(),
        "the timed-out run's worktree is retired"
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_timed_out_worker_is_not_answered_when_the_policy_key_is_off_or_there_is_no_candidate() {
    let fixture = Fixture::new();
    let off = timed_out_run_settling(
        Plugin::NeverStopsAcksStop,
        fixes_at_once,
        &fixture,
        TimeoutSettle::Off,
    );
    assert!(fixture
        .ledger
        .intent_of_decision(&off.outcome.run_id)
        .expect("read")
        .is_none());
    assert_eq!(
        fixture
            .ledger
            .run_status(&off.outcome.run_id)
            .expect("status"),
        Some(State::Interrupted)
    );
    let open = fixture
        .ledger
        .decision_of_run(&off.outcome.run_id)
        .expect("read")
        .expect("the decision stays open");
    assert!(open.resolution.is_none(), "{open:?}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless

    let fixture = Fixture::new();
    let none = timed_out_run_settling(
        Plugin::NeverStops,
        fixes_at_once,
        &fixture,
        TimeoutSettle::On,
    );
    assert!(fixture
        .ledger
        .intent_of_decision(&none.outcome.run_id)
        .expect("read")
        .is_none());
    assert_eq!(
        fixture
            .ledger
            .run_status(&none.outcome.run_id)
            .expect("status"),
        Some(State::Interrupted)
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_timed_out_worker_that_never_acks_the_stop_leaves_no_candidate() {
    let fixture = Fixture::new();
    let run = timed_out_run(Plugin::NeverStops, fixes_at_once, &fixture);
    interrupted_detail(&run.outcome);
    assert!(fixture
        .ledger
        .candidate_attempts(&run.outcome.run_id)
        .expect("candidates")
        .is_empty());
    let detail = process_crash_detail(&fixture, &run);
    assert_eq!(detail["timed_out"], true, "{detail}");
    assert!(detail.get("candidate").is_none(), "{detail}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_timed_out_worker_that_changed_nothing_leaves_no_candidate() {
    let fixture = Fixture::new();
    let run = timed_out_run(Plugin::NeverStopsAcksStop, leaves_the_tree_alone, &fixture);
    interrupted_detail(&run.outcome);
    assert!(fixture
        .ledger
        .candidate_attempts(&run.outcome.run_id)
        .expect("candidates")
        .is_empty());
    let detail = process_crash_detail(&fixture, &run);
    assert!(detail.get("candidate").is_none(), "{detail}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_run_cancelled_during_the_timed_out_stop_wait_ends_cancelled_with_no_candidate() {
    let fixture = Fixture::new();
    let run = timed_out_run(Plugin::LoopsAndCancelsOnStop, fixes_at_once, &fixture);
    assert!(
        matches!(run.outcome.terminal, Terminal::Cancelled { .. }),
        "{:?}",
        run.outcome
    );
    assert!(fixture
        .ledger
        .candidate_attempts(&run.outcome.run_id)
        .expect("candidates")
        .is_empty());
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

fn storage_full_script(
    after: Option<greenlift_core::storage_full::Site>,
    site: greenlift_core::storage_full::Site,
    ballast: &Path,
) -> greenlift_core::storage_full::failpoint::Script {
    use greenlift_core::storage_full::failpoint::{BallastProbe, Fire, Script};
    Script {
        fires: vec![Fire { site, after }],
        probe: Some(Arc::new(BallastProbe {
            ballast: ballast.to_path_buf(),
            low: 1 << 30,
            high: 50 << 30,
            keeps_blocks: false,
        })),
        ..Script::default()
    }
}

#[test]
fn a_failure_before_the_publication_leaves_no_selectable_candidate_on_either_path() {
    use greenlift_core::storage_full::Site;
    for (plugin, label) in [
        (Plugin::NeverStopsAcksStop, "timed out"),
        (Plugin::Obeys, "verifying"),
    ] {
        for site in [Site::Snapshot, Site::Patch, Site::Ledger] {
            let fixture = Fixture::new();
            let ballast = fixture.dir.join(greenlift_core::storage_full::BALLAST_FILE);
            std::fs::write(&ballast, vec![0u8; 4096]).expect("ballast");
            let after = (site == Site::Ledger).then_some(Site::Snapshot);
            let _armed = greenlift_core::storage_full::failpoint::arm(storage_full_script(
                after, site, &ballast,
            ));
            let run = if plugin == Plugin::Obeys {
                run_native(
                    &fixture,
                    Review::Off,
                    3,
                    plugin,
                    fixes_at_once,
                    Some(prices()),
                    |_| {},
                )
            } else {
                timed_out_run(plugin, fixes_at_once, &fixture)
            };
            assert!(
                matches!(
                    &run.outcome.terminal,
                    Terminal::BlockedBy {
                        reason: Reason::GreenliftStorageFull,
                        ..
                    }
                ),
                "{label} {site:?}: a full disk still stops the run: {:?}",
                run.outcome.terminal
            );
            assert!(
                fixture
                    .ledger
                    .candidate_attempts(&run.outcome.run_id)
                    .expect("candidates")
                    .is_empty(),
                "{label} {site:?}: no selectable candidate"
            );
            if site == Site::Ledger {
                let written = fixture.artifacts.join(run.outcome.run_id.as_str());
                assert!(
                    written.join("candidate-1.patch").is_file()
                        && written.join("candidate-1.sha").is_file(),
                    "{label}: the failure lands after the artifact files"
                );
            }
            {
                let full = fixture
                    .ledger
                    .transitions(&run.outcome.run_id)
                    .expect("history")
                    .into_iter()
                    .find(|transition| transition.reason == "greenlift_storage_full")
                    .and_then(|transition| transition.detail)
                    .expect("the storage-full transition");
                assert!(
                    full["candidate"].is_null(),
                    "{label} {site:?}: last_snapshot is unchanged: {full}"
                );
            }
            std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
        }
    }
}

/// What the scripted mock worker's second launch does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SecondAttempt {
    TimesOut,
    Completes,
}

fn timed_out_mock(
    second_attempt: SecondAttempt,
    work: impl Fn(&std::path::Path, usize) + Send + Sync + 'static,
) -> MockBackend {
    let launches = std::sync::atomic::AtomicUsize::new(0);
    MockBackend::new(move |spec| {
        let attempt = launches.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        work(&spec.work_dir, attempt);
        let timed_out = second_attempt == SecondAttempt::TimesOut && attempt >= 2;
        MockOutcome {
            result_text: (!timed_out).then(|| "DONE".to_string()),
            exit_code: Some(0),
            timed_out,
            timed_out_stop: timed_out
                .then_some(greenlift_policy::backend::TimedOutStop { agent: None }),
            usage: Some(usage(100)),
            ..Default::default()
        }
    })
}

#[test]
fn a_candidate_that_cannot_be_published_leaves_the_earlier_one_selectable() {
    let fixture = Fixture::new();
    let run_id = fixture.ids.run_id().expect("run id");
    let artifacts = fixture.artifacts.join(run_id.as_str());
    let blocked = artifacts.join("candidate-2.patch");
    std::fs::create_dir_all(blocked.join("in-the-way")).expect("a directory where the patch goes");
    let backend = timed_out_mock(SecondAttempt::TimesOut, |tree, attempt| {
        std::fs::write(
            tree.join("src").join(format!("tick-{attempt}.txt")),
            "edit\n",
        )
        .expect("edit");
    });
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let outcome = fixture.execute_as(
        Some(run_id.clone()),
        &fixture.contract(Review::Off),
        &repo,
        &backend,
    );
    interrupted_detail(&outcome);
    let candidates = fixture
        .ledger
        .candidate_attempts(&run_id)
        .expect("candidates");
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    assert_eq!(candidates[0].0, 1);
    assert_eq!(
        std::fs::read(artifacts.join("candidate-latest.patch")).expect("latest"),
        std::fs::read(artifacts.join("candidate-1.patch")).expect("first patch"),
        "the latest patch still names the selectable candidate"
    );
    let crash = fixture
        .ledger
        .transitions(&run_id)
        .expect("history")
        .into_iter()
        .find(|transition| transition.reason == "process_crash")
        .and_then(|transition| transition.detail)
        .expect("a process_crash detail");
    assert_eq!(crash["timed_out"], true, "{crash}");
    assert!(crash.get("candidate").is_none(), "{crash}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_normal_candidate_that_cannot_be_published_leaves_the_earlier_one_selectable() {
    let fixture = Fixture::new();
    let run_id = fixture.ids.run_id().expect("run id");
    let artifacts = fixture.artifacts.join(run_id.as_str());
    std::fs::create_dir_all(artifacts.join("candidate-2.patch").join("in-the-way"))
        .expect("a directory where the patch goes");
    let backend = timed_out_mock(SecondAttempt::Completes, |tree, attempt| {
        std::fs::write(
            tree.join("src").join(format!("tick-{attempt}.txt")),
            "edit\n",
        )
        .expect("edit");
    });
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    // The fixture expects an outcome; an unpublishable candidate is an error.
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture.execute_as(
            Some(run_id.clone()),
            &fixture.contract(Review::Off),
            &repo,
            &backend,
        )
    }));
    if let Ok(outcome) = &ran {
        assert!(
            !matches!(outcome.terminal, Terminal::Accepted(_)),
            "{outcome:?}"
        );
    }
    let candidates = fixture
        .ledger
        .candidate_attempts(&run_id)
        .expect("candidates");
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    assert_eq!(candidates[0].0, 1);
    assert_eq!(
        std::fs::read(artifacts.join("candidate-latest.patch")).expect("latest"),
        std::fs::read(artifacts.join("candidate-1.patch")).expect("first patch"),
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}
