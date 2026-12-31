//! `greenlift native lease-fence`: the plugin's check, before a tool call,
//! that the session still holds its ticket lease (ADR-0122, jade-grouse).
//! The plugin runs it at most once per 30 minutes of wall clock and denies
//! the call on 26 and 27; it prints nothing on stdout.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use greenlift::shared_state::node::within;
use greenlift::shared_state::tick::{self, Renewal, TicketRef};
use greenlift::shared_state::{Launched, Selection, SharedState};
use greenlift_core::paths;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::launch::record::{self, LaunchRecord};
use greenlift_programme::programme::load::shared_repo_key_at;
use greenlift_programme::programme::session_state;

use super::super::outcome::{CliError, CliOutcome};

/// How long the whole renewal may take: reads, a resume and a write.
const DEADLINE: Duration = Duration::from_secs(5);

/// What the session's lease came to, and the one line to say.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Fenced {
    pub(super) outcome: CliOutcome,
    pub(super) line: Option<String>,
}

impl Fenced {
    fn go_on() -> Self {
        Self {
            outcome: CliOutcome::Accepted,
            line: None,
        }
    }
}

/// What this host knows of a session's recorded process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Process {
    /// No pid on record, or the process is gone or another one now.
    Gone,
    /// The process is alive, but whether it has a terminal could not be read.
    Unreadable,
    /// The process is alive, with a terminal or without one.
    Terminal(bool),
}

/// What the check is asked about one session.
pub(super) struct Asked<'a> {
    pub(super) record: &'a LaunchRecord,
    /// The map repository's key on the shared primary.
    pub(super) repo_key: String,
    pub(super) node: String,
    pub(super) deadline: Duration,
    /// What this host knows of the session's recorded process.
    pub(super) process: &'a dyn Fn(&LaunchRecord) -> Process,
}

/// The renewal of the session's lease, bounded as a whole by the deadline.
pub(super) fn fence(state: &Arc<dyn SharedState>, asked: &Asked<'_>) -> Fenced {
    let record = asked.record;
    let ticket = TicketRef {
        repo_key: asked.repo_key.clone(),
        slug: record.slug.clone(),
        id: record.ticket.clone(),
    };
    let launched = if record.by_tick {
        Launched::Tick
    } else {
        Launched::Hand
    };
    let (node, session) = (asked.node.clone(), record.session.clone());
    let answer = within(state, asked.deadline, move |state| {
        tick::renew(state, &ticket, &node, &session, launched)
    });
    let id = &record.ticket;
    match answer {
        Ok(Ok(Renewal::NodeDecides | Renewal::Renewed | Renewal::Claimed)) => Fenced::go_on(),
        Ok(Ok(Renewal::Lost { holder })) => {
            let holder = holder.label();
            // A process that may have a person at it is only warned. A
            // record whose process is gone says nothing of a person: a tick
            // launch is denied, a hand launch only warned.
            let denied = match (asked.process)(record) {
                Process::Terminal(terminal) => !terminal,
                Process::Unreadable => false,
                Process::Gone => record.by_tick,
            };
            if denied {
                Fenced {
                    outcome: CliOutcome::LeaseLost,
                    line: Some(format!(
                        "lease lost: {id} is held by {holder}; this session must stop working on it"
                    )),
                }
            } else {
                Fenced {
                    outcome: CliOutcome::LeaseLostWarned,
                    line: Some(format!(
                        "lease lost: {id} is held by {holder}; this session has or may have a terminal, so it was not stopped"
                    )),
                }
            }
        }
        // A hand launch goes on without the primary, as a hand claim does.
        Ok(Err(_)) | Err(_) if !record.by_tick => Fenced::go_on(),
        Ok(Err(error)) => unread(&error.to_string()),
        Err(unanswered) => unread(&unanswered.to_string()),
    }
}

fn unread(why: &str) -> Fenced {
    // One line: the plugin shows the last line of stderr.
    let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
    Fenced {
        outcome: CliOutcome::LeaseUnread,
        line: Some(format!(
            "lease unconfirmed: the shared state did not answer ({why}); this tool call waits until this node reaches it"
        )),
    }
}

/// The session's launch record. `None`: no launch started the session, so it
/// holds no ticket lease. A record that cannot be read or parsed is an error,
/// which lets the plugin's call run unconfirmed.
fn launch_record(path: &Path) -> Result<Option<LaunchRecord>, CliError> {
    let unread = |cause| CliError::Read {
        what: "launch record",
        path: path.to_path_buf(),
        cause,
    };
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(cause) => return Err(unread(cause)),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| unread(std::io::Error::new(std::io::ErrorKind::InvalidData, error)))
}

/// The command: exit 0 for a session that is no launched ticket session, a
/// local state, or a repository the primary cannot key.
pub(super) fn command(session: &str, cwd: &str) -> Result<CliOutcome, CliError> {
    if let Err(session_state::AppendError::Invalid(reason)) =
        session_state::validate_session(session)
    {
        eprintln!("greenlift native lease-fence: {reason}");
        return Ok(CliOutcome::InvalidInput);
    }
    let state = crate::cli::ctx::shared_state()?;
    if state.selection() == Selection::Local {
        return Ok(CliOutcome::Accepted);
    }
    let state_dir = paths::state_dir().map_err(CliError::Home)?;
    let launches = record::launches_dir(&state_dir);
    let Some(record) = launch_record(&record::record_path(&launches, session))? else {
        return Ok(CliOutcome::Accepted);
    };
    let repo_key = match shared_repo_key_at(&Gate::new(1), Path::new(cwd)) {
        Ok(Some(repo_key)) => repo_key,
        // A repository with no origin the primary keys holds no shared lease.
        Ok(None) => return Ok(CliOutcome::Accepted),
        Err(error) => {
            return Err(CliError::Operational {
                operation: "native lease-fence",
                cause: Box::new(error),
            })
        }
    };
    let node = crate::cli::programme::hold::node_name(&*state)?;
    let fenced = fence(
        &state,
        &Asked {
            record: &record,
            repo_key,
            node,
            deadline: DEADLINE,
            process: &|record: &LaunchRecord| {
                process_of(
                    record,
                    greenlift_core::procs::same_process,
                    session_state::has_tty,
                )
            },
        },
    );
    if let Some(line) = &fenced.line {
        eprintln!("greenlift: {line}");
    }
    Ok(fenced.outcome)
}

/// What this host knows of a record's process: `alive` says whether the pid
/// is still the process the record started, `tty` whether it has a terminal
/// (`None` when that cannot be read).
fn process_of(
    record: &LaunchRecord,
    alive: impl Fn(u32, Option<&str>) -> bool,
    tty: impl Fn(u32) -> Option<bool>,
) -> Process {
    let Some(pid) = record
        .pid
        .filter(|pid| alive(*pid, record.started.as_deref()))
    else {
        return Process::Gone;
    };
    tty(pid).map_or(Process::Unreadable, Process::Terminal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift::shared_state::fake::FakeState;
    use greenlift::shared_state::tick::{hand_over, Abandon, HandOver, LEASE_TTL_SECS};
    use greenlift::shared_state::{Principal, TicketAnswer, TicketRequest};
    use greenlift_programme::programme::claim::Contest;

    const KEY: &str = "owner:repo";

    fn record(session: &str, by_tick: bool, pid: Option<u32>) -> LaunchRecord {
        LaunchRecord {
            version: 1,
            repo: "repo".into(),
            repo_key: "path-key".into(),
            slug: "prog".into(),
            ticket: "t1".into(),
            session: session.into(),
            driver: "driver".into(),
            pid,
            started: None,
            launcher_pid: None,
            launched_at: 0,
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick,
        }
    }

    fn ticket() -> TicketRef {
        TicketRef {
            repo_key: KEY.into(),
            slug: "prog".into(),
            id: "t1".into(),
        }
    }

    /// `node` launches the ticket for `session`, as the drive does.
    fn launch(state: &dyn SharedState, node: &str, session: &str) {
        let driver = format!("driver-{session}");
        let answer = state
            .claim_ticket(&TicketRequest {
                repo_key: KEY.into(),
                slug: "prog".into(),
                id: "t1".into(),
                holder: Principal::operator(driver.as_str()),
                contest: Contest::Refuse,
            })
            .expect("claimed");
        let TicketAnswer::Granted(lease) = answer else {
            panic!("granted");
        };
        // A takeover clears the lapsed session from the row, as the claim does.
        if let Ok(greenlift::shared_state::Shared::Shared(Some(row))) =
            tick::read_row(state, &ticket())
        {
            if let Some(theirs) = tick::launched_elsewhere(&row, node) {
                tick::clear_session_of(state, &ticket(), &lease, &theirs).expect("cleared");
            }
        }
        hand_over(
            state,
            &HandOver {
                ticket: &ticket(),
                node,
                driver: &driver,
                session,
                launched: Launched::Tick,
                abandon: &Abandon::default(),
            },
        )
        .expect("handed");
    }

    /// The deadline is long, so a loaded runner still answers; only the
    /// slow case passes a short one.
    fn ask(state: &Arc<dyn SharedState>, record: &LaunchRecord, process: Process) -> Fenced {
        ask_within(state, record, process, Duration::from_secs(30))
    }

    fn ask_within(
        state: &Arc<dyn SharedState>,
        record: &LaunchRecord,
        process: Process,
        deadline: Duration,
    ) -> Fenced {
        fence(
            state,
            &Asked {
                record,
                repo_key: KEY.into(),
                node: "mac".into(),
                deadline,
                process: &move |_| process,
            },
        )
    }

    fn fake() -> (Arc<FakeState>, Arc<dyn SharedState>) {
        let fake = Arc::new(FakeState::new());
        let state: Arc<dyn SharedState> = fake.clone();
        (fake, state)
    }

    #[test]
    fn a_held_lease_goes_on_and_a_lapsed_one_nobody_took_is_resumed() {
        let (fake, state) = fake();
        launch(&*state, "mac", "s1");
        assert_eq!(
            ask(
                &state,
                &record("s1", true, Some(1)),
                Process::Terminal(false)
            ),
            Fenced::go_on()
        );
        fake.advance(LEASE_TTL_SECS + 60);
        assert_eq!(
            ask(
                &state,
                &record("s1", true, Some(1)),
                Process::Terminal(false)
            ),
            Fenced::go_on()
        );
    }

    #[test]
    fn a_lease_taken_over_is_lost_and_a_terminal_only_warns() {
        let (fake, state) = fake();
        launch(&*state, "mac", "s1");
        fake.advance(LEASE_TTL_SECS + 60);
        launch(&*state, "homelab", "s2");
        let lost = ask(
            &state,
            &record("s1", true, Some(1)),
            Process::Terminal(false),
        );
        assert_eq!(lost.outcome, CliOutcome::LeaseLost);
        assert_eq!(
            lost.line.as_deref(),
            Some("lease lost: t1 is held by s2; this session must stop working on it")
        );
        let warned = ask(
            &state,
            &record("s1", true, Some(1)),
            Process::Terminal(true),
        );
        assert_eq!(warned.outcome, CliOutcome::LeaseLostWarned);
        // A live process whose terminal cannot be read may have a person at
        // it: warned. A process gone shows no person: a tick launch is
        // denied, a hand launch only warned.
        let unreadable = ask(&state, &record("s1", true, Some(1)), Process::Unreadable);
        assert_eq!(unreadable.outcome, CliOutcome::LeaseLostWarned);
        let gone = ask(&state, &record("s1", true, Some(1)), Process::Gone);
        assert_eq!(gone.outcome, CliOutcome::LeaseLost);
        let hand_gone = ask(&state, &record("s1", false, None), Process::Gone);
        assert_eq!(hand_gone.outcome, CliOutcome::LeaseLostWarned);
        let hand = ask(
            &state,
            &record("s1", false, Some(1)),
            Process::Terminal(false),
        );
        assert_eq!(
            hand.outcome,
            CliOutcome::LeaseLost,
            "a hand launch is asked too"
        );
    }

    #[test]
    fn an_unread_primary_denies_a_tick_launch_and_lets_a_hand_launch_go_on() {
        let (fake, state) = fake();
        launch(&*state, "mac", "s1");
        fake.set_degraded(Some("primary down"));
        let down = ask(
            &state,
            &record("s1", true, Some(1)),
            Process::Terminal(false),
        );
        assert_eq!(down.outcome, CliOutcome::LeaseUnread);
        assert_eq!(
            ask(
                &state,
                &record("s1", false, Some(1)),
                Process::Terminal(false)
            ),
            Fenced::go_on()
        );
        fake.set_degraded(None);
        fake.before_next_resume(|_| std::thread::sleep(Duration::from_secs(2)));
        let slow = ask_within(
            &state,
            &record("s1", true, Some(1)),
            Process::Terminal(false),
            Duration::from_millis(500),
        );
        assert_eq!(slow.outcome, CliOutcome::LeaseUnread, "past the deadline");
    }

    #[test]
    fn a_missing_record_is_no_lease_and_an_unreadable_one_an_error() {
        let dir = greenlift_core::test_support::short_temp_dir("lease-fence-record");
        let path = dir.join("s1.launch.json");
        assert!(launch_record(&path).expect("missing").is_none());
        std::fs::write(&path, "{not json").expect("write");
        let error = launch_record(&path).expect_err("garbage");
        assert!(matches!(error, CliError::Read { .. }), "{error:?}");
        std::fs::write(
            &path,
            serde_json::to_vec(&record("s1", true, Some(1))).expect("json"),
        )
        .expect("write");
        assert_eq!(
            launch_record(&path).expect("read").map(|r| r.session),
            Some("s1".into())
        );
    }

    #[test]
    fn a_record_maps_to_its_process_state() {
        let never = |_: u32| -> Option<bool> { panic!("no tty read for a gone process") };
        let no_pid = record("s1", true, None);
        assert_eq!(
            process_of(
                &no_pid,
                |_, _| panic!("no liveness read without a pid"),
                never
            ),
            Process::Gone
        );
        let mut started = record("s1", true, Some(7));
        started.started = Some("Mon Dec 30 10:00:00 2026".into());
        let alive = |pid: u32, at: Option<&str>| {
            assert_eq!((pid, at), (7, Some("Mon Dec 30 10:00:00 2026")));
            true
        };
        assert_eq!(
            process_of(&started, |_, _| false, never),
            Process::Gone,
            "another process now holds the pid"
        );
        assert_eq!(process_of(&started, alive, |_| None), Process::Unreadable);
        assert_eq!(
            process_of(&started, alive, |pid| Some(pid == 7)),
            Process::Terminal(true)
        );
        assert_eq!(
            process_of(&started, alive, |_| Some(false)),
            Process::Terminal(false)
        );
    }

    #[test]
    fn the_three_exits_are_their_own_codes() {
        use super::super::super::outcome::exit_code;
        assert_eq!(exit_code(&CliOutcome::LeaseLost), 26);
        assert_eq!(exit_code(&CliOutcome::LeaseUnread), 27);
        assert_eq!(exit_code(&CliOutcome::LeaseLostWarned), 28);
    }
}
