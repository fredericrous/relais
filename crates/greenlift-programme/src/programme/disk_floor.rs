//! The disk floor (t42): below a free-space floor the tick starts nothing,
//! pages once per episode and sweeps worktrees.
//!
//! Free space is the least `f_bavail` over the volumes of the state directory
//! and the map's repository, read through a [`DiskProbe`] so tests stub it.
//! An unmeasurable disk reads as not low.

use std::path::{Path, PathBuf};

use greenlift_core::disk::{volumes, DiskProbe};

use super::say::say;

const GIB: u64 = 1024 * 1024 * 1024;

/// Free space below which nothing starts, when the environment sets none.
pub const DEFAULT_FLOOR_GIB: u64 = 15;
/// The environment name of the floor, a positive integer of GiB.
pub const FLOOR_ENV: &str = "GREENLIFT_DISK_FLOOR_GIB";
/// An episode ends only once free space is this far above the floor, so a
/// disk hovering at the floor does not page every tick.
pub const CLEAR_MARGIN: u64 = GIB;

/// A bad `GREENLIFT_DISK_FLOOR_GIB`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadFloor(pub String);

impl std::fmt::Display for BadFloor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{FLOOR_ENV} must be a positive integer (GiB), got \"{}\"",
            self.0
        )
    }
}

impl std::error::Error for BadFloor {}

/// The floor in bytes: the environment's, else 15 GiB.
pub fn floor_bytes(env: &dyn Fn(&str) -> Option<String>) -> Result<u64, BadFloor> {
    match env(FLOOR_ENV) {
        None => Ok(DEFAULT_FLOOR_GIB * GIB),
        Some(text) => match text.trim().parse::<u64>() {
            Ok(gib) if gib > 0 => gib.checked_mul(GIB).ok_or(BadFloor(text)),
            _ => Err(BadFloor(text)),
        },
    }
}

/// The floor, with a bad value reported on stderr and the default used:
/// the tick must keep guarding the disk whatever the environment says.
pub fn floor_or_default() -> u64 {
    floor_bytes(&|name| std::env::var(name).ok()).unwrap_or_else(|error| {
        say(format_args!(
            "greenlift: {error}; using {DEFAULT_FLOOR_GIB} GiB"
        ));
        DEFAULT_FLOOR_GIB * GIB
    })
}

/// The tightest volume, when it is under the floor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Low {
    pub mount: String,
    pub free: u64,
    pub floor: u64,
}

impl Low {
    /// The line a pass prints.
    pub fn line(&self) -> String {
        format!(
            "disk low: {} free under the {} floor on {}; starting nothing; see 'greenlift programme reap --all --dry-run'",
            human(self.free),
            human(self.floor),
            self.mount
        )
    }
}

/// `1.8 GiB`.
pub fn human(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / GIB as f64)
}

/// The least free space among the volumes of `paths`: mount and bytes.
pub fn tightest(probe: &dyn DiskProbe, paths: &[PathBuf]) -> Option<(String, u64)> {
    volumes(probe, paths)
        .into_iter()
        .min_by_key(|volume| volume.available)
        .map(|volume| (volume.mount, volume.available))
}

/// Some when the tightest volume has less than `floor` free.
pub fn check(probe: &dyn DiskProbe, paths: &[PathBuf], floor: u64) -> Option<Low> {
    let (mount, free) = tightest(probe, paths)?;
    (free < floor).then_some(Low { mount, free, floor })
}

/// The file that marks an open episode.
pub fn episode_path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("disk-low.json")
}

/// What the tick does about the page this time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Episode {
    /// Low with no episode open: open it and page.
    Open,
    /// Free space is back above floor plus margin with an episode open.
    Close,
    /// Nothing to do.
    Keep,
}

/// Pure: whether the tick opens, closes or keeps an episode.
pub fn episode(free: Option<u64>, floor: u64, open: bool) -> Episode {
    match free {
        Some(free) if free < floor && !open => Episode::Open,
        Some(free) if open && free >= floor.saturating_add(CLEAR_MARGIN) => Episode::Close,
        _ => Episode::Keep,
    }
}

/// The tick's part: page once when an episode opens, clear the file when it
/// ends. Returns the low state of this reading. `Effects::DryRun` writes nothing.
pub fn tick(
    state_dir: &Path,
    probe: &dyn DiskProbe,
    paths: &[PathBuf],
    floor: u64,
    effects: super::Effects,
) -> Option<Low> {
    let reading = tightest(probe, paths);
    let free = reading.as_ref().map(|(_, free)| *free);
    let low = check(probe, paths, floor);
    if effects == super::Effects::DryRun {
        return low;
    }
    let file = episode_path(state_dir);
    match episode(free, floor, file.exists()) {
        Episode::Open => {
            if let Some(low) = &low {
                let at = super::orchestrator::now_rfc3339();
                let body = serde_json::json!({
                    "at": at,
                    "mount": low.mount,
                    "free_bytes": low.free,
                    "floor_bytes": low.floor,
                });
                // The event first; the file is written only once the page
                // line is out, so a failed append is retried next tick.
                let line = serde_json::json!({
                    "at": at,
                    "kind": "disk_low",
                    "mount": low.mount,
                    "free_bytes": low.free,
                    "floor_bytes": low.floor,
                });
                match super::orchestrator::append_json(state_dir, &line) {
                    Ok(()) => {
                        if let Err(error) = greenlift_core::fsutil::write_atomic_with_mode(
                            &file,
                            &body.to_string(),
                            Some(0o600),
                        ) {
                            say(format_args!(
                                "greenlift: could not write {}: {error}",
                                file.display()
                            ));
                        }
                    }
                    Err(error) => say(format_args!(
                        "greenlift: could not append disk_low: {error}"
                    )),
                }
            }
        }
        Episode::Close => {
            if let Err(error) = std::fs::remove_file(&file) {
                say(format_args!(
                    "greenlift: could not remove {}: {error}",
                    file.display()
                ));
            }
        }
        Episode::Keep => {}
    }
    low
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::Effects;
    use greenlift_core::disk::Volume;

    #[derive(Debug)]
    struct Stub(std::sync::atomic::AtomicU64);

    impl Stub {
        fn new(free: u64) -> Self {
            Self(std::sync::atomic::AtomicU64::new(free))
        }
        fn set(&self, free: u64) {
            self.0.store(free, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl DiskProbe for Stub {
        fn volume_of(&self, _path: &Path) -> Option<Volume> {
            Some(Volume {
                id: 1,
                mount: "/".into(),
                available: self.0.load(std::sync::atomic::Ordering::SeqCst),
            })
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("greenlift-floor-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
        std::fs::create_dir_all(&path).expect("scratch");
        path
    }

    #[test]
    fn the_floor_defaults_and_refuses_a_bad_value() {
        assert_eq!(floor_bytes(&|_| None), Ok(15 * GIB));
        assert_eq!(floor_bytes(&|_| Some("5".into())), Ok(5 * GIB));
        for bad in ["0", "-1", "ten", "", "1.5"] {
            let error = floor_bytes(&|_| Some(bad.into())).expect_err(bad);
            assert_eq!(
                error.to_string(),
                format!("GREENLIFT_DISK_FLOOR_GIB must be a positive integer (GiB), got \"{bad}\"")
            );
        }
    }

    #[test]
    fn a_volume_under_the_floor_is_low_and_one_above_is_not() {
        let paths = vec![PathBuf::from("/x")];
        let low = check(&Stub::new(10 * GIB), &paths, 20 * GIB).expect("low");
        assert!(low
            .line()
            .starts_with("disk low: 10.0 GiB free under the 20.0 GiB floor on /;"));
        assert_eq!(check(&Stub::new(30 * GIB), &paths, 20 * GIB), None);
    }

    #[test]
    fn the_episode_pages_once_and_clears_with_a_margin() {
        let floor = 20 * GIB;
        assert_eq!(episode(Some(10 * GIB), floor, false), Episode::Open);
        assert_eq!(episode(Some(10 * GIB), floor, true), Episode::Keep);
        assert_eq!(episode(Some(floor + GIB / 2), floor, true), Episode::Keep);
        assert_eq!(episode(Some(floor + GIB), floor, true), Episode::Close);
        assert_eq!(episode(None, floor, true), Episode::Keep);
    }

    #[test]
    fn two_ticks_under_the_floor_append_one_event_and_a_new_episode_pages_again() {
        let state = scratch("episode");
        let probe = Stub::new(5 * GIB);
        let paths = vec![state.clone()];
        let floor = 20 * GIB;
        assert!(tick(&state, &probe, &paths, floor, Effects::Write).is_some());
        assert!(tick(&state, &probe, &paths, floor, Effects::Write).is_some());
        let events = || {
            std::fs::read_to_string(super::super::orchestrator::events_path(&state))
                .unwrap_or_default()
                .lines()
                .filter(|line| line.contains("\"disk_low\""))
                .count()
        };
        assert_eq!(events(), 1);
        probe.set(30 * GIB);
        assert!(tick(&state, &probe, &paths, floor, Effects::Write).is_none());
        assert!(!episode_path(&state).exists());
        probe.set(5 * GIB);
        tick(&state, &probe, &paths, floor, Effects::Write);
        assert_eq!(events(), 2);
    }

    #[test]
    fn a_dry_run_writes_nothing() {
        let state = scratch("dry");
        let probe = Stub::new(5 * GIB);
        assert!(tick(
            &state,
            &probe,
            std::slice::from_ref(&state),
            20 * GIB,
            Effects::DryRun
        )
        .is_some());
        assert!(!episode_path(&state).exists());
    }
}
