//! The host slots' settings and the one pool they make: shared by
//! `relais programme capacity` and `relais slots`, so neither imports the
//! other's internals.

use std::path::PathBuf;

use greenlift_policy::policy::MachineSettings;
use greenlift_programme::programme::capacity::Slots;
use greenlift_verify::verify::{host_plan, host_queue_for, HostQueue};

/// machine.toml's two slot settings, `[resources] host_slots` and
/// `shared_host_slots`, and `[drive] session_headroom`.
#[derive(Debug, Default)]
pub(crate) struct SlotSettings {
    host_slots: Option<u32>,
    shared_host_slots: Option<String>,
    session_headroom: Option<u32>,
}

/// Beats machine.toml's `[drive] session_headroom`.
const HEADROOM_ENV: &str = "RELAIS_DRIVE_SESSION_HEADROOM";
const DEFAULT_HEADROOM: u32 = 2;

impl SlotSettings {
    /// The ticket sessions allowed beyond the slot cap: `env` (the value of
    /// [`HEADROOM_ENV`], an empty one counting as unset), else machine.toml,
    /// else 2, with the warning for an `env` that is not a whole number.
    pub(crate) fn session_headroom(&self, env: Option<&str>) -> (u32, Option<String>) {
        let configured = self.session_headroom.unwrap_or(DEFAULT_HEADROOM);
        let env = env.map(str::trim).filter(|text| !text.is_empty());
        match env.map(|text| (text, text.parse::<u32>())) {
            None => (configured, None),
            Some((_, Ok(headroom))) => (headroom, None),
            Some((text, Err(_))) => (
                configured,
                Some(format!(
                    "relais: warning: {HEADROOM_ENV}={text:?} ignored: not a whole number; using {configured}"
                )),
            ),
        }
    }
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
                session_headroom: settings.drive.session_headroom,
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

/// A count the crate gives as `usize`, as the JSON's `u32`. A host never
/// holds 2^32 slots; the clamp only keeps the conversion total.
fn count(slot_count: usize) -> u32 {
    u32::try_from(slot_count).unwrap_or(u32::MAX)
}

/// The laptop's slots under `settings`, or why none can be read.
pub(crate) fn read_slots(settings: &SlotSettings) -> Result<Slots, NoSlots> {
    let (dir, sizing, machine) = resolve_host_pool(settings)?;
    // A busy admission lock is not an error: the crate then reads every
    // slot's record without probing, so `held_by_others` can only be high.
    greenharness_slots::status_in_on(&dir, sizing, machine)
        .map(|status| Slots {
            cap: status.cap,
            holder_sessions: status.holders.into_iter().map(|h| h.session).collect(),
            unknown: count(status.unknown),
            waiting: count(status.waiting),
            source: format!("greenharness-slots {}", dir.display()),
        })
        .map_err(|error| NoSlots::Unusable(format!("reading {}: {error}", dir.display())))
}

/// The session headroom the environment or `settings` give, with its warning.
pub(crate) fn session_headroom(settings: &SlotSettings) -> (u32, Option<String>) {
    let env = std::env::var_os(HEADROOM_ENV);
    settings.session_headroom(
        env.as_deref()
            .map(std::ffi::OsStr::to_string_lossy)
            .as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headroom_is_the_environment_else_machine_toml_else_two() {
        let unset = SlotSettings::default();
        let set = SlotSettings {
            session_headroom: Some(5),
            ..SlotSettings::default()
        };
        assert_eq!(unset.session_headroom(None), (2, None));
        assert_eq!(set.session_headroom(None), (5, None));
        assert_eq!(set.session_headroom(Some("0")), (0, None));
        let (headroom, warning) = set.session_headroom(Some("many"));
        assert_eq!(headroom, 5);
        let warning = warning.expect("a bad value warns");
        assert!(warning.contains("RELAIS_DRIVE_SESSION_HEADROOM=\"many\""));
        assert_eq!(unset.session_headroom(Some("-1")).0, 2);
        assert_eq!(set.session_headroom(Some(" ")), (5, None));
    }
}
