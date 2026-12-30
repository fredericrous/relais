//! The `tick` finding: no tick has run lately while a drive expects one.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use greenlift_core::paths;
use greenlift_programme::programme::heartbeat::{self, Beat};
use greenlift_programme::programme::orchestrator::Stop;

use super::{Finding, Level};

fn finding(level: Level, detail: impl Into<String>) -> Finding {
    Finding {
        component: "tick",
        level,
        detail: detail.into(),
    }
}

/// Whether a map is being driven, as `programme drive --all` would find it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Driving {
    Yes,
    No,
    /// The maps could not be read, with the reason.
    Unknown(String),
}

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

/// Judge the heartbeat under `watch_dir`. `stop` is the orchestrator stop in
/// force; `driving` is asked only once the heartbeat is stale or missing and
/// no stop holds, since it reads every repository's maps. Under `unmigrated`
/// the tick refuses every pass, so a restart is not the advice.
pub fn tick_finding(
    watch_dir: Option<&Path>,
    now: SystemTime,
    stop: Option<&Stop>,
    driving: &dyn Fn() -> Driving,
    unmigrated: Option<&Unmigrated>,
) -> Finding {
    let Some(watch_dir) = watch_dir else {
        return finding(Level::Ok, "state directory unresolved; heartbeat not read");
    };
    let what = match heartbeat::beat(watch_dir, now) {
        Beat::Fresh => return finding(Level::Ok, "ran lately"),
        Beat::Stale { age } => format!(
            "stale: no tick for {}; the drive is stalled",
            heartbeat::humanise(age)
        ),
        Beat::Missing => "tick never ran; the drive is stalled".to_string(),
    };
    if stop.is_some() {
        return finding(
            Level::Ok,
            "stopped by `greenlift orchestrator stop`; none expected",
        );
    }
    match driving() {
        Driving::No => finding(Level::Ok, "no map is driving; none expected"),
        Driving::Unknown(why) => finding(
            Level::Warn,
            format!("could not tell whether a map is driving: {why}"),
        ),
        Driving::Yes if unmigrated.is_some() => finding(
            Level::Warn,
            "the tick refuses unmigrated relais state; nothing runs\n\
             next: greenlift migrate --dry-run",
        ),
        Driving::Yes => finding(
            Level::Warn,
            format!("{what}\nrestart: {}", heartbeat::RESTART),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_programme::programme::orchestrator::Source;
    use std::time::Duration;

    fn dir(name: &str, age: Option<u64>) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "greenlift-doctor-tick-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
        std::fs::create_dir_all(&path).expect("scratch");
        if let Some(age) = age {
            heartbeat::touch(&path);
            std::fs::File::options()
                .append(true)
                .open(path.join("last-tick"))
                .and_then(|file| file.set_modified(SystemTime::now() - Duration::from_secs(age)))
                .expect("age the heartbeat");
        }
        path
    }

    fn stop() -> Stop {
        Stop {
            source: Source::Person,
            reason: "test".into(),
            at: "2026-12-17T10:00:00Z".into(),
            day: "2026-12-17".into(),
            spend_micros: None,
            ceiling_micros: None,
            shared: false,
        }
    }

    #[test]
    fn a_stale_heartbeat_with_a_driving_map_warns_and_names_the_restart() {
        let path = dir("stale", Some(600));
        let found = tick_finding(Some(&path), SystemTime::now(), None, &|| Driving::Yes, None);
        assert_eq!(found.level, Level::Warn);
        assert!(
            found.detail.starts_with("stale: no tick for 10m"),
            "{}",
            found.detail
        );
        assert!(found
            .detail
            .ends_with(&format!("restart: {}", heartbeat::RESTART)));
        for line in found.detail.lines() {
            assert!(line.chars().count() <= 62, "{line}");
        }
    }

    #[test]
    fn nothing_is_expected_under_a_stop_without_a_map_or_when_fresh() {
        let stale = dir("quiet", Some(600));
        let stopped = tick_finding(
            Some(&stale),
            SystemTime::now(),
            Some(&stop()),
            &|| Driving::Yes,
            None,
        );
        assert_eq!(stopped.level, Level::Ok);
        assert!(stopped.detail.contains("orchestrator stop"));
        let idle = tick_finding(Some(&stale), SystemTime::now(), None, &|| Driving::No, None);
        assert_eq!(idle.level, Level::Ok);
        let fresh = dir("fresh", Some(10));
        let asked = std::cell::Cell::new(false);
        let found = tick_finding(
            Some(&fresh),
            SystemTime::now(),
            None,
            &|| {
                asked.set(true);
                Driving::Yes
            },
            None,
        );
        assert_eq!(found.level, Level::Ok);
        assert!(!asked.get(), "a fresh heartbeat reads no maps");
    }

    #[test]
    fn a_missing_heartbeat_warns_only_while_a_map_is_driving() {
        let path = dir("missing", None);
        let warned = tick_finding(Some(&path), SystemTime::now(), None, &|| Driving::Yes, None);
        assert_eq!(warned.level, Level::Warn);
        assert!(warned.detail.starts_with("tick never ran"));
        let quiet = tick_finding(Some(&path), SystemTime::now(), None, &|| Driving::No, None);
        assert_eq!(quiet.level, Level::Ok);
    }

    #[test]
    fn an_unreadable_map_set_warns_rather_than_reading_as_idle() {
        let path = dir("unknown", Some(600));
        let found = tick_finding(
            Some(&path),
            SystemTime::now(),
            None,
            &|| Driving::Unknown("no root".into()),
            None,
        );
        assert_eq!(found.level, Level::Warn);
        assert!(found.detail.contains("could not tell"), "{}", found.detail);
    }

    #[test]
    fn unmigrated_state_replaces_the_restart_while_a_map_is_driving() {
        let path = dir("unmigrated", Some(600));
        let unmigrated = Unmigrated {
            state: "/h/.local/state/greenlift".into(),
            old: "/h/.local/state/relais".into(),
        };
        let found = tick_finding(
            Some(&path),
            SystemTime::now(),
            None,
            &|| Driving::Yes,
            Some(&unmigrated),
        );
        assert_eq!(found.level, Level::Warn);
        assert!(
            found.detail.contains("refuses unmigrated relais state"),
            "{}",
            found.detail
        );
        assert!(found.detail.ends_with("next: greenlift migrate --dry-run"));
        assert!(!found.detail.contains("restart"), "{}", found.detail);
        for line in found.detail.lines() {
            assert!(line.chars().count() <= 62, "{line}");
        }
        let idle = tick_finding(
            Some(&path),
            SystemTime::now(),
            None,
            &|| Driving::No,
            Some(&unmigrated),
        );
        assert_eq!(idle.level, Level::Ok);
    }
}
