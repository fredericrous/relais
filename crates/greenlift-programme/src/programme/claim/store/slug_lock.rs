use super::super::rules::{held, is_work_of, Claim, ClaimKey, ClaimRecord, Contest, Holder, Kind};
use super::{io_error, read_all, ClaimError, Event, Store, CLAIM_FILE_MODE};
use greenlift_core::fsutil::write_atomic_unsynced;
use greenlift_core::procs::LockFile;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// What a hook's pass over a session's claims came to.
#[derive(Debug, Default)]
pub struct Pass {
    /// Claims refreshed or deleted.
    pub done: usize,
    /// Programmes whose lock was busy or that failed, and were left alone.
    pub skipped: usize,
    /// The programmes that failed, with why.
    pub failures: Vec<(ClaimKey, ClaimError)>,
}

impl Pass {
    /// One line per failed programme, naming it and the cause.
    pub fn failure_lines(&self) -> Vec<String> {
        self.failures
            .iter()
            .map(|(key, error)| format!("claims {}/{}: {error}", key.repo_key, key.slug))
            .collect()
    }
}

/// A programme's claim lock, held: the only way to write a claim.
#[derive(Debug)]
pub struct SlugLock<'a> {
    pub(super) _lock: LockFile,
    pub(super) store: &'a Store,
    pub(super) key: ClaimKey,
    pub(super) dir: PathBuf,
}

/// How a ticket came to be claimed as `work`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acquired {
    /// No live claim held it.
    Created,
    /// The session already held it as `work`.
    Refreshed,
    /// Another session's live `work` claim was taken.
    Stole,
}

/// What asking for a ticket as `work` came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// The claim was written; the event says how.
    Claimed {
        how: Acquired,
        /// The holder the ticket came from: the claim it stole; `None` when it was created or refreshed.
        from: Option<Holder>,
    },
    /// Another live session holds the ticket as `work`.
    Refused { holder: Holder, age_secs: u64 },
}

/// What releasing a ticket came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Released {
    Released,
    /// There was no claim to release.
    Absent,
    /// Another session holds it; nothing was deleted.
    NotHolder {
        holder: Holder,
    },
}

impl SlugLock<'_> {
    pub(super) fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.toml"))
    }

    pub(super) fn write(&self, id: &str, claim: &Claim) -> Result<(), ClaimError> {
        let path = self.path(id);
        let text = toml::to_string(claim).map_err(|source| ClaimError::Encode {
            path: path.clone(),
            source,
        })?;
        // Not synced: every other claimant of the programme waits for this
        // lock, and a claim need not outlive the host's sessions.
        write_atomic_unsynced(&path, &text, CLAIM_FILE_MODE)
            .map_err(io_error("writing the claim", &path))
    }

    pub(super) fn remove(&self, id: &str) -> Result<(), ClaimError> {
        let path = self.path(id);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_error("deleting the claim", &path)(e)),
        }
    }

    pub(super) fn log(
        &self,
        event: Event,
        id: &str,
        holder: Option<(&str, Kind)>,
        now: i64,
    ) -> Result<(), ClaimError> {
        self.store.log(event, &self.key, id, holder, now)
    }

    pub(super) fn log_record(
        &self,
        event: Event,
        id: &str,
        record: &ClaimRecord,
        now: i64,
    ) -> Result<(), ClaimError> {
        match record {
            ClaimRecord::Parsed(claim) => {
                self.log(event, id, Some((&claim.session, claim.kind)), now)
            }
            ClaimRecord::Unparsed { .. } => self.log(event, id, None, now),
        }
    }

    /// Moves this programme's `work` claims of `session` to `now`.
    pub(super) fn refresh_work(&self, session: &str, now: i64) -> Result<usize, ClaimError> {
        let mut refreshed = 0;
        for (id, record) in read_all(&self.dir)? {
            if let ClaimRecord::Parsed(claim) = record {
                if claim.session == session {
                    self.write(
                        &id,
                        &Claim {
                            refreshed_at: now,
                            ..claim
                        },
                    )?;
                    self.log(Event::Refresh, &id, Some((session, Kind::Work)), now)?;
                    refreshed += 1;
                }
            }
        }
        Ok(refreshed)
    }

    /// Deletes this programme's claims of `session`.
    pub(super) fn remove_work(&self, session: &str, now: i64) -> Result<usize, ClaimError> {
        let mut removed = 0;
        for (id, record) in read_all(&self.dir)? {
            if is_work_of(&record, session) {
                self.remove(&id)?;
                self.log_record(Event::Release, &id, &record, now)?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    /// Applies `ended/<session>` for every ended session: its `work` claims
    /// here go, and the tombstone with them once no programme holds one.
    pub(super) fn apply_tombstones(&self, now: i64) -> Result<(), ClaimError> {
        for session in self.store.ended_sessions()? {
            self.remove_work(&session, now)?;
            if !self.store.has_work_claim(&session)? {
                self.store.forget_ended(&session)?;
            }
        }
        Ok(())
    }

    /// Deletes the claims of closed tickets and the ones that no longer hold.
    pub fn sweep(&self, closed: &BTreeSet<String>, now: i64) -> Result<(), ClaimError> {
        for (id, record) in read_all(&self.dir)? {
            if closed.contains(&id) {
                self.remove(&id)?;
                self.log_record(Event::Sweep, &id, &record, now)?;
            } else if !held(&record, now) {
                self.remove(&id)?;
                self.log_record(Event::Expire, &id, &record, now)?;
            }
        }
        Ok(())
    }

    /// Takes `id` for `session` as `work`: a new claim, a refresh of its own,
    /// or (with [`Contest::Steal`]) another session's `work`.
    pub fn claim_work(
        &self,
        id: &str,
        session: &str,
        repo_display: &str,
        contest: Contest,
        now: i64,
    ) -> Result<Taken, ClaimError> {
        let existing = read_all(&self.dir)?.remove(id);
        let fresh = |from: Option<String>, claimed_at: i64| Claim {
            session: session.to_string(),
            kind: Kind::Work,
            claimed_at,
            refreshed_at: now,
            from,
            repo: repo_display.to_string(),
        };
        // `previous` is the holder the ticket came from, as `Taken` reports it.
        let (claim, event, previous) = match &existing {
            None => (fresh(None, now), Event::Create, None),
            Some(record) if !held(record, now) => {
                self.log_record(Event::Expire, id, record, now)?;
                (fresh(None, now), Event::Create, None)
            }
            Some(ClaimRecord::Parsed(held_claim)) if held_claim.session == session => (
                fresh(held_claim.from.clone(), held_claim.claimed_at),
                Event::Refresh,
                None,
            ),
            Some(record) => match contest {
                Contest::Refuse => {
                    return Ok(Taken::Refused {
                        holder: record.holder(),
                        age_secs: record.age_secs(now),
                    });
                }
                Contest::Steal => {
                    let holder = record.holder();
                    let from = match &holder {
                        Holder::Session { id, .. } => Some(id.clone()),
                        Holder::Unreadable => None,
                    };
                    (fresh(from, now), Event::Steal, Some(holder))
                }
            },
        };
        self.write(id, &claim)?;
        self.log(event, id, Some((session, Kind::Work)), now)?;
        let how = match event {
            Event::Refresh => Acquired::Refreshed,
            Event::Steal => Acquired::Stole,
            Event::Create | Event::Release | Event::Sweep | Event::Expire | Event::Skipped => {
                Acquired::Created
            }
        };
        Ok(Taken::Claimed {
            how,
            from: previous,
        })
    }

    /// Deletes `id`'s claim when `session` holds it.
    pub fn release(&self, id: &str, session: &str, now: i64) -> Result<Released, ClaimError> {
        match read_all(&self.dir)?.remove(id) {
            None => Ok(Released::Absent),
            Some(ClaimRecord::Parsed(claim)) if claim.session == session => {
                self.remove(id)?;
                self.log(Event::Release, id, Some((session, claim.kind)), now)?;
                Ok(Released::Released)
            }
            Some(record) => Ok(Released::NotHolder {
                holder: record.holder(),
            }),
        }
    }
}
