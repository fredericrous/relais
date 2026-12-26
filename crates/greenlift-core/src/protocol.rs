//! A run's protocol channel and its events (SPEC §29).
//!
//! Nothing a run does is out of sight: every step is an [`Event`], numbered
//! within its run, appended to `<artifacts>/<run>/events.jsonl` whether or
//! not a reader is attached, and — under `greenlift run --protocol` — written
//! as one JSON line to the real stdout, which that flag keeps for protocol
//! lines only. Every other byte the process writes, to stdout or to stderr,
//! goes to stderr, and is mirrored into the run's `events.jsonl` as a
//! `stderr` event once the run's artifacts directory is known.
//!
//! A leaf module: it knows no run state, only what an event says.

use std::fs::{File, OpenOptions};
#[cfg(unix)]
use std::io::BufRead;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
#[cfg(unix)]
use std::thread::JoinHandle;
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use serde::Serialize;

use crate::money::CostCompleteness;

/// The most text one `output` event carries.
pub const OUTPUT_CHUNK_BYTES: usize = 4 * 1024;

/// The most output text one check puts into events, in all. The rest is
/// counted, never buffered; the full log stays in the artifacts directory.
pub const OUTPUT_BUDGET_BYTES: u64 = 64 * 1024;

/// How often a running check's new output is merged into events.
pub const OUTPUT_MERGE: Duration = Duration::from_millis(100);

/// How often a wait on a check or a worker says it is alive.
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(60);

/// The most text one `stderr` event carries; a longer line is cut.
#[cfg(unix)]
const STDERR_TEXT_BYTES: usize = 4 * 1024;

/// The longest stretch read from the pipe as one line, so a stream with no
/// newline in it cannot grow a buffer without limit.
#[cfg(unix)]
const STDERR_LINE_BYTES: u64 = 64 * 1024;

/// How long [`Channel::close`] waits for the mirror to drain the pipe.
#[cfg(unix)]
const DRAIN_WAIT: Duration = Duration::from_secs(2);

/// What kind of agent a dispatch is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Worker,
    Reviewer,
    Planner,
}

/// The tokens a dispatch reported; a field the harness did not report is
/// `null`, never zero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TokenUsage {
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cache_read_tokens: Option<i64>,
    pub cache_write_tokens: Option<i64>,
}

/// What a figure of money is, and how well it is known: `booked` is
/// micro-USD, `null` when nothing was reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CostFigure {
    pub booked: Option<i64>,
    pub completeness: CostCompleteness,
}

/// One thing a run did.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// A state transition, as the ledger records it.
    Phase {
        state: String,
        reason: String,
        detail: serde_json::Value,
    },
    /// A step of the run that is not a state transition: preflight, the
    /// baseline, the task worktree and its setup, the review, the
    /// receipt. A second `step` of the same name updates its detail.
    Step {
        name: String,
        detail: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_attempts: Option<u32>,
    },
    DispatchStarted {
        dispatch: String,
        agent_kind: AgentKind,
        /// The attempt's number, for a worker; reviews and plans have none.
        attempt: Option<u32>,
        model: String,
        effort: Option<String>,
    },
    DispatchEnded {
        dispatch: String,
        /// The agent that ran it, when one was bound: a repair continues
        /// the same agent under a new dispatch, so a reader rebuilding the
        /// timeline can tell one agent from two.
        #[serde(skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        outcome: String,
        usage: Option<TokenUsage>,
        cost: Option<CostFigure>,
    },
    /// What one usage event booked.
    Cost {
        booked: Option<i64>,
        completeness: CostCompleteness,
        /// Why the cost is unknown, when a model could not be priced: the
        /// pricing table's reason, with the model name sanitized.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unpriced_reason: Option<String>,
    },
    CheckStarted {
        label: String,
        argv: Vec<String>,
    },
    /// A piece of a running check's output. `elided_bytes` counts what was
    /// left out of the events (the log has it all).
    Output {
        label: String,
        text: String,
        elided_bytes: u64,
    },
    CheckEnded {
        label: String,
        exit: Option<i32>,
        duration_ms: u64,
        /// The gate ids an `amont run --stamp` passed under `warn` when that
        /// is why it exited 4: the check is a pass (f167). Omitted when
        /// empty, so a reader that predates it sees the stream unchanged.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        passed_under_warn: Vec<String>,
    },
    /// A check this verification did not run: its pass is carried over from
    /// attempt `from` (its log prefix), which ran it on the same candidate.
    /// Sent once per carried check, in profile order, after the last check
    /// that did run has ended.
    CheckCarried {
        label: String,
        from: String,
    },
    /// The run chose to repair, escalate, review or stop.
    Decision {
        what: String,
        reason: String,
    },
    Outcome {
        state: String,
        receipt: Option<String>,
        /// What the run's last candidate changed, when it kept one: the
        /// pane's outcome row, and a timeline rebuilt from the events.
        #[serde(skip_serializing_if = "Option::is_none")]
        summary: Option<Summary>,
        /// Why the run ended this way, as a sentence: a reap (a process other
        /// than the driver ended it) or greenlift settling a test-only scope
        /// overflow itself (the state is then the resolved one, `cancelled`).
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// The successor intent greenlift recorded when it answered a
        /// test-only scope overflow itself (SPEC §8); the outcome's state is
        /// then `cancelled`, and the plugin launches the intent (through
        /// `startIntent`, without a decide prompt) while a CLI run prints
        /// the command that does.
        #[serde(skip_serializing_if = "Option::is_none")]
        successor_intent: Option<SuccessorRef>,
    },
    /// Something about the machine the run could not check and went on
    /// without: `what` names it (`kind` is the event's own tag), `detail`
    /// says what happened.
    EnvironmentWarning {
        what: String,
        detail: String,
    },
    /// A command is queued for a lease: every 30 s while it waits.
    /// `class` is `heavy_local` for the coordinator's tokens and
    /// `host_slot` for the shared flock slots (whose position is not
    /// observable, so it is 0), and `coordinator_unreachable` while the
    /// coordinator cannot be reached and the runner retries (position 0,
    /// `waited_s` the time since the first failure).
    WaitingForSlot {
        class: String,
        position: usize,
        waited_s: u64,
        /// For `host_slot`: who holds the slots, where they said so
        /// (`greenlift: cargo test (amont-wt-x, 4m)`). Absent otherwise, and
        /// from a runner older than the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        behind: Option<String>,
    },
    /// A command waits for the disk floor: every 30 s while it waits.
    /// `volume` is a path on the volume that holds it, the byte counts are
    /// what is available there, the floor, and what running leases have
    /// set aside (SPEC §23).
    WaitingForDisk {
        volume: String,
        available: u64,
        floor: u64,
        reserved: u64,
    },
    /// A check failed and then passed on a retry: a pass, marked flaky.
    /// `attempts` is how many times it ran.
    Flaky {
        label: String,
        attempts: u32,
        /// Why the check ran again, when it was not a declared retry:
        /// `timed_out_then_passed`.
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// The runner is alive while it waits on a check or a worker: every
    /// [`HEARTBEAT_INTERVAL`]. `alive_at` is when the timer thread spoke;
    /// `progress_at` is when the wait last moved, and `signal` says by what
    /// (`log_bytes`, `worker_event` or `cpu`; `null` when nothing has moved
    /// since the wait began). Alive with an old `progress_at` is a wait that
    /// is not advancing, which a deadline still ends.
    Heartbeat {
        alive_at: String,
        progress_at: String,
        signal: Option<String>,
    },
    /// A line the process wrote to stdout or stderr under `--protocol`.
    Stderr {
        text: String,
    },
}

impl Event {
    /// Whether a protocol reader is sent this event. It reads the child's
    /// stderr itself, so a `stderr` event goes to `events.jsonl` only.
    fn is_protocol_line(&self) -> bool {
        match self {
            Self::Stderr { .. } => false,
            Self::Phase { .. }
            | Self::Step { .. }
            | Self::DispatchStarted { .. }
            | Self::DispatchEnded { .. }
            | Self::Cost { .. }
            | Self::CheckStarted { .. }
            | Self::Output { .. }
            | Self::CheckEnded { .. }
            | Self::CheckCarried { .. }
            | Self::Decision { .. }
            | Self::EnvironmentWarning { .. }
            | Self::WaitingForSlot { .. }
            | Self::WaitingForDisk { .. }
            | Self::Flaky { .. }
            | Self::Heartbeat { .. }
            | Self::Outcome { .. } => true,
        }
    }
}

/// The wire form of an event.
#[derive(Serialize)]
struct Line<'a> {
    greenlift: &'static str,
    run: &'a str,
    /// The event's place among the events a reader of the channel sees:
    /// gapless on stdout and in the file alike. A `stderr` event has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    seq: Option<u64>,
    /// A `stderr` event's own place among the mirrored lines, numbered
    /// apart so they never take a `seq` the channel would skip.
    #[serde(skip_serializing_if = "Option::is_none")]
    stderr_seq: Option<u64>,
    at: String,
    event: &'a Event,
}

/// What the run asks of the greenlift plugin, and its end: one JSON line each,
/// written through the same [`Wire`] as the events.
#[derive(Debug, Serialize)]
#[serde(tag = "greenlift", rename_all = "snake_case")]
pub enum Request<'a> {
    /// Run this agent, in `cwd`.
    Spawn {
        run: &'a str,
        dispatch: &'a str,
        agent_kind: AgentKind,
        subagent_type: &'a str,
        model: &'a str,
        description: String,
        prompt: &'a str,
        cwd: String,
    },
    /// Another turn for an agent that already ran.
    Continue {
        run: &'a str,
        dispatch: &'a str,
        agent: &'a str,
        message: &'a str,
    },
    /// The attempt is over while its agent may run: cancelled, timed out,
    /// or its plugin said no hello. `agent` is absent when greenlift never saw
    /// one bound, and the plugin stops the agent it spawned for `dispatch`.
    Stop {
        run: &'a str,
        dispatch: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        agent: Option<&'a str>,
    },
    /// The run ended — or, with `run: None`, it never started: the
    /// policy, the machine settings, the contract or admission refused it
    /// before a run id existed. Every `greenlift run --protocol` that exits
    /// sends exactly one of these, so the plugin always has an outcome to
    /// hand the model.
    Done {
        run: Option<&'a str>,
        outcome: &'a str,
        receipt: Option<&'a str>,
        summary: Option<Summary>,
        /// The replay trial a `greenlift dataset replay` recorded for this run.
        #[serde(skip_serializing_if = "Option::is_none")]
        trial: Option<&'a str>,
        /// Why it ended where it did, by name: a block code
        /// (`missing_trust_grant`, `no_policy`, …) or a decision reason.
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<&'a str>,
        /// The same sentence the CLI prints on stderr.
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<&'a str>,
        /// The successor intent greenlift recorded when it settled a test-only
        /// scope overflow or a wall-time stop itself (SPEC §8); `outcome` is then
        /// `cancelled` with code `scope_widened_for_tests`, `scope_widened_small`
        /// or `timed_out_verify_queued`, and the plugin launches it.
        #[serde(skip_serializing_if = "Option::is_none")]
        successor_intent: Option<&'a SuccessorRef>,
    },
}

/// The successor intent an outcome names: its id, and the repository the
/// plugin starts it in. `widened_paths` are the test paths the scope was
/// widened to; the plugin quotes them as data in its outcome message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SuccessorRef {
    pub intent_id: String,
    pub repo: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub widened_paths: Vec<String>,
    /// The settle rule that made this successor: `scope_widened_for_tests`
    /// `scope_widened_small` or `timed_out_verify_queued`; the plugin picks its
    /// sentence by it.
    pub code: String,
    /// The one small non-test edit, for `scope_widened_small`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_edit: Option<SmallEdit>,
}

/// The small non-test edit a `scope_widened_small` settle let through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SmallEdit {
    pub path: String,
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

/// What the run's candidate changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub files_changed: u64,
    pub insertions: u64,
    pub deletions: u64,
}

impl Summary {
    /// What a unified diff changes: its files, and its added and removed lines.
    pub fn of_patch(patch: &str) -> Self {
        let mut summary = Self {
            files_changed: 0,
            insertions: 0,
            deletions: 0,
        };
        for line in patch.lines() {
            if line.starts_with("diff --git ") {
                summary.files_changed += 1;
            } else if line.starts_with('+') && !line.starts_with("+++") {
                summary.insertions += 1;
            } else if line.starts_with('-') && !line.starts_with("---") {
                summary.deletions += 1;
            }
        }
        summary
    }

    /// The summary of the run's last candidate, when it kept one: the
    /// highest-numbered `candidate-<n>.patch` in its artifacts directory.
    pub fn of_candidate(artifacts: &Path) -> Option<Self> {
        let latest = std::fs::read_dir(artifacts)
            .ok()?
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let number = name
                    .strip_prefix("candidate-")?
                    .strip_suffix(".patch")?
                    .parse::<u32>()
                    .ok()?;
                Some((number, entry.path()))
            })
            .max_by_key(|(number, _)| *number)?;
        let patch = std::fs::read_to_string(latest.1).ok()?;
        Some(Self::of_patch(&patch))
    }
}

/// Whether this process has sent its `done` line on its own protocol
/// stdout — what `main` reads to send one for a run that ended before
/// the runner could.
static DONE_SENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn done_sent() -> bool {
    DONE_SENT.load(std::sync::atomic::Ordering::SeqCst)
}

/// Where protocol lines go: the process's real stdout once [`install`] has
/// kept it, or a sink a test reads. One writer per wire, so lines never
/// interleave.
#[derive(Clone)]
pub struct Wire(Option<Arc<Mutex<Box<dyn Write + Send>>>>);

impl std::fmt::Debug for Wire {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Wire(sink)"
        } else {
            "Wire(process)"
        })
    }
}

impl Wire {
    /// The process's own protocol stdout. Lines written before [`install`]
    /// has kept it go nowhere.
    pub fn process() -> Self {
        Self(None)
    }

    /// A wire that writes to `out`, flushing every line.
    pub fn to(out: impl Write + Send + 'static) -> Self {
        Self(Some(Arc::new(Mutex::new(Box::new(out)))))
    }

    /// Write one request line.
    pub fn send(&self, request: &Request<'_>) -> io::Result<()> {
        let line = serde_json::to_string(request).map_err(io::Error::other)?;
        self.write_line(&line)?;
        if self.0.is_none() && matches!(request, Request::Done { .. }) {
            DONE_SENT.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        Ok(())
    }

    fn write_line(&self, line: &str) -> io::Result<()> {
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        match &self.0 {
            Some(sink) => {
                let mut out = locked(sink);
                out.write_all(&bytes)?;
                out.flush()
            }
            None => match PROTOCOL_STDOUT.get() {
                // One write, under the lock, so lines never interleave.
                Some(stdout) => locked(stdout).write_all(&bytes),
                None => Err(io::Error::new(
                    io::ErrorKind::NotConnected,
                    "the protocol channel is not installed (run with --protocol)",
                )),
            },
        }
    }
}

/// The real stdout, kept for protocol lines. Set once, by [`install`].
static PROTOCOL_STDOUT: OnceLock<Mutex<File>> = OnceLock::new();

/// The run whose `events.jsonl` receives the process's own stderr.
static STDERR_RUN: Mutex<Option<Arc<EventLog>>> = Mutex::new(None);

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock still holds a usable value: the panic that poisoned
    // it is somebody else's to report, and it is exactly what this module
    // mirrors.
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One run's events: the numbering and the file they are appended to.
#[derive(Debug)]
pub struct EventLog {
    run: String,
    path: PathBuf,
    wire: Wire,
    state: Mutex<LogState>,
}

#[derive(Debug)]
struct LogState {
    next_seq: u64,
    next_stderr_seq: u64,
    file: Option<File>,
    /// How far into `events.jsonl` seq-less lines have been taken up. Kept
    /// in `events.relay-offset` beside the log, so a resumed driver neither
    /// re-emits what an earlier one relayed nor skips a line it had not
    /// reached yet; see [`resume_point`].
    tail_offset: u64,
}

impl EventLog {
    fn emit(&self, event: &Event) {
        let mut state = locked(&self.state);
        self.emit_locked(&mut state, event);
    }

    /// Take up the seq-less `cost` lines that `greenlift native usage`
    /// appended past the tail offset, and emit each once, seq'd, on the
    /// wire. Only whole lines are read: a torn last line waits.
    fn relay_usage(&self) {
        let mut state = locked(&self.state);
        let Ok(mut file) = File::open(&self.path) else {
            return;
        };
        let mut rest = Vec::new();
        if io::Seek::seek(&mut file, io::SeekFrom::Start(state.tail_offset)).is_err()
            || file.read_to_end(&mut rest).is_err()
        {
            return;
        }
        let (costs, taken) = pending_usage(&rest);
        if taken == 0 {
            return;
        }
        state.tail_offset += taken;
        // Written before the lines go out: a crash between the two loses a
        // relay (the ledger still has the cost, and status reconciles it)
        // rather than repeating one. A write that fails leaves the old
        // offset, and a resume then relays these lines again.
        let _ = std::fs::write(relay_offset_path(&self.path), state.tail_offset.to_string());
        for cost in costs {
            self.emit_locked(&mut state, &cost);
        }
    }

    fn emit_locked(&self, state: &mut LogState, event: &Event) {
        let (seq, stderr_seq) = if event.is_protocol_line() {
            state.next_seq += 1;
            (Some(state.next_seq - 1), None)
        } else {
            state.next_stderr_seq += 1;
            (None, Some(state.next_stderr_seq - 1))
        };
        let line = serde_json::to_string(&Line {
            greenlift: "event",
            run: &self.run,
            seq,
            stderr_seq,
            at: chrono::Utc::now().to_rfc3339(),
            event,
        })
        .expect("an event is plain data");
        if state.file.is_none() {
            state.file = self.open();
        }
        if let Some(file) = state.file.as_mut() {
            // Dropped on failure: events.jsonl is a view of the ledger, and
            // a full disk must not end the run it describes.
            let _ = writeln!(file, "{line}");
        }
        if event.is_protocol_line() {
            // A reader that has gone away loses the line; the run does not
            // end for it, and `events.jsonl` still has it.
            let _ = self.wire.write_line(&line);
        }
    }

    fn open(&self) -> Option<File> {
        // Opened on the first event, when the directory is wanted at all.
        // A failure leaves the file closed and the next event tries again.
        let parent = self.path.parent()?;
        std::fs::create_dir_all(parent).ok()?;
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok()
    }
}

/// The `cost` events among the whole lines of `bytes` that carry no `seq`
/// (what `greenlift native usage` appends), and how many bytes those whole
/// lines took. Lines that are not such events are passed over.
fn pending_usage(bytes: &[u8]) -> (Vec<Event>, u64) {
    let whole = bytes
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |end| end + 1);
    let costs = bytes[..whole]
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<serde_json::Value>(line).ok())
        .filter(|entry| entry["seq"].is_null() && entry["event"]["kind"] == "cost")
        .filter_map(|entry| {
            let event = &entry["event"];
            Some(Event::Cost {
                booked: event["booked"].as_i64(),
                completeness: serde_json::from_value(event["completeness"].clone()).ok()?,
                unpriced_reason: event["unpriced_reason"].as_str().map(str::to_string),
            })
        })
        .collect();
    (costs, whole as u64)
}

/// Where the relay offset of the log at `log` is kept.
fn relay_offset_path(log: &Path) -> PathBuf {
    log.with_extension("relay-offset")
}

/// Where a driver opening the log at `path` resumes: the next `seq` (one
/// past the highest written, so numbering never restarts and a reader that
/// drops lines at or below a revision it has seen keeps the new ones) and
/// the relay offset. The offset is the one the last relay recorded; a log
/// with no record (written before relaying, or never relayed) starts after
/// its last seq'd line, which is what the driver had seen.
fn resume_point(path: &Path) -> (u64, u64) {
    let Ok(bytes) = std::fs::read(path) else {
        return (0, 0);
    };
    let mut next_seq = 0;
    let mut seqd_end = 0;
    let mut at = 0;
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        at += line.len();
        if !line.ends_with(b"\n") {
            continue;
        }
        if let Some(seq) = serde_json::from_slice::<serde_json::Value>(line)
            .ok()
            .and_then(|entry| entry["seq"].as_u64())
        {
            next_seq = next_seq.max(seq + 1);
            seqd_end = at;
        }
    }
    let recorded = std::fs::read_to_string(relay_offset_path(path))
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .filter(|offset| *offset <= bytes.len() as u64);
    (next_seq, recorded.unwrap_or(seqd_end as u64))
}

/// Append one event to `artifacts/events.jsonl` from a process that is not
/// the run's driver (a reaper): one `write_all` of one whole line on an
/// `O_APPEND` file, so concurrent writers never interleave; no `seq`, so it
/// never collides with the driver's numbering; and nothing is written to
/// this process's stdout, which may be a protocol channel of its own.
pub fn append_event(run: &str, artifacts: &Path, event: &Event) -> io::Result<()> {
    let stderr_seq = None;
    let mut line = serde_json::to_string(&Line {
        greenlift: "event",
        run,
        seq: None,
        stderr_seq,
        at: chrono::Utc::now().to_rfc3339(),
        event,
    })
    .expect("an event is plain data");
    line.push('\n');
    std::fs::create_dir_all(artifacts)?;
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(artifacts.join("events.jsonl"))?
        .write_all(line.as_bytes())
}

/// Where a run's events go. Cheap to clone and pass around; a silent one
/// (no run, no file) does nothing.
#[derive(Debug, Clone)]
pub struct Events(Option<Arc<EventLog>>);

impl Events {
    /// Events that go nowhere: a check run outside any run.
    pub fn silent() -> Self {
        Self(None)
    }

    /// The events of `run`, appended under its artifacts directory and
    /// sent to the process's protocol stdout.
    pub fn for_run(run: &str, artifacts: &Path) -> Self {
        Self::for_run_on(run, artifacts, Wire::process())
    }

    /// The events of `run`, sent to `wire`.
    pub fn for_run_on(run: &str, artifacts: &Path, wire: Wire) -> Self {
        let path = artifacts.join("events.jsonl");
        let (next_seq, tail_offset) = resume_point(&path);
        Self(Some(Arc::new(EventLog {
            run: run.to_string(),
            path,
            wire,
            state: Mutex::new(LogState {
                next_seq,
                next_stderr_seq: 0,
                file: None,
                tail_offset,
            }),
        })))
    }

    /// Whether anything is listening, so a caller can skip the work of
    /// following output nobody would see.
    pub fn is_silent(&self) -> bool {
        self.0.is_none()
    }

    pub fn emit(&self, event: Event) {
        if let Some(log) = &self.0 {
            log.emit(&event);
        }
    }

    /// Re-emit, once each and seq'd, the usage lines `greenlift native usage`
    /// appended to this run's events since the last call (or since the
    /// last seq'd line, for a log reopened by a resume).
    pub fn relay_usage(&self) {
        if let Some(log) = &self.0 {
            log.relay_usage();
        }
    }

    /// From now on the process's own stderr lines go into this run's
    /// events. Lines that came before were only copied to stderr.
    pub fn mirror_stderr(&self) {
        *locked(&STDERR_RUN) = self.0.clone();
    }
}

/// Every event but `output`, and of `output` only the newest events whose
/// lines fit in [`STATUS_OUTPUT_LINES`], in their original order; then at
/// most [`STATUS_EVENTS`] of them, the newest.
fn bounded_events(events: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let mut lines_left = STATUS_OUTPUT_LINES;
    let mut keep = vec![true; events.len()];
    for (i, entry) in events.iter().enumerate().rev() {
        if entry["event"]["kind"] != "output" {
            continue;
        }
        let lines = entry["event"]["text"]
            .as_str()
            .unwrap_or_default()
            .lines()
            .count();
        if lines_left == 0 || lines > lines_left {
            lines_left = 0;
            keep[i] = false;
        } else {
            lines_left -= lines;
        }
    }
    let kept: Vec<serde_json::Value> = events
        .into_iter()
        .zip(keep)
        .filter_map(|(entry, keep)| keep.then_some(entry))
        .collect();
    let skip = kept.len().saturating_sub(STATUS_EVENTS);
    kept.into_iter().skip(skip).collect()
}

/// The most `output` lines a status carries.
pub const STATUS_OUTPUT_LINES: usize = 40;

/// The most `events` a status carries: far more than a run's steps,
/// dispatches and decisions, so only a pathological run is cut (its
/// oldest events go).
pub const STATUS_EVENTS: usize = 1000;

/// A run's timeline as `greenlift native status` prints it: its phases,
/// decisions, cost and outcome, and the last [`STATUS_OUTPUT_LINES`] lines
/// of check output, read from the run's `events.jsonl`. Never the whole file.
///
/// `revision` is the last `seq` read (null before any), and `current.cost_total`
/// (added by `main`) the ledger's cost: the reconciliation rule is in SPEC.
///
/// `events` is what the plugin rebuilds its pane from after `/clear` or
/// `/resume`: the event lines themselves, every one but `output`, plus
/// only the newest `output` lines up to [`STATUS_OUTPUT_LINES`] — so the
/// reply stays bounded however much a check printed.
pub fn timeline(run: &str, events_jsonl: &str) -> serde_json::Value {
    let mut events: Vec<serde_json::Value> = Vec::new();
    let mut phases = Vec::new();
    let mut decisions = Vec::new();
    let mut cost = Vec::new();
    let mut outcome = serde_json::Value::Null;
    let mut revision: Option<u64> = None;
    let mut output: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    for line in events_jsonl.lines() {
        // A line that is not an event (a torn last line of a killed run)
        // says nothing about the timeline.
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let event = &entry["event"];
        if let Some(seq) = entry["seq"].as_u64() {
            revision = Some(revision.map_or(seq, |last| last.max(seq)));
        }
        if event["kind"].is_string() {
            events.push(entry.clone());
        }
        match event["kind"].as_str() {
            Some("phase") => phases.push(serde_json::json!({
                "at": entry["at"],
                "state": event["state"],
                "reason": event["reason"],
            })),
            Some("decision") => decisions.push(serde_json::json!({
                "at": entry["at"],
                "what": event["what"],
                "reason": event["reason"],
            })),
            Some("cost") => cost.push(serde_json::json!({
                "booked": event["booked"],
                "completeness": event["completeness"],
                "unpriced_reason": event["unpriced_reason"],
            })),
            Some("outcome") => {
                outcome = serde_json::json!({
                    "state": event["state"],
                    "receipt": event["receipt"],
                    "summary": event["summary"],
                    "reason": event["reason"],
                });
            }
            Some("output") => {
                for text in event["text"].as_str().unwrap_or_default().lines() {
                    if output.len() == STATUS_OUTPUT_LINES {
                        output.pop_front();
                    }
                    output.push_back(text.to_string());
                }
            }
            Some(_) | None => {}
        }
    }
    serde_json::json!({
        "run": run,
        // The last `seq` this read saw: a reader applies a status only if
        // its revision is newer than what it has already folded in.
        "revision": revision,
        "phases": phases,
        "decisions": decisions,
        "cost": cost,
        "outcome": outcome,
        "output": output,
        "events": bounded_events(events),
    })
}

/// The run whose events were written last, under the artifacts directory.
pub fn latest_run(artifacts: &Path) -> Option<String> {
    std::fs::read_dir(artifacts)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let written = entry
                .path()
                .join("events.jsonl")
                .metadata()
                .ok()?
                .modified()
                .ok()?;
            Some((written, entry.file_name().to_string_lossy().into_owned()))
        })
        .max()
        .map(|(_, run)| run)
}

/// A line the pipe carried, as the text of a `stderr` event.
#[cfg(unix)]
fn stderr_text(raw: &[u8]) -> String {
    let line = String::from_utf8_lossy(raw);
    let line = line.trim_end_matches(['\n', '\r']);
    let mut end = line.len().min(STDERR_TEXT_BYTES);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    line[..end].to_string()
}

/// Copy the pipe to the real stderr, line by line, and into the run's
/// events once there is one.
#[cfg(unix)]
fn mirror(pipe: File, mut stderr: File) {
    let mut pipe = io::BufReader::new(pipe);
    let mut raw = Vec::new();
    loop {
        raw.clear();
        // A read error ends the mirror: the pipe is the only thing it
        // reads, and there is nowhere to report that it broke.
        match (&mut pipe)
            .take(STDERR_LINE_BYTES)
            .read_until(b'\n', &mut raw)
        {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        // Dropped on failure: stderr itself is what failed.
        let _ = stderr.write_all(&raw);
        let run = locked(&STDERR_RUN).clone();
        if let Some(log) = run {
            log.emit(&Event::Stderr {
                text: stderr_text(&raw),
            });
        }
    }
}

/// The protocol channel while a run is under way; [`Channel::close`] ends it.
#[cfg(unix)]
pub struct Channel {
    stdout: File,
    stderr: File,
    mirror: JoinHandle<()>,
}

#[cfg(not(unix))]
pub struct Channel;

/// Keep the real stdout for protocol lines and send everything else the
/// process writes, to stdout or stderr, to stderr (and, once a run is
/// known, into its events). Call it before anything is printed.
#[cfg(unix)]
pub fn install() -> io::Result<Channel> {
    let diverted = crate::procs::divert_stdio()?;
    let kept_stderr = diverted.stderr.try_clone()?;
    let mirror = std::thread::Builder::new()
        .name("greenlift-stderr".into())
        .spawn(move || mirror(diverted.reader, kept_stderr))?;
    PROTOCOL_STDOUT
        .set(Mutex::new(diverted.stdout.try_clone()?))
        .map_err(|_| io::Error::other("the protocol channel is already installed"))?;
    Ok(Channel {
        stdout: diverted.stdout,
        stderr: diverted.stderr,
        mirror,
    })
}

#[cfg(not(unix))]
pub fn install() -> io::Result<Channel> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "not supported on Windows yet",
    ))
}

#[cfg(unix)]
impl Channel {
    /// Give the process its stdout and stderr back and let the mirror
    /// finish what the pipe still holds. Waits a bounded time: a grandchild
    /// that kept the pipe open must not hold the exit.
    pub fn close(self) {
        // Dropped on failure: the process is on its way out, and what
        // std still buffers would go to the pipe the mirror is draining.
        let _ = io::stdout().flush();
        let _ = crate::procs::restore_stdio(&self.stdout, &self.stderr);
        let deadline = Instant::now() + DRAIN_WAIT;
        while !self.mirror.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if self.mirror.is_finished() {
            // The mirror returns nothing and its panic would be news to
            // nobody: the channel is already closed.
            let _ = self.mirror.join();
        }
    }
}

#[cfg(not(unix))]
impl Channel {
    pub fn close(self) {}
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_out_of_process_writer_appends_seqless_lines_the_timeline_reads() {
        let dir = crate::test_support::short_temp_dir("ap1");
        let artifacts = dir.join("run-w");
        append_event(
            "run-w",
            &artifacts,
            &Event::Stderr {
                text: "driver_gone: x".into(),
            },
        )
        .expect("stderr");
        append_event(
            "run-w",
            &artifacts,
            &Event::Outcome {
                state: "interrupted".into(),
                receipt: None,
                summary: None,
                reason: Some("run run-w interrupted: its driver (pid 1) is gone".into()),
                successor_intent: None,
            },
        )
        .expect("outcome");
        let text = std::fs::read_to_string(artifacts.join("events.jsonl")).expect("events");
        assert_eq!(text.lines().count(), 2);
        assert!(text.lines().all(|l| !l.contains("\"seq\"")), "{text}");
        let timeline = timeline("run-w", &text);
        assert_eq!(timeline["outcome"]["state"], "interrupted");
    }

    #[test]
    fn ten_thousand_lines_appended_concurrently_all_parse() {
        let dir = crate::test_support::short_temp_dir("ap2");
        let artifacts = std::sync::Arc::new(dir.join("run-c"));
        let handles: Vec<_> = (0..8)
            .map(|worker| {
                let artifacts = artifacts.clone();
                std::thread::spawn(move || {
                    for n in 0..1250 {
                        append_event(
                            "run-c",
                            &artifacts,
                            &Event::Stderr {
                                text: format!("worker {worker} line {n} {}", "x".repeat(200)),
                            },
                        )
                        .expect("append");
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("join");
        }
        let text = std::fs::read_to_string(artifacts.join("events.jsonl")).expect("events");
        assert_eq!(text.lines().count(), 10_000);
        for line in text.lines() {
            serde_json::from_str::<serde_json::Value>(line).expect("a whole JSON line");
        }
    }

    use super::*;

    #[test]
    fn a_heartbeat_round_trips_and_is_a_protocol_line() {
        let event = Event::Heartbeat {
            alive_at: "2026-10-20T10:00:00+00:00".into(),
            progress_at: "2026-10-20T09:46:00+00:00".into(),
            signal: Some("cpu".into()),
        };
        assert!(event.is_protocol_line());
        let json = serde_json::to_value(&event).expect("serialises");
        assert_eq!(json["kind"], "heartbeat");
        assert_eq!(json["alive_at"], "2026-10-20T10:00:00+00:00");
        assert_eq!(json["progress_at"], "2026-10-20T09:46:00+00:00");
        assert_eq!(json["signal"], "cpu");
        let none = Event::Heartbeat {
            alive_at: "a".into(),
            progress_at: "b".into(),
            signal: None,
        };
        assert!(serde_json::to_value(&none).expect("serialises")["signal"].is_null());
    }

    #[test]
    fn a_carried_check_is_a_protocol_line_with_a_pinned_shape() {
        let event = Event::CheckCarried {
            label: "make@1a2b3c4d".into(),
            from: "attempt1".into(),
        };
        assert!(event.is_protocol_line());
        assert_eq!(
            serde_json::to_string(&event).expect("serialises"),
            r#"{"kind":"check_carried","label":"make@1a2b3c4d","from":"attempt1"}"#
        );
    }

    #[test]
    fn heartbeat_seq_numbers_are_monotonic_within_a_run() {
        let dir = crate::test_support::short_temp_dir("pr-hb");
        let events = Events::for_run("run-h", &dir.join("run-h"));
        for n in 0..5 {
            events.emit(Event::Heartbeat {
                alive_at: format!("t{n}"),
                progress_at: "t0".into(),
                signal: None,
            });
            events.emit(Event::Decision {
                what: "x".into(),
                reason: "y".into(),
            });
        }
        let seqs: Vec<u64> = lines(&dir.join("run-h").join("events.jsonl"))
            .iter()
            .filter(|line| line["event"]["kind"] == "heartbeat")
            .map(|line| line["seq"].as_u64().expect("a seq"))
            .collect();
        assert_eq!(seqs.len(), 5);
        assert!(seqs.windows(2).all(|pair| pair[0] < pair[1]), "{seqs:?}");
    }

    fn append_usage(path: &Path, booked: i64) {
        let line = serde_json::json!({
            "greenlift": "event", "run": "run-u", "at": "t",
            "event": { "kind": "cost", "booked": booked, "completeness": "actual" },
        });
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("open");
        writeln!(file, "{line}").expect("append");
    }

    fn cost_seqs(path: &Path) -> Vec<(u64, i64)> {
        lines(path)
            .iter()
            .filter(|l| l["event"]["kind"] == "cost" && l["seq"].is_u64())
            .map(|l| {
                (
                    l["seq"].as_u64().unwrap(),
                    l["event"]["booked"].as_i64().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn a_seqless_usage_line_is_re_emitted_once_and_survives_a_resume() {
        let dir = crate::test_support::short_temp_dir("pr-usage");
        let artifacts = dir.join("run-u");
        let path = artifacts.join("events.jsonl");
        let sink = SharedSink::default();
        let events = Events::for_run_on("run-u", &artifacts, Wire::to(sink.clone()));
        events.emit(Event::Decision {
            what: "x".into(),
            reason: "y".into(),
        });
        append_usage(&path, 7);
        events.relay_usage();
        events.relay_usage();
        assert_eq!(cost_seqs(&path), [(1, 7)]);
        let on_wire = sink.text();
        assert_eq!(on_wire.matches("\"kind\":\"cost\"").count(), 1, "{on_wire}");
        // A resumed driver rebuilds its offset from the last seq'd line.
        let resumed = Events::for_run_on("run-u", &artifacts, Wire::to(SharedSink::default()));
        resumed.relay_usage();
        assert_eq!(
            cost_seqs(&path).len(),
            1,
            "nothing re-emitted by the resume"
        );
        append_usage(&path, 9);
        resumed.relay_usage();
        let booked: Vec<i64> = cost_seqs(&path).iter().map(|c| c.1).collect();
        assert_eq!(booked, [7, 9]);
        let seqs: Vec<u64> = lines(&path)
            .iter()
            .filter_map(|line| line["seq"].as_u64())
            .collect();
        assert!(
            seqs.windows(2).all(|pair| pair[0] < pair[1]),
            "seq keeps rising across the resume: {seqs:?}"
        );
    }

    /// A usage line appended but not yet relayed when another seq'd event
    /// was written is still relayed, once, by the driver that resumes.
    #[test]
    fn an_unrelayed_usage_line_before_a_later_event_survives_a_resume() {
        let dir = crate::test_support::short_temp_dir("pr-usage-gap");
        let artifacts = dir.join("run-u");
        let path = artifacts.join("events.jsonl");
        let events = Events::for_run_on("run-u", &artifacts, Wire::to(SharedSink::default()));
        events.emit(Event::Decision {
            what: "x".into(),
            reason: "y".into(),
        });
        append_usage(&path, 5);
        events.relay_usage();
        append_usage(&path, 11);
        // The driver writes another event before its next relay, then dies.
        events.emit(Event::Decision {
            what: "x".into(),
            reason: "z".into(),
        });
        drop(events);
        let resumed = Events::for_run_on("run-u", &artifacts, Wire::to(SharedSink::default()));
        resumed.relay_usage();
        resumed.relay_usage();
        let booked: Vec<i64> = cost_seqs(&path).iter().map(|c| c.1).collect();
        assert_eq!(booked, [5, 11], "each usage line relayed exactly once");
    }

    #[derive(Clone, Default)]
    struct SharedSink(Arc<Mutex<Vec<u8>>>);

    impl SharedSink {
        fn text(&self) -> String {
            String::from_utf8_lossy(&locked(&self.0)).into_owned()
        }
    }

    impl Write for SharedSink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            locked(&self.0).extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn lines(path: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(path)
            .expect("events.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a json line"))
            .collect()
    }

    #[test]
    fn events_are_numbered_from_zero_in_order_and_appended() {
        let dir = crate::test_support::short_temp_dir("pr-seq");
        let events = Events::for_run("run-1", &dir.join("run-1"));
        events.emit(Event::Decision {
            what: "repair".into(),
            reason: "checks_failed".into(),
        });
        events.emit(Event::Cost {
            booked: Some(5),
            completeness: CostCompleteness::Actual,
            unpriced_reason: None,
        });
        events.emit(Event::Stderr { text: "hi".into() });
        let written = lines(&dir.join("run-1/events.jsonl"));
        let seqs: Vec<Option<u64>> = written.iter().map(|l| l["seq"].as_u64()).collect();
        assert_eq!(seqs, [Some(0), Some(1), None], "a stderr line takes no seq");
        assert_eq!(written[2]["stderr_seq"], 0);
        assert!(written.iter().all(|l| l["greenlift"] == "event"));
        assert!(written.iter().all(|l| l["run"] == "run-1"));
        assert_eq!(written[0]["event"]["kind"], "decision");
        assert_eq!(written[1]["event"]["completeness"], "actual");
        assert_eq!(written[2]["event"]["text"], "hi");
    }

    #[test]
    fn a_timeline_keeps_phases_decisions_cost_outcome_and_the_last_40_output_lines() {
        let dir = crate::test_support::short_temp_dir("pr-timeline");
        let events = Events::for_run("run-1", &dir.join("run-1"));
        events.emit(Event::Phase {
            state: "running".into(),
            reason: "worker_dispatched".into(),
            detail: serde_json::Value::Null,
        });
        events.emit(Event::Decision {
            what: "repair".into(),
            reason: "checks_failed".into(),
        });
        let first: String = (0..30).map(|n| format!("a{n}\n")).collect();
        let second: String = (0..30).map(|n| format!("b{n}\n")).collect();
        for text in [first, second] {
            events.emit(Event::Output {
                label: "check".into(),
                text,
                elided_bytes: 0,
            });
        }
        events.emit(Event::Cost {
            booked: Some(5),
            completeness: CostCompleteness::Actual,
            unpriced_reason: None,
        });
        events.emit(Event::Outcome {
            state: "accepted".into(),
            receipt: Some("/r/receipt.json".into()),
            summary: Some(Summary {
                files_changed: 1,
                insertions: 3,
                deletions: 1,
            }),
            reason: None,
            successor_intent: None,
        });
        let text = std::fs::read_to_string(dir.join("run-1/events.jsonl")).expect("events");
        let timeline = timeline("run-1", &text);
        assert_eq!(timeline["run"], "run-1");
        assert_eq!(timeline["phases"][0]["state"], "running");
        assert_eq!(timeline["decisions"][0]["what"], "repair");
        assert_eq!(timeline["cost"][0]["booked"], 5);
        assert_eq!(timeline["outcome"]["state"], "accepted");
        assert_eq!(timeline["outcome"]["summary"]["files_changed"], 1);
        assert_eq!(timeline["outcome"]["summary"]["insertions"], 3);
        assert_eq!(timeline["outcome"]["receipt"], "/r/receipt.json");
        let output = timeline["output"].as_array().expect("output lines");
        assert_eq!(output.len(), STATUS_OUTPUT_LINES);
        assert_eq!(output[0], "a20", "the oldest lines are the ones dropped");
        assert_eq!(output[STATUS_OUTPUT_LINES - 1], "b29");
        // The event lines the plugin rebuilds its pane from: every one but
        // `output`, in order, and only the newest output that fits.
        let kinds: Vec<&str> = timeline["events"]
            .as_array()
            .expect("events")
            .iter()
            .map(|entry| entry["event"]["kind"].as_str().expect("a kind"))
            .collect();
        assert_eq!(kinds, ["phase", "decision", "output", "cost", "outcome"]);
        assert!(timeline["events"][2]["event"]["text"]
            .as_str()
            .expect("text")
            .starts_with("b0"));
        assert_eq!(timeline["events"][0]["run"], "run-1");
    }

    #[test]
    fn the_latest_run_is_the_one_whose_events_were_written_last() {
        let dir = crate::test_support::short_temp_dir("pr-latest");
        assert_eq!(latest_run(&dir), None);
        for run in ["run-a", "run-b"] {
            Events::for_run(run, &dir.join(run)).emit(Event::Decision {
                what: "stop".into(),
                reason: "done".into(),
            });
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(latest_run(&dir).as_deref(), Some("run-b"));
    }

    #[test]
    fn a_patch_summary_counts_files_insertions_and_deletions() {
        let patch = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n-old\n+new\n+more\n \
                     keep\ndiff --git a/y b/y\ndeleted file mode 100644\n--- a/y\n+++ /dev/null\n-gone\n";
        assert_eq!(
            Summary::of_patch(patch),
            Summary {
                files_changed: 2,
                insertions: 2,
                deletions: 2
            }
        );
    }

    #[test]
    fn requests_and_events_share_one_wire_and_are_one_json_line_each() {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        struct Chunks(std::sync::mpsc::Sender<Vec<u8>>);
        impl Write for Chunks {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.0.send(buf.to_vec()).map_err(io::Error::other)?;
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let wire = Wire::to(Chunks(tx));
        wire.send(&Request::Stop {
            run: "r",
            dispatch: "d",
            agent: Some("a"),
        })
        .expect("sent");
        wire.send(&Request::Done {
            run: Some("r"),
            outcome: "accepted",
            receipt: None,
            summary: Some(Summary {
                files_changed: 1,
                insertions: 2,
                deletions: 3,
            }),
            trial: None,
            code: None,
            detail: None,
            successor_intent: None,
        })
        .expect("sent");
        let written: Vec<Vec<u8>> = rx.try_iter().collect();
        assert_eq!(written.len(), 2, "one write per line");
        let stop: serde_json::Value = serde_json::from_slice(&written[0]).expect("json");
        assert_eq!(stop["greenlift"], "stop");
        assert_eq!(stop["agent"], "a");
        let done: serde_json::Value = serde_json::from_slice(&written[1]).expect("json");
        assert_eq!(done["greenlift"], "done");
        assert_eq!(done["summary"]["deletions"], 3);
        assert!(done["receipt"].is_null());
        assert!(
            done.get("code").is_none(),
            "absent, not null, when there is none"
        );
        assert!(written.iter().all(|line| line.ends_with(b"\n")));
    }

    #[test]
    fn silent_events_write_nothing() {
        let events = Events::silent();
        events.emit(Event::Stderr { text: "x".into() });
        assert!(events.is_silent());
    }

    #[cfg(unix)]
    #[test]
    fn a_stderr_line_is_trimmed_and_bounded() {
        assert_eq!(stderr_text(b"boom\r\n"), "boom");
        let long = "é".repeat(STDERR_TEXT_BYTES);
        let text = stderr_text(long.as_bytes());
        assert!(text.len() <= STDERR_TEXT_BYTES);
        assert!(text.chars().all(|c| c == 'é'));
    }

    /// The child half of [`the_channel_keeps_stdout_for_protocol_lines_only`]:
    /// it is its own process, since the channel moves the process's own
    /// stdout.
    #[cfg(unix)]
    #[test]
    fn channel_child() {
        let Some(dir) = std::env::var_os("GREENLIFT_PROTOCOL_TEST_DIR") else {
            return;
        };
        let channel = install().expect("installs");
        let events = Events::for_run("run-child", &PathBuf::from(dir));
        println!("before the run is known");
        events.mirror_stderr();
        events.emit(Event::Decision {
            what: "stop".into(),
            reason: "done".into(),
        });
        println!("a println from inside the run");
        eprintln!("an eprintln from inside the run");
        let panicked = std::panic::catch_unwind(|| panic!("a panic inside the run"));
        assert!(panicked.is_err());
        channel.close();
    }

    #[cfg(unix)]
    #[test]
    fn the_channel_keeps_stdout_for_protocol_lines_only() {
        let dir = crate::test_support::short_temp_dir("pr-chan");
        let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "protocol::tests::channel_child",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("GREENLIFT_PROTOCOL_TEST_DIR", dir.as_os_str())
            .output()
            .expect("the child runs");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        for line in stdout.lines().filter(|line| line.starts_with('{')) {
            let value: serde_json::Value = serde_json::from_str(line).expect("json");
            assert!(value.get("greenlift").is_some(), "{line}");
        }
        assert!(stdout.contains(r#""kind":"decision""#), "{stdout}");
        assert!(
            !stdout.contains("a println from inside the run"),
            "{stdout}"
        );
        assert!(
            !stdout.contains("an eprintln from inside the run"),
            "{stdout}"
        );
        assert!(stderr.contains("a println from inside the run"), "{stderr}");
        assert!(
            stderr.contains("an eprintln from inside the run"),
            "{stderr}"
        );
        let written = lines(&dir.join("events.jsonl"));
        let mirrored: Vec<&str> = written
            .iter()
            .filter(|l| l["event"]["kind"] == "stderr")
            .map(|l| l["event"]["text"].as_str().unwrap())
            .collect();
        assert!(mirrored.iter().any(|t| t.contains("a println from inside")));
        assert!(mirrored
            .iter()
            .any(|t| t.contains("an eprintln from inside")));
        assert!(mirrored
            .iter()
            .any(|t| t.contains("a panic inside the run")));
        // The channel's numbering is gapless; mirrored lines have their own.
        let seqs: Vec<u64> = written.iter().filter_map(|l| l["seq"].as_u64()).collect();
        assert_eq!(seqs, (0..seqs.len() as u64).collect::<Vec<_>>());
        let stderr_seqs: Vec<u64> = written
            .iter()
            .filter(|l| l["event"]["kind"] == "stderr")
            .map(|l| l["stderr_seq"].as_u64().expect("a stderr_seq"))
            .collect();
        assert_eq!(
            stderr_seqs,
            (0..stderr_seqs.len() as u64).collect::<Vec<_>>()
        );
        assert!(written
            .iter()
            .filter(|l| l["event"]["kind"] == "stderr")
            .all(|l| l.get("seq").is_none()));
    }
}
