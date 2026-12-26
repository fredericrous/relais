//! The migration's journal: one entry per step, written before the step
//! acts (its intent) and again once it is done, so a migrate or a revert
//! stopped at any point is finished or undone by the next run. It lives
//! beside the lock, outside every directory a step moves.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

/// Where a step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EntryState {
    /// The step was about to act: the disk says whether it did.
    Intended,
    /// The step is done.
    Done,
    /// Its revert was about to act: the disk says whether it did.
    RevertIntended,
}

/// One step of the migration, by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub(crate) step: String,
    pub(crate) state: EntryState,
    /// The refs a `refs:<repo>` step moved, below `refs/relais/`, so a
    /// revert moves back those and no ref greenlift wrote since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) refs: Vec<String>,
    /// The `denyAgents` values a `deny-agents:<file>` step replaces,
    /// written before the file is, so a revert puts back exactly those.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) values: Vec<Glob>,
}

/// One `denyAgents` value the migration replaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Glob {
    /// The key as git lists it.
    pub(crate) key: String,
    /// The value that named relais's agents.
    pub(crate) old: String,
    /// Whether its new spelling was in the file already, so the old one was
    /// only removed.
    #[serde(default)]
    pub(crate) new_present: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Journal {
    pub(crate) entries: Vec<Entry>,
}

impl Journal {
    /// The journal at `path`; an absent file is an empty journal. A step
    /// name or a glob value this binary does not know makes the whole
    /// journal unreadable, so no later step acts on a guess.
    pub(crate) fn load(path: &Path) -> io::Result<Self> {
        let invalid = |why: String| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {why}", path.display()),
            )
        };
        let journal: Self = match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).map_err(|error| invalid(error.to_string()))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        if let Some(entry) = journal
            .entries
            .iter()
            .find(|entry| super::Step::parse(&entry.step).is_none())
        {
            return Err(invalid(format!("unknown step `{}`", entry.step)));
        }
        if let Some(glob) = journal
            .entries
            .iter()
            .flat_map(|entry| &entry.values)
            .find(|glob| super::globs::renamed(&glob.old).is_none())
        {
            return Err(invalid(format!("unknown glob value `{}`", glob.old)));
        }
        Ok(journal)
    }

    /// Write the whole journal: a temporary file beside it, then a rename,
    /// so a reader never sees half of it.
    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let staging = path.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&staging, format!("{text}\n"))?;
        std::fs::rename(&staging, path)
    }

    pub(crate) fn entry(&self, step: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.step == step)
    }

    /// Record `state` for `step`, keeping its refs unless `refs` is given.
    pub(crate) fn set(&mut self, step: &str, state: EntryState, refs: Option<Vec<String>>) {
        match self.entries.iter_mut().find(|entry| entry.step == step) {
            Some(entry) => {
                entry.state = state;
                if let Some(refs) = refs {
                    entry.refs = refs;
                }
            }
            None => self.entries.push(Entry {
                step: step.to_string(),
                state,
                refs: refs.unwrap_or_default(),
                values: Vec::new(),
            }),
        }
    }

    /// Replace the values recorded for `step`, which [`Self::set`] made.
    pub(crate) fn record(&mut self, step: &str, values: Vec<Glob>) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.step == step) {
            entry.values = values;
        }
    }

    /// Forget a reverted step.
    pub(crate) fn remove(&mut self, step: &str) {
        self.entries.retain(|entry| entry.step != step);
    }

    /// The first step that is not done, when one is: an interrupted migrate
    /// or revert, which the next `greenlift migrate` or `--revert` finishes.
    pub(crate) fn unfinished(&self) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| entry.state != EntryState::Done)
    }
}
