//! The closed and merged pull requests of one Forgejo repository, kept
//! between passes: a long list takes minutes to page through. Open ones are
//! never kept. The file is only a cache: nothing it cannot do fails a listing.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, FixedOffset};
use greenlift_core::fsutil::{ensure_private_dir, write_atomic_with_mode};
use serde::{Deserialize, Serialize};

use super::pull_request::{PrState, PullRequest};

/// Another version's file is read as no file.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    /// The newest `updated_at` the server gave.
    updated_at: DateTime<FixedOffset>,
    pulls: Vec<PullRequest>,
}

/// What a file held.
pub(super) struct Kept {
    pub(super) updated_at: DateTime<FixedOffset>,
    pub(super) pulls: Vec<PullRequest>,
}

/// A listed pull request and when it last changed; `None` when the server did
/// not say in words that read as a date.
pub(super) struct Dated {
    pub(super) pr: PullRequest,
    pub(super) updated: Option<DateTime<FixedOffset>>,
}

/// The line said of `file`: why, and what follows.
pub(super) fn note(file: &Path, cause: &str, follows: &str) -> String {
    format!("pull request cache {}: {cause}; {follows}", file.display())
}

/// The newest of `floor` and the dates of `read`; `None` when one is undated,
/// and the listing is then not kept.
pub(super) fn newest(
    read: &[Dated],
    floor: DateTime<FixedOffset>,
) -> Option<DateTime<FixedOffset>> {
    read.iter()
        .try_fold(floor, |newest, read| Some(newest.max(read.updated?)))
}

/// One entry per number, the later one winning.
pub(super) fn by_number(pulls: impl Iterator<Item = PullRequest>) -> Vec<PullRequest> {
    let merged: BTreeMap<u64, PullRequest> = pulls.map(|pr| (pr.number, pr)).collect();
    merged.into_values().collect()
}

/// What `file` holds: `None` when there is none, else why it cannot be used.
pub(super) fn load(file: &Path) -> Result<Option<Kept>, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(cause) => return Err(cause.to_string()),
    };
    let document: Document = serde_json::from_str(&text).map_err(|cause| cause.to_string())?;
    if document.version != VERSION {
        return Err(format!("version {} is not {VERSION}", document.version));
    }
    Ok(Some(Kept {
        updated_at: document.updated_at,
        pulls: document.pulls,
    }))
}

/// Replaces `file` with the closed and merged of `pulls`, telling `say` when
/// it cannot.
pub(super) fn keep(
    file: &Path,
    pulls: &[PullRequest],
    updated_at: DateTime<FixedOffset>,
    say: &dyn Fn(&str),
) {
    let earlier = file.symlink_metadata().is_ok();
    if let Err(cause) = store(file, pulls, updated_at) {
        let follows = if earlier {
            "the earlier file is kept"
        } else {
            "the next pass reads every page again"
        };
        say(&note(file, &cause.to_string(), follows));
    }
}

fn store(
    file: &Path,
    pulls: &[PullRequest],
    updated_at: DateTime<FixedOffset>,
) -> std::io::Result<()> {
    let document = Document {
        version: VERSION,
        updated_at,
        pulls: pulls
            .iter()
            .filter(|pr| pr.state != PrState::Open)
            .cloned()
            .collect(),
    };
    let text = serde_json::to_string(&document)?;
    // The cache directory, the host's and the owner's, outermost first.
    let dirs: Vec<&Path> = file.ancestors().skip(1).take(3).collect();
    for dir in dirs.into_iter().rev() {
        ensure_private_dir(dir)?;
    }
    write_atomic_with_mode(file, &text, Some(0o600))
}

#[cfg(test)]
mod tests;
