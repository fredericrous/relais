//! The launches that left a bump queued because they did no work: one file
//! per entry, `programme-bumps/idle/<the entry's file name>`, written by
//! rename. The entry file is never rewritten, so an `unbump` cannot be
//! undone; the file here goes with its entry.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{failed, BumpError, Bumps, Entry, TicketRef};

pub(super) const IDLE_DIR: &str = "idle";

/// The idle launches of one entry.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Record {
    /// The arrival of the bump the sessions did not spend.
    at_ms: u64,
    /// In the order they were recorded.
    sessions: Vec<String>,
}

/// Where a session stands among the idle launches of its bump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleLaunch {
    /// 1 for the first idle session of the bump.
    pub nth: usize,
    /// Whether this is the first time the session is seen.
    pub new: bool,
}

impl Bumps {
    pub(super) fn entry_name(ticket: &TicketRef, at_ms: u64) -> String {
        format!("{at_ms:016}-{}{}", ticket.encoded(), super::SUFFIX)
    }

    fn idle_record(&self, name: &str) -> Result<Record, BumpError> {
        let path = self.dir.join(IDLE_DIR).join(name);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Record::default())
            }
            Err(error) => return Err(failed("reading", &path)(error)),
        };
        serde_json::from_str(&text)
            .map_err(|error| failed("parsing", &path)(std::io::Error::other(error)))
    }

    /// Where `session` would stand, writing nothing.
    pub fn idle_launch(
        &self,
        ticket: &TicketRef,
        at_ms: u64,
        session: &str,
    ) -> Result<IdleLaunch, BumpError> {
        let record = self.idle_record(&Self::entry_name(ticket, at_ms))?;
        Ok(standing_of(&record.sessions, session))
    }

    /// Records `session` as an idle launch of the bump, once.
    pub fn note_idle_launch(
        &self,
        ticket: &TicketRef,
        at_ms: u64,
        session: &str,
    ) -> Result<IdleLaunch, BumpError> {
        let name = Self::entry_name(ticket, at_ms);
        let mut record = self.idle_record(&name)?;
        let launch = standing_of(&record.sessions, session);
        if !launch.new {
            return Ok(launch);
        }
        record.at_ms = at_ms;
        record.sessions.push(session.to_string());
        let dir = self.dir.join(IDLE_DIR);
        create_private(&dir)?;
        let path = dir.join(&name);
        let text = serde_json::to_string(&record)
            .map_err(|error| failed("encoding", &path)(std::io::Error::other(error)))?;
        let temporary = dir.join(format!(".{at_ms:016}.{}.tmp", std::process::id()));
        if let Err(error) =
            std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, &path))
        {
            let _ = std::fs::remove_file(&temporary); // best effort: the write's own error is the one reported
            return Err(failed("writing", &path)(error));
        }
        Ok(launch)
    }

    /// Removes the one entry of `ticket` that arrived at `at_ms`, with its
    /// idle record and the ticket's wait; a later bump of the ticket stays.
    /// `None` when that entry is gone already.
    pub fn spend(&self, ticket: &TicketRef, at_ms: u64) -> Result<Option<Entry>, BumpError> {
        let name = Self::entry_name(ticket, at_ms);
        let path = self.dir.join(&name);
        let Some(entry) = Self::parse_file(&path) else {
            return Ok(None);
        };
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(failed("deleting", &path)(error)),
        }
        self.forget_idle(&path);
        super::waits::Waits::in_bumps_dir(&self.dir).remove(ticket);
        Ok(Some(entry))
    }

    /// Takes the idle record of the entry file `entry` away. One that stays
    /// is never read again: a later bump has another arrival.
    pub(super) fn forget_idle(&self, entry: &std::path::Path) {
        if let Some(name) = entry.file_name() {
            let record: PathBuf = self.dir.join(IDLE_DIR).join(name);
            let _ = std::fs::remove_file(record); // best effort: see above
        }
    }
}

fn standing_of(sessions: &[String], session: &str) -> IdleLaunch {
    match sessions.iter().position(|one| one == session) {
        Some(at) => IdleLaunch {
            nth: at + 1,
            new: false,
        },
        None => IdleLaunch {
            nth: sessions.len() + 1,
            new: true,
        },
    }
}

fn create_private(dir: &std::path::Path) -> Result<(), BumpError> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir).map_err(failed("creating", dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spending_one_of_two_entry_files_leaves_the_later_bump_and_unbump_clears_the_record() {
        let state = greenlift_core::test_support::short_temp_dir("bump-idle");
        let bumps = Bumps::in_state_dir(&state);
        let ticket = TicketRef::parse("r:p/a").expect("ticket");
        bumps.add(&ticket, "person", "first", 7).expect("first");
        // What a bump that raced the first leaves behind.
        let later = Entry {
            ticket: ticket.to_string(),
            by: "agent".into(),
            why: "second".into(),
            at_ms: 9,
        };
        std::fs::write(
            bumps.dir.join(Bumps::entry_name(&ticket, 9)),
            serde_json::to_string(&later).expect("json"),
        )
        .expect("write");
        let seen = bumps.note_idle_launch(&ticket, 7, "s1").expect("s1");
        assert_eq!((seen.nth, seen.new), (1, true));
        let again = bumps.note_idle_launch(&ticket, 7, "s1").expect("again");
        assert_eq!((again.nth, again.new), (1, false));
        let spent = bumps.spend(&ticket, 7).expect("spend").expect("entry");
        assert_eq!(spent.why, "first");
        assert!(!bumps
            .dir
            .join(IDLE_DIR)
            .join(Bumps::entry_name(&ticket, 7))
            .exists());
        assert_eq!(bumps.list().expect("list"), [later]);
        bumps.note_idle_launch(&ticket, 9, "s2").expect("s2");
        bumps.remove(&ticket).expect("unbump").expect("queued");
        assert!(!bumps
            .dir
            .join(IDLE_DIR)
            .join(Bumps::entry_name(&ticket, 9))
            .exists());
    }
}
