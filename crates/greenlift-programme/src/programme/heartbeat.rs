//! The tick's heartbeat (`<state>/watch/last-tick`): written by the tick,
//! read by `greenlift doctor` to say that no tick has run lately.
//!
//! The file's mtime means "a tick pass started or finished". A hang, SIGTERM
//! or SIGKILL touches nothing, so a dead tick reads stale; a tick that fails
//! at once every minute still looks alive (this finds a dead tick, not a
//! failing one). A single pass longer than [`STALE_AFTER`] also reads stale
//! while it runs; `programme watch` touches the file when it acts, and so does
//! a hand-run one.

use std::path::Path;
use std::time::{Duration, SystemTime};

use super::watch::resume::last_tick_path;

/// A heartbeat older than this is stale: five of the tick's 60 s intervals.
pub const STALE_AFTER: Duration = Duration::from_secs(5 * 60);

/// The command that restarts the tick loop (a herdr pane: launchd children
/// cannot reach the LAN proxy).
pub const RESTART: &str = "~/.local/bin/greenlift-tick-loop";

/// What the heartbeat says at a given time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beat {
    /// Touched within [`STALE_AFTER`] (or in the future: clock skew).
    Fresh,
    /// Older than [`STALE_AFTER`].
    Stale { age: Duration },
    /// No heartbeat file.
    Missing,
}

/// Read the heartbeat under `watch_dir` against `now`.
pub fn beat(watch_dir: &Path, now: SystemTime) -> Beat {
    let Ok(modified) = std::fs::metadata(last_tick_path(watch_dir)).and_then(|m| m.modified())
    else {
        return Beat::Missing;
    };
    match now.duration_since(modified) {
        Ok(age) if age > STALE_AFTER => Beat::Stale { age },
        // Exactly at the bound, or an mtime in the future, is fresh.
        _ => Beat::Fresh,
    }
}

/// An age as `3h 30m`, `10m` or `45s`.
pub fn humanise(age: Duration) -> String {
    let secs = age.as_secs();
    match (secs / 3600, secs % 3600 / 60) {
        (0, 0) => format!("{secs}s"),
        (0, minutes) => format!("{minutes}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

/// Set the heartbeat's mtime to now, creating it and `watch/` when missing.
/// Best effort: a tick still acts when its marker cannot be written.
pub fn touch(watch_dir: &Path) {
    let path = last_tick_path(watch_dir);
    let _ = std::fs::create_dir_all(watch_dir); // a tick still acts when its marker cannot be written
    let _ = std::fs::File::options()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now())); // as above
}

/// Touches the heartbeat when dropped, unless the thread is unwinding from a
/// panic: a panicking tick must read stale.
pub struct Guard<'a> {
    watch_dir: &'a Path,
}

impl<'a> Guard<'a> {
    pub fn new(watch_dir: &'a Path) -> Self {
        Self { watch_dir }
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            touch(self.watch_dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("greenlift-beat-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
            std::fs::create_dir_all(&path).expect("scratch");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0); // best-effort cleanup
        }
    }

    fn aged(dir: &Path, secs: u64) -> SystemTime {
        touch(dir);
        let at = SystemTime::now() - Duration::from_secs(secs);
        std::fs::File::options()
            .append(true)
            .open(last_tick_path(dir))
            .unwrap()
            .set_modified(at)
            .unwrap();
        at
    }

    #[test]
    fn ten_minutes_old_is_stale_and_missing_is_missing() {
        let dir = Scratch::new("stale");
        assert_eq!(beat(dir.path(), SystemTime::now()), Beat::Missing);
        aged(dir.path(), 600);
        match beat(dir.path(), SystemTime::now()) {
            Beat::Stale { age } => assert!(age >= Duration::from_secs(600)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_bound_and_a_future_mtime_are_fresh() {
        let dir = Scratch::new("bound");
        aged(dir.path(), 0);
        let at = std::fs::metadata(last_tick_path(dir.path()))
            .and_then(|meta| meta.modified())
            .unwrap();
        assert_eq!(beat(dir.path(), at + STALE_AFTER), Beat::Fresh);
        assert_eq!(
            beat(dir.path(), at + STALE_AFTER + Duration::from_secs(1)),
            Beat::Stale {
                age: STALE_AFTER + Duration::from_secs(1)
            }
        );
        assert_eq!(beat(dir.path(), at - Duration::from_secs(90)), Beat::Fresh);
    }

    #[test]
    fn ages_read_humanly() {
        assert_eq!(humanise(Duration::from_secs(45)), "45s");
        assert_eq!(humanise(Duration::from_secs(600)), "10m");
        assert_eq!(humanise(Duration::from_secs(3 * 3600 + 30 * 60)), "3h 30m");
        assert_eq!(humanise(Duration::from_secs(7200)), "2h");
    }

    #[test]
    fn the_guard_touches_on_return_but_not_on_a_panic() {
        let dir = Scratch::new("guard");
        aged(dir.path(), 600);
        drop(Guard::new(dir.path()));
        assert_eq!(beat(dir.path(), SystemTime::now()), Beat::Fresh);

        aged(dir.path(), 600);
        let path = dir.path().to_path_buf();
        let outcome = std::panic::catch_unwind(|| {
            let _guard = Guard::new(&path);
            panic!("tick died");
        });
        assert!(outcome.is_err());
        assert!(matches!(
            beat(dir.path(), SystemTime::now()),
            Beat::Stale { .. }
        ));
    }
}
