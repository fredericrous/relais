//! The event model runs alive on the host against their cap: shared by the
//! drive and `greenlift slots`, so both count the same runs and neither imports
//! the other's internals.

use std::path::Path;

use greenlift_programme::programme::drive::{live_event_runs, Entry, LiveRuns};

use super::host_slots::{session_headroom, slot_settings, NoSlots, SlotSettings};

/// Whether an event run's process lives.
pub(crate) fn alive(entry: &Entry) -> bool {
    entry
        .pid
        .is_some_and(|pid| greenlift_core::procs::same_process(pid, entry.process_start.as_deref()))
}

/// The host's cap on event runs and the runs alive against it, with what
/// could not be read left to the caller to say.
pub(crate) struct EventRunsNow {
    /// The slot cap plus the session headroom, or why no pool gives one.
    pub(crate) cap: Result<u32, NoSlots>,
    pub(crate) live: LiveRuns,
    pub(crate) settings_warning: Option<String>,
    pub(crate) headroom_warning: Option<String>,
}

/// Reads the count the drive's cap on event runs uses, over the slot cap
/// `slot_cap` gives. It prints nothing: the live viewer calls it behind its
/// full screen.
pub(crate) fn read_event_runs(
    state_dir: &Path,
    slot_cap: impl FnOnce(&SlotSettings) -> Result<u32, NoSlots>,
) -> EventRunsNow {
    let (settings, settings_warning) = slot_settings();
    let (headroom, headroom_warning) = session_headroom(&settings);
    let now = chrono::Utc::now().timestamp();
    EventRunsNow {
        cap: slot_cap(&settings).map(|cap| cap.saturating_add(headroom)),
        live: live_event_runs(state_dir, now, &alive),
        settings_warning,
        headroom_warning,
    }
}

/// A warning for each store, or the directory of stores, that could not be
/// read.
pub(crate) fn uncounted_warnings(live: &LiveRuns) -> Vec<String> {
    let unlisted = live.unlisted.iter().map(|(path, error)| {
        format!(
            "greenlift: warning: listing {}: {error}; the event runs are not all counted; \
             check that it is a readable directory",
            path.display()
        )
    });
    let unreadable = live.unreadable.iter().map(|(path, error)| {
        format!(
            "greenlift: warning: {}: {error}; its event runs are not counted; \
             check that it is readable and holds valid JSON",
            path.display()
        )
    });
    unlisted.chain(unreadable).collect()
}
