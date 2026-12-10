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

use super::claim::{held, Claim, ClaimRecord, Kind};
pub use super::session_state::Marker;

mod host;
pub mod resume;
pub mod roots;
pub use host::{
    probe_argv, read_registry, registry_dir, transcript_at, transcript_cwd, transcript_cwd_at,
    transcript_last_tool, transcript_mtime, Registry, Transcripts, PGREP_BUDGET,
    TRANSCRIPT_TAIL_BYTES,
};

/// A live session whose transcript was last written longer ago than this
/// is `silent` (t17's threshold).
pub const SILENT_AFTER_SECS: i64 = 30 * 60;

/// A claim claimed or refreshed this recently keeps its holder from being
/// judged `dead`: the launcher hands the claim to the session before
/// `claude` starts, and nothing names the session in between.
pub const HANDOVER_GRACE_SECS: i64 = 120;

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
    NoMatch,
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
    /// Its launch record says it runs in a cluster actor: nothing on this
    /// host can show it gone.
    pub actor: bool,
    /// What the session's own hooks last wrote, when that line still names
    /// a running process (or says `ended`): see [`super::session_state`].
    pub hook: Option<Marker>,
}

/// Judges one session, first match wins: a tombstone is `ended`, and so is
/// a hook line `ended` when no process runs (a registry file naming a live
/// pid, or `pgrep` finding the id, outweighs it: a hook's `ended` can come
/// from a session that was resumed); a hook line naming a running process
/// is `alive` whatever the transcript's age; a live
/// process, or a claim refreshed within [`HANDOVER_GRACE_SECS`], is
/// `alive` or `silent` by its transcript's age; with no process found and
/// both probes answering, a killed registry entry is `dead`, and a session
/// the registry names nowhere is `dead` when it holds a claim, has a uuid
/// id and its transcript is absent or older than [`SILENT_AFTER_SECS`]
/// (else `unknown`), or `ended` when it holds nothing; anything else is
/// `unknown`. A session recorded as a cluster actor is never `dead`: where
/// the rules above say `dead` it is `unknown`.
pub fn judge(watched: &Watched, evidence: &Evidence, now: i64) -> State {
    match judge_here(watched, evidence, now) {
        // A cluster actor leaves no trace on this host, so no process found
        // here does not show it gone: a waiter that died must not free the
        // claim of a session that may still work.
        State::Dead if evidence.actor => State::Unknown,
        state => state,
    }
}

fn judge_here(watched: &Watched, evidence: &Evidence, now: i64) -> State {
    let process_runs =
        matches!(evidence.registry, RegistryAnswer::Live(_)) || evidence.argv == Argv::Running;
    if evidence.tombstone || (evidence.hook == Some(Marker::Ended) && !process_runs) {
        return State::Ended;
    }
    // The session said it is running: no timer decides it is silent.
    if evidence.hook.is_some_and(|marker| marker != Marker::Ended) {
        return State::Alive;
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
        (RegistryAnswer::Killed(_), Argv::NoMatch | Argv::NotProbed) => State::Dead,
        (RegistryAnswer::Nowhere, Argv::NoMatch) if holds && transcript_stale => State::Dead,
        (RegistryAnswer::Nowhere, Argv::NoMatch | Argv::NotProbed) if !holds => State::Ended,
        (
            RegistryAnswer::Live(_)
            | RegistryAnswer::Killed(_)
            | RegistryAnswer::Nowhere
            | RegistryAnswer::NoAnswer,
            Argv::Running | Argv::NoMatch | Argv::NotProbed | Argv::NoAnswer,
        ) => State::Unknown,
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
            actor: false,
            hook: None,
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
    fn a_hook_line_decides_before_the_transcript_age() {
        let mut seen = evidence(RegistryAnswer::Nowhere, Argv::NoMatch, Some(NOW - 9_000));
        seen.hook = Some(Marker::Waiting(
            super::super::session_state::WaitKind::Permission,
        ));
        let watched = holder(NOW - 7_000);
        assert_eq!(judge(&watched, &seen, NOW), State::Alive, "no silent timer");
        seen.hook = Some(Marker::Ended);
        assert_eq!(judge(&watched, &seen, NOW), State::Ended);
        seen.hook = None;
        assert_eq!(
            judge(&watched, &seen, NOW),
            State::Dead,
            "no line: t01's signals"
        );
    }

    #[test]
    fn a_hook_ended_does_not_beat_a_live_process() {
        let mut seen = evidence(RegistryAnswer::Nowhere, Argv::Running, Some(NOW - 10));
        seen.hook = Some(Marker::Ended);
        assert_eq!(judge(&holder(NOW - 7_000), &seen, NOW), State::Alive);
        let mut registered = evidence(RegistryAnswer::Live(7), Argv::NoMatch, Some(NOW - 10));
        registered.hook = Some(Marker::Ended);
        assert_eq!(judge(&holder(NOW - 7_000), &registered, NOW), State::Alive);
    }

    #[test]
    fn a_hook_ended_with_no_process_is_ended() {
        let mut seen = evidence(RegistryAnswer::Killed(7), Argv::NoMatch, Some(NOW - 10));
        seen.hook = Some(Marker::Ended);
        assert_eq!(judge(&holder(NOW - 7_000), &seen, NOW), State::Ended);
    }

    #[test]
    fn a_hook_working_is_alive_with_a_day_old_transcript() {
        let mut seen = evidence(
            RegistryAnswer::Nowhere,
            Argv::NoMatch,
            Some(NOW - 24 * 3600),
        );
        seen.hook = Some(Marker::Working);
        assert_eq!(judge(&holder(NOW - 7_000), &seen, NOW), State::Alive);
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
            judge(&old, &evidence(live, Argv::NoMatch, Some(NOW - 60)), NOW),
            State::Alive
        );
        assert_eq!(
            judge(&old, &evidence(live, Argv::NoMatch, None), NOW),
            State::Alive
        );
        let silent = evidence(live, Argv::NoMatch, Some(NOW - 31 * 60));
        assert_eq!(judge(&old, &silent, NOW), State::Silent);
        assert_eq!(silent_minutes(&silent, NOW), Some(31));
        let by_argv = evidence(RegistryAnswer::Nowhere, Argv::Running, Some(NOW));
        assert_eq!(judge(&old, &by_argv, NOW), State::Alive);
    }

    #[test]
    fn a_claim_refreshed_within_the_grace_is_alive_with_no_process() {
        let seen = evidence(RegistryAnswer::Nowhere, Argv::NoMatch, None);
        assert_eq!(judge(&holder(NOW - 60), &seen, NOW), State::Alive);
        assert_eq!(judge(&holder(NOW - 600), &seen, NOW), State::Dead);
    }

    #[test]
    fn a_killed_entry_is_dead_but_only_when_argv_answered() {
        let old = holder(NOW - 3600);
        let killed = RegistryAnswer::Killed(9);
        assert_eq!(
            judge(&old, &evidence(killed, Argv::NoMatch, Some(NOW)), NOW),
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
            judge(&old, &evidence(nowhere, Argv::NoMatch, None), NOW),
            State::Dead
        );
        let stale = Some(NOW - 31 * 60);
        assert_eq!(
            judge(&old, &evidence(nowhere, Argv::NoMatch, stale), NOW),
            State::Dead
        );
        let fresh = Some(NOW - 60);
        assert_eq!(
            judge(&old, &evidence(nowhere, Argv::NoMatch, fresh), NOW),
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
            judge(&driver, &evidence(nowhere, Argv::NoMatch, fresh), NOW),
            State::Ended
        );
    }

    #[test]
    fn a_recorded_actor_with_no_process_is_unknown_never_dead() {
        let old = holder(NOW - 3600);
        for (registry, argv) in [
            (RegistryAnswer::Nowhere, Argv::NoMatch),
            (RegistryAnswer::Killed(9), Argv::NoMatch),
        ] {
            let mut seen = evidence(registry, argv, None);
            assert_eq!(judge(&old, &seen, NOW), State::Dead);
            seen.actor = true;
            assert_eq!(judge(&old, &seen, NOW), State::Unknown);
        }
        let mut running = evidence(RegistryAnswer::Nowhere, Argv::Running, None);
        running.actor = true;
        assert_eq!(judge(&old, &running, NOW), State::Alive);
    }

    #[test]
    fn no_registry_answer_or_no_pgrep_is_unknown() {
        let old = holder(NOW - 3600);
        let none = evidence(RegistryAnswer::NoAnswer, Argv::NoMatch, None);
        assert_eq!(judge(&old, &none, NOW), State::Unknown);
        let no_pgrep = evidence(RegistryAnswer::Nowhere, Argv::NoAnswer, None);
        assert_eq!(judge(&old, &no_pgrep, NOW), State::Unknown);
    }
}
