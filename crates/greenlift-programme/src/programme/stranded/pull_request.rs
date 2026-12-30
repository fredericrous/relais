//! A pull request as either forge lists it.

use serde::{Deserialize, Serialize};

/// Where a pull request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrState {
    Open,
    Merged,
    /// Closed unmerged.
    Closed,
}

/// One pull request as the forge lists it. Closed ones are stored as these
/// fields: a change bumps the version in `pulls_cache`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub state: PrState,
    pub head_branch: String,
    pub head_sha: String,
    /// The branch it merges into; `None` when the forge did not say.
    pub base_branch: Option<String>,
    pub draft: bool,
    /// `None` when the forge has not decided.
    pub conflicting: Option<bool>,
    pub url: String,
    pub body: String,
    /// Its head is in another repository (a fork).
    pub cross_repository: bool,
    /// `owner/name` of the head's repository; `None` when it is gone.
    pub head_repo: Option<String>,
}
