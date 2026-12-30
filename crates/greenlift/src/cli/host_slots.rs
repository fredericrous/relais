//! The host slots' settings and the one pool they make: shared by
//! `greenlift programme capacity` and `greenlift slots`, so neither imports the
//! other's internals.

use greenlift_programme::programme::claim::{self, HostLaunches};
use std::path::PathBuf;

use greenlift_policy::policy::MachineSettings;
use greenlift_programme::programme::launch::record;
use greenlift_verify::verify::{host_plan, host_queue_for, HostQueue};

/// machine.toml's slot settings, `[resources] host_slots`, cluster seats and
/// `shared_host_slots`, and `[drive] session_headroom`.
#[derive(Debug, Default)]
pub(crate) struct SlotSettings {
    host_slots: Option<u32>,
    shared_host_slots: Option<String>,
    session_headroom: Option<u32>,
    pub(crate) cluster_seats: Option<u32>,
    pub(crate) cluster_atespace: Option<String>,
}

/// Beats machine.toml's `[drive] session_headroom`.
const HEADROOM_ENV: &str = "GREENLIFT_DRIVE_SESSION_HEADROOM";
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
                    "greenlift: warning: {HEADROOM_ENV}={text:?} ignored: not a whole number; using {configured}"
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
                    "greenlift: warning: machine.toml: {error}; reading the default host slots and no cluster pool"
                )),
            )
        }
    };
    let unread = |cause: String| {
        let line = format!(
            "greenlift: warning: {}: {cause}; reading the default host slots and no cluster pool",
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
                cluster_seats: settings.resources.cluster_seats,
                cluster_atespace: settings.resources.cluster_atespace,
            },
            None,
        ),
        Err(error) => unread(error.to_string()),
    }
}

/// What the launch records say for the host's counts, and what a person must
/// know of records that could not be read, beside what did read.
pub(crate) fn host_launches(state_dir: &std::path::Path) -> (HostLaunches, Option<String>) {
    let launches = record::launches_dir(state_dir);
    match record::read_host_launches(&launches, claim::now_unix()) {
        Ok((host, skipped)) => {
            let lines: Vec<String> = skipped
                .iter()
                .map(|why| {
                    format!(
                        "greenlift: warning: launch record not read: {why}; its session is counted only if it holds a claim, so the count may miss a running session or include a cluster one; repair or remove the file"
                    )
                })
                .collect();
            (host, (!lines.is_empty()).then(|| lines.join("\n")))
        }
        Err(error) => (
            HostLaunches::default(),
            Some(format!(
                "greenlift: warning: reading the launch records: {error}; the host count may be wrong: it misses running sessions with no claim and includes claims held in cluster actors; check that {} is a readable directory",
                launches.display()
            )),
        ),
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

/// The slot cap under `settings`, or why there is no pool. It reads no slot,
/// so a viewer can ask often without holding the admission lock.
pub(crate) fn slot_cap(settings: &SlotSettings) -> Result<u32, NoSlots> {
    resolve_host_pool(settings).map(|(_, sizing, machine)| sizing.cap_for(machine.cores))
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
        assert!(warning.contains("GREENLIFT_DRIVE_SESSION_HEADROOM=\"many\""));
        assert_eq!(unset.session_headroom(Some("-1")).0, 2);
        assert_eq!(set.session_headroom(Some(" ")), (5, None));
    }
}
