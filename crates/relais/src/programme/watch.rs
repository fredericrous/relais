//! Which sessions of a programme are alive (drive-only t20): the sessions
//! its `work` claims name, each judged from the host's process evidence and
//! its transcript's age. The judgement ([`judge`]) is pure; the readers
//! below it gather the evidence it takes.
//!
//! Claude Code's session registry, `<config dir>/sessions/<pid>.json`, is
//! the host's undocumented store, read under ADR-0088's limits: only read,
//! only `*.json` files (a `*.key` file holds peer tokens and is never
//! opened), only files with `peerProtocol` 1, and anything that does not
//! read is no evidence, never a session gone. greenbelay reads the same
//! store (`greenbelay-guard/src/host_session.rs`); one shared probe is a
//! follow-up (the plan's Decision log).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::claim::{held, Claim, ClaimRecord, Kind};

/// A live session whose transcript was last written longer ago than this
/// is `silent` (t17's threshold).
pub const SILENT_AFTER_SECS: i64 = 30 * 60;

/// A claim claimed or refreshed this recently keeps its holder from being
/// judged `dead`: the launcher hands the claim to the session before
/// `claude` starts, and nothing names the session in between.
pub const HANDOVER_GRACE_SECS: i64 = 120;

/// How long one `pgrep` may take before it is killed and read as no
/// answer.
pub const PGREP_BUDGET: Duration = Duration::from_secs(2);

/// The registry format this reader knows.
const SUPPORTED_PEER_PROTOCOL: u64 = 1;

/// What a session is to the programme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    /// Claimed a ticket itself, or handed one to a session.
    Driver,
    /// Holds a ticket that came from another session.
    Ticket,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Driver => "driver",
            Self::Ticket => "ticket",
        }
    }
}

/// What a session is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Alive,
    /// Alive, its transcript older than [`SILENT_AFTER_SECS`].
    Silent,
    /// Its process is gone and its claims were not freed.
    Dead,
    /// It ended: a tombstone, or a driver that holds nothing and that the
    /// registry no longer names.
    Ended,
    /// The evidence does not decide.
    Unknown,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Alive => "alive",
            Self::Silent => "silent",
            Self::Dead => "dead",
            Self::Ended => "ended",
            Self::Unknown => "unknown",
        }
    }
}

/// A session the programme's claims name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    pub session: String,
    pub role: Role,
    /// The ticket ids whose `work` claim it holds, sorted.
    pub tickets: Vec<String>,
    /// Unix seconds of the newest refresh among its claims; `None` for a
    /// driver that holds nothing.
    pub last_claim_at: Option<i64>,
}

/// The sessions a programme's claims name at `now`: every holder of a
/// live `work` claim (a `ticket` when each of its claims came `from`
/// another session, else a `driver`), then the newest `from` session, by
/// `claimed_at`, that holds nothing itself, as a `driver`. Drivers first,
/// then by session.
pub fn sessions(records: &BTreeMap<String, ClaimRecord>, now: i64) -> Vec<Watched> {
    let mut holders: BTreeMap<&str, Watched> = BTreeMap::new();
    let mut handed: Vec<(&str, i64)> = Vec::new();
    for (id, record) in records {
        let ClaimRecord::Parsed(
            claim @ Claim {
                kind: Kind::Work, ..
            },
        ) = record
        else {
            continue;
        };
        if !held(record, now) {
            continue;
        }
        let entry = holders
            .entry(claim.session.as_str())
            .or_insert_with(|| Watched {
                session: claim.session.clone(),
                role: Role::Ticket,
                tickets: Vec::new(),
                last_claim_at: None,
            });
        entry.tickets.push(id.clone());
        entry.last_claim_at = entry.last_claim_at.max(Some(claim.refreshed_at));
        match claim.from.as_deref() {
            None => entry.role = Role::Driver,
            Some(from) => handed.push((from, claim.claimed_at)),
        }
    }
    let newest_from = handed
        .into_iter()
        .filter(|(from, _)| !holders.contains_key(from))
        .max_by_key(|&(from, claimed_at)| (claimed_at, from))
        .map(|(from, _)| from.to_string());
    let mut found: Vec<Watched> = holders.into_values().collect();
    for watched in &mut found {
        watched.tickets.sort();
    }
    if let Some(session) = newest_from {
        found.push(Watched {
            session,
            role: Role::Driver,
            tickets: Vec::new(),
            last_claim_at: None,
        });
    }
    found.sort_by(|left, right| (left.role, &left.session).cmp(&(right.role, &right.session)));
    found
}

/// What the host registry says of one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryAnswer {
    /// A file names it, and its pid runs.
    Live(u32),
    /// Every file naming it has a gone pid (a `kill -9` leaves its file).
    Killed(u32),
    /// The registry read whole, with at least one file, names it nowhere.
    Nowhere,
    /// The registry does not decide: unreadable, empty, or a file that
    /// does not read might have named it.
    NoAnswer,
}

/// What `pgrep -f -- <session>` said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Argv {
    /// A process has the session id in its arguments.
    Running,
    /// No process has.
    None,
    /// The session id is not a canonical uuid: no pattern is built from it.
    NotProbed,
    /// `pgrep` failed, hung or is missing.
    NoAnswer,
}

/// Everything [`judge`] reads about one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Evidence {
    pub registry: RegistryAnswer,
    pub argv: Argv,
    /// Unix seconds of the newest write to its transcripts.
    pub transcript_at: Option<i64>,
    /// `claims/ended/<session>` exists.
    pub tombstone: bool,
}

/// Judges one session, first match wins: a tombstone is `ended`; a live
/// process, or a claim refreshed within [`HANDOVER_GRACE_SECS`], is
/// `alive` or `silent` by its transcript's age; with no process found and
/// both probes answering, a killed registry entry is `dead`, and a session
/// the registry names nowhere is `dead` when it holds a claim, has a uuid
/// id and its transcript is absent or older than [`SILENT_AFTER_SECS`]
/// (else `unknown`), or `ended` when it holds nothing; anything else is
/// `unknown`.
pub fn judge(watched: &Watched, evidence: &Evidence, now: i64) -> State {
    if evidence.tombstone {
        return State::Ended;
    }
    let transcript_stale = evidence
        .transcript_at
        .is_none_or(|at| now - at > SILENT_AFTER_SECS);
    let handing_over = watched
        .last_claim_at
        .is_some_and(|at| now - at < HANDOVER_GRACE_SECS);
    let live = matches!(evidence.registry, RegistryAnswer::Live(_))
        || evidence.argv == Argv::Running
        || handing_over;
    if live {
        return match evidence.transcript_at {
            Some(_) if transcript_stale => State::Silent,
            _ => State::Alive,
        };
    }
    let holds = watched.last_claim_at.is_some();
    match (evidence.registry, evidence.argv) {
        (RegistryAnswer::Killed(_), Argv::None | Argv::NotProbed) => State::Dead,
        (RegistryAnswer::Nowhere, Argv::None) if holds && transcript_stale => State::Dead,
        (RegistryAnswer::Nowhere, Argv::None | Argv::NotProbed) if !holds => State::Ended,
        _ => State::Unknown,
    }
}

/// The transcript's age in whole minutes, `None` without one.
pub fn silent_minutes(evidence: &Evidence, now: i64) -> Option<i64> {
    evidence.transcript_at.map(|at| (now - at).max(0) / 60)
}

/// Whether `session` is a canonical 8-4-4-4-12 hex uuid: only such an id
/// becomes a `pgrep` pattern or a file name to look for.
pub fn is_uuid(session: &str) -> bool {
    let groups: Vec<&str> = session.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.chars().all(|c| c.is_ascii_hexdigit()))
}

/// One parsed registry file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEntry {
    pub session: String,
    pub pid: u32,
}

/// The registry as read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Registry {
    pub entries: Vec<HostEntry>,
    /// The directory listed and every `*.json` in it parsed.
    pub complete: bool,
}

/// `$CLAUDE_CONFIG_DIR/sessions`, else `~/.claude/sessions`.
pub fn registry_dir() -> Option<PathBuf> {
    greenlift_core::paths::claude_projects_dir()
        .ok()
        .and_then(|projects| projects.parent().map(|dir| dir.join("sessions")))
}

/// Reads every `*.json` file of the registry `dir`. A missing directory is
/// an empty, complete registry (which still decides nothing: see
/// [`Registry::answer`]).
pub fn read_registry(dir: &Path) -> Registry {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Registry {
                entries: Vec::new(),
                complete: true,
            };
        }
        Err(_) => return Registry::default(),
    };
    let mut registry = Registry {
        entries: Vec::new(),
        complete: true,
    };
    for entry in entries {
        let Ok(entry) = entry else {
            registry.complete = false;
            continue;
        };
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        match std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| parse_entry(&text))
        {
            Some(found) => registry.entries.push(found),
            None => registry.complete = false,
        }
    }
    registry
}

fn parse_entry(text: &str) -> Option<HostEntry> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    if value.get("peerProtocol")?.as_u64()? != SUPPORTED_PEER_PROTOCOL {
        return None;
    }
    Some(HostEntry {
        session: value.get("sessionId")?.as_str()?.to_owned(),
        pid: u32::try_from(value.get("pid")?.as_u64()?).ok()?,
    })
}

impl Registry {
    /// What the registry says of `session`, `alive` answering for a pid.
    pub fn answer(&self, session: &str, alive: impl Fn(u32) -> bool) -> RegistryAnswer {
        let pids: Vec<u32> = self
            .entries
            .iter()
            .filter(|entry| entry.session == session)
            .map(|entry| entry.pid)
            .collect();
        if let Some(&pid) = pids.iter().find(|&&pid| alive(pid)) {
            return RegistryAnswer::Live(pid);
        }
        match pids.first() {
            Some(&pid) if self.complete => RegistryAnswer::Killed(pid),
            None if self.complete && !self.entries.is_empty() => RegistryAnswer::Nowhere,
            _ => RegistryAnswer::NoAnswer,
        }
    }
}

/// Asks `pgrep -f -- <session>` whether a process has the session id in
/// its arguments, killed past [`PGREP_BUDGET`].
pub fn probe_argv(session: &str) -> Argv {
    if !is_uuid(session) {
        return Argv::NotProbed;
    }
    let Ok(mut child) = Command::new("pgrep")
        .args(["-f", "--", session])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Argv::NoAnswer;
    };
    let deadline = Instant::now() + PGREP_BUDGET;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return match status.code() {
                    Some(0) => Argv::Running,
                    Some(1) => Argv::None,
                    _ => Argv::NoAnswer,
                };
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) | Err(_) => {
                let _ = child.kill(); // past its budget: the answer is "no answer"
                let _ = child.wait(); // reaping only
                return Argv::NoAnswer;
            }
        }
    }
}

/// Unix seconds of the newest write to `session`'s transcripts under
/// `projects`: its main `.jsonl` and its subagents'. `None` when none is
/// found, or the id is not a uuid.
pub fn transcript_at(projects: &Path, session: &str) -> Option<i64> {
    if !is_uuid(session) {
        return None;
    }
    let main = greenlift_core::paths::find_transcript(projects, session)?;
    let mut files = greenlift_core::paths::subagent_transcripts(&main);
    files.push(main);
    files
        .iter()
        .filter_map(|path| {
            std::fs::metadata(path)
                .and_then(|meta| meta.modified())
                .ok()
        })
        .filter_map(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .filter_map(|since| i64::try_from(since.as_secs()).ok())
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;
    const S: &str = "8bb6764f-151b-4253-babc-3bdc164677a0";

    fn work(session: &str, from: Option<&str>, claimed_at: i64, refreshed_at: i64) -> ClaimRecord {
        ClaimRecord::Parsed(Claim {
            session: session.to_string(),
            kind: Kind::Work,
            claimed_at,
            refreshed_at,
            from: from.map(str::to_string),
            repo: "/r".to_string(),
        })
    }

    fn holder(last: i64) -> Watched {
        Watched {
            session: S.to_string(),
            role: Role::Ticket,
            tickets: vec!["t1".to_string()],
            last_claim_at: Some(last),
        }
    }

    fn evidence(registry: RegistryAnswer, argv: Argv, transcript_at: Option<i64>) -> Evidence {
        Evidence {
            registry,
            argv,
            transcript_at,
            tombstone: false,
        }
    }

    #[test]
    fn roles_come_from_the_claims_and_only_the_newest_handing_driver_is_added() {
        let mut records = BTreeMap::new();
        records.insert(
            "t1".into(),
            work("s-ticket", Some("d-old"), NOW - 900, NOW - 60),
        );
        records.insert(
            "t2".into(),
            work("s-ticket2", Some("d-new"), NOW - 300, NOW - 60),
        );
        records.insert("t3".into(), work("d-self", None, NOW - 100, NOW - 50));
        records.insert("t4".into(), work("d-self", Some("x"), NOW - 1000, NOW - 40));
        let found = sessions(&records, NOW);
        let summary: Vec<(&str, Role, Vec<String>, Option<i64>)> = found
            .iter()
            .map(|w| {
                (
                    w.session.as_str(),
                    w.role,
                    w.tickets.clone(),
                    w.last_claim_at,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("d-new", Role::Driver, vec![], None),
                (
                    "d-self",
                    Role::Driver,
                    vec!["t3".into(), "t4".into()],
                    Some(NOW - 40)
                ),
                ("s-ticket", Role::Ticket, vec!["t1".into()], Some(NOW - 60)),
                ("s-ticket2", Role::Ticket, vec!["t2".into()], Some(NOW - 60)),
            ]
        );
    }

    #[test]
    fn expired_and_handoff_claims_name_nobody() {
        let mut records = BTreeMap::new();
        records.insert("t1".into(), work("gone", None, 0, 0));
        records.insert(
            "t2".into(),
            ClaimRecord::Parsed(Claim {
                session: "h".into(),
                kind: Kind::Handoff,
                claimed_at: NOW,
                refreshed_at: NOW,
                from: None,
                repo: "/r".into(),
            }),
        );
        records.insert("t3".into(), ClaimRecord::Unparsed { modified_at: NOW });
        assert!(sessions(&records, NOW).is_empty());
    }

    #[test]
    fn a_tombstone_is_ended_whatever_else_is_seen() {
        let mut seen = evidence(RegistryAnswer::Live(1), Argv::Running, Some(NOW));
        seen.tombstone = true;
        assert_eq!(judge(&holder(NOW - 3600), &seen, NOW), State::Ended);
    }

    #[test]
    fn a_live_process_is_alive_or_silent_by_its_transcript() {
        let old = holder(NOW - 3600);
        let live = RegistryAnswer::Live(7);
        assert_eq!(
            judge(&old, &evidence(live, Argv::None, Some(NOW - 60)), NOW),
            State::Alive
        );
        assert_eq!(
            judge(&old, &evidence(live, Argv::None, None), NOW),
            State::Alive
        );
        let silent = evidence(live, Argv::None, Some(NOW - 31 * 60));
        assert_eq!(judge(&old, &silent, NOW), State::Silent);
        assert_eq!(silent_minutes(&silent, NOW), Some(31));
        let by_argv = evidence(RegistryAnswer::Nowhere, Argv::Running, Some(NOW));
        assert_eq!(judge(&old, &by_argv, NOW), State::Alive);
    }

    #[test]
    fn a_claim_refreshed_within_the_grace_is_alive_with_no_process() {
        let seen = evidence(RegistryAnswer::Nowhere, Argv::None, None);
        assert_eq!(judge(&holder(NOW - 60), &seen, NOW), State::Alive);
        assert_eq!(judge(&holder(NOW - 600), &seen, NOW), State::Dead);
    }

    #[test]
    fn a_killed_entry_is_dead_but_only_when_argv_answered() {
        let old = holder(NOW - 3600);
        let killed = RegistryAnswer::Killed(9);
        assert_eq!(
            judge(&old, &evidence(killed, Argv::None, Some(NOW)), NOW),
            State::Dead
        );
        assert_eq!(
            judge(&old, &evidence(killed, Argv::NotProbed, None), NOW),
            State::Dead
        );
        assert_eq!(
            judge(&old, &evidence(killed, Argv::NoAnswer, None), NOW),
            State::Unknown
        );
    }

    #[test]
    fn named_nowhere_is_dead_only_with_a_stale_transcript_a_uuid_and_a_claim() {
        let old = holder(NOW - 3600);
        let nowhere = RegistryAnswer::Nowhere;
        assert_eq!(
            judge(&old, &evidence(nowhere, Argv::None, None), NOW),
            State::Dead
        );
        let stale = Some(NOW - 31 * 60);
        assert_eq!(
            judge(&old, &evidence(nowhere, Argv::None, stale), NOW),
            State::Dead
        );
        let fresh = Some(NOW - 60);
        assert_eq!(
            judge(&old, &evidence(nowhere, Argv::None, fresh), NOW),
            State::Unknown
        );
        assert_eq!(
            judge(&old, &evidence(nowhere, Argv::NotProbed, None), NOW),
            State::Unknown
        );
        let mut driver = holder(0);
        driver.last_claim_at = None;
        driver.role = Role::Driver;
        assert_eq!(
            judge(&driver, &evidence(nowhere, Argv::None, fresh), NOW),
            State::Ended
        );
    }

    #[test]
    fn no_registry_answer_or_no_pgrep_is_unknown() {
        let old = holder(NOW - 3600);
        let none = evidence(RegistryAnswer::NoAnswer, Argv::None, None);
        assert_eq!(judge(&old, &none, NOW), State::Unknown);
        let no_pgrep = evidence(RegistryAnswer::Nowhere, Argv::NoAnswer, None);
        assert_eq!(judge(&old, &no_pgrep, NOW), State::Unknown);
    }

    #[test]
    fn the_registry_answers_only_when_it_read_whole_and_held_a_file() {
        let entry = |session: &str, pid| HostEntry {
            session: session.into(),
            pid,
        };
        let registry = Registry {
            entries: vec![entry(S, 10), entry(S, 11), entry("other", 12)],
            complete: true,
        };
        assert_eq!(
            registry.answer(S, |pid| pid == 11),
            RegistryAnswer::Live(11)
        );
        assert_eq!(registry.answer(S, |_| false), RegistryAnswer::Killed(10));
        assert_eq!(registry.answer("x", |_| false), RegistryAnswer::Nowhere);
        let partial = Registry {
            complete: false,
            ..registry.clone()
        };
        assert_eq!(partial.answer(S, |pid| pid == 10), RegistryAnswer::Live(10));
        assert_eq!(partial.answer(S, |_| false), RegistryAnswer::NoAnswer);
        assert_eq!(partial.answer("x", |_| false), RegistryAnswer::NoAnswer);
        let empty = Registry {
            entries: Vec::new(),
            complete: true,
        };
        assert_eq!(empty.answer(S, |_| false), RegistryAnswer::NoAnswer);
    }

    #[test]
    fn the_registry_reads_json_files_of_protocol_1_and_never_a_key_file() {
        let dir = greenlift_core::test_support::temp_dir("watch-registry");
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        write(
            "10.json",
            &format!(r#"{{"pid":10,"sessionId":"{S}","peerProtocol":1}}"#),
        );
        // A key file that would not parse: reading it would make the registry incomplete.
        write("10.abcdef.key", "not json");
        let registry = read_registry(&dir);
        assert_eq!(
            registry,
            Registry {
                entries: vec![HostEntry {
                    session: S.into(),
                    pid: 10
                }],
                complete: true
            }
        );
        write("11.json", r#"{"pid":11,"sessionId":"x","peerProtocol":2}"#);
        let newer = read_registry(&dir);
        assert!(!newer.complete, "a protocol-2 file is no evidence");
        assert_eq!(newer.entries.len(), 1);
        assert!(read_registry(&dir.join("missing")).complete);
    }

    #[test]
    fn only_a_canonical_uuid_is_probed() {
        assert!(is_uuid(S));
        assert!(!is_uuid("s1"));
        assert!(!is_uuid("8bb6764f-151b-4253-babc-3bdc164677a"));
        assert!(!is_uuid("8bb6764f-151b-4253-babc-3bdc164677a0/.."));
        assert!(!is_uuid(".*"));
        assert_eq!(probe_argv("s1"), Argv::NotProbed);
        assert_eq!(probe_argv(".*"), Argv::NotProbed);
        assert_eq!(transcript_at(Path::new("/"), "s1"), None);
    }

    #[test]
    fn the_transcript_age_counts_the_subagents() {
        let projects = greenlift_core::test_support::temp_dir("watch-transcript");
        let slug = projects.join("-r");
        std::fs::create_dir_all(slug.join(S).join("subagents")).unwrap();
        let main = slug.join(format!("{S}.jsonl"));
        let agent = slug.join(S).join("subagents").join("agent-a1.jsonl");
        std::fs::write(&main, "{}").unwrap();
        std::fs::write(&agent, "{}").unwrap();
        let at = |secs: i64| {
            std::time::UNIX_EPOCH + Duration::from_secs(u64::try_from(secs).expect("positive"))
        };
        let set = |path: &Path, secs| {
            std::fs::File::options()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(at(secs)))
                .unwrap();
        };
        set(&main, NOW - 3600);
        set(&agent, NOW - 60);
        assert_eq!(transcript_at(&projects, S), Some(NOW - 60));
    }
}
