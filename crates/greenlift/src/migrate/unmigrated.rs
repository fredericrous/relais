//! Whether relais state was not migrated: the one test `claim`'s refusal,
//! `tick`, `drive` and `doctor` share.

use std::path::PathBuf;

use greenlift_core::paths;

/// A real relais state directory standing beside the default greenlift one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmigrated {
    /// The default greenlift state directory, which is the one read.
    pub state: PathBuf,
    /// The relais directory whose claims are not seen.
    pub old: PathBuf,
}

/// Whether relais state was not migrated. None under `GREENLIFT_STATE_DIR`,
/// which `migrate` refuses. `tick` and `drive` refuse a pass while this holds.
pub fn unmigrated_state() -> Option<Unmigrated> {
    if paths::dir_override(paths::STATE_DIR_ENV).is_some() {
        return None;
    }
    let state = paths::default_state_dir().ok()?;
    let old = paths::relais_state_beside(&state)?;
    Some(Unmigrated { state, old })
}
