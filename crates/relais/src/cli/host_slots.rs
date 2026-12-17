//! The host slots' settings and the one pool they make: shared by
//! `relais programme capacity` and `relais slots`, so neither imports the
//! other's internals.

use std::path::PathBuf;

use greenlift_policy::policy::MachineSettings;
use greenlift_verify::verify::{host_plan, host_queue_for, HostQueue};

/// machine.toml's two slot settings: `[resources] host_slots` and
/// `shared_host_slots`.
#[derive(Debug, Default)]
pub(crate) struct SlotSettings {
    host_slots: Option<u32>,
    shared_host_slots: Option<String>,
}

/// The slot settings, or, when machine.toml exists but cannot be read or
/// parsed, the line that says so beside the defaults. An absent file is
/// the defaults with nothing to say.
pub(crate) fn slot_settings() -> (SlotSettings, Option<String>) {
    let path = match greenlift_core::paths::machine_settings_path() {
        Ok(path) => path,
        Err(error) => {
            return (
                SlotSettings::default(),
                Some(format!(
                    "relais: warning: machine.toml: {error}; reading the default host slots"
                )),
            )
        }
    };
    let unread = |cause: String| {
        let line = format!(
            "relais: warning: {}: {cause}; reading the default host slots",
            path.display()
        );
        (SlotSettings::default(), Some(line))
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (SlotSettings::default(), None)
        }
        Err(error) => return unread(error.to_string()),
    };
    match MachineSettings::from_toml_str(&text) {
        Ok(settings) => (
            SlotSettings {
                host_slots: settings.resources.host_slots,
                shared_host_slots: settings.resources.shared_host_slots,
            },
            None,
        ),
        Err(error) => unread(error.to_string()),
    }
}

/// Why no laptop pool was read.
#[derive(Debug)]
pub(crate) enum NoSlots {
    /// A setting sized the host slots to 0: a person undoes it by sizing
    /// the host.
    SizingOff(String),
    /// Anything else: `shared_host_slots = "off"`, no flock, an unusable
    /// or unreadable directory.
    Unusable(String),
}

impl NoSlots {
    pub(crate) fn why(&self) -> &str {
        match self {
            Self::SizingOff(why) | Self::Unusable(why) => why,
        }
    }
}

/// The one pool the host slots make: its directory, sizing and machine, or
/// why none can be read.
pub(crate) fn resolve_host_pool(
    settings: &SlotSettings,
) -> Result<
    (
        PathBuf,
        greenharness_slots::Sizing,
        greenharness_slots::Machine,
    ),
    NoSlots,
> {
    let plan = host_plan(
        &greenharness_slots::host::from_host(greenharness_slots::detect_cores()),
        settings.host_slots,
    );
    match host_queue_for(&plan, settings.shared_host_slots.as_deref()) {
        HostQueue::SizingOff(why) => Err(NoSlots::SizingOff(why)),
        HostQueue::Unusable(why) => Err(NoSlots::Unusable(why)),
        HostQueue::On {
            dir,
            sizing,
            machine,
        } => Ok((dir, sizing, machine)),
    }
}
