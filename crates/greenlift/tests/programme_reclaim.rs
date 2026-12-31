//! `greenlift programme reclaim` (t48), end to end on a disk with room.

use std::process::Command;

use greenlift_core::test_support::short_temp_dir;
#[cfg(unix)]
use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

fn reclaim(home: &std::path::Path, floor: &str, args: &[&str]) -> std::process::Output {
    Command::new(BIN)
        .args(["programme", "reclaim"])
        .args(args)
        .env("HOME", home)
        .env("GREENLIFT_PROGRAMME_ROOT", home)
        .env("GREENLIFT_DISK_FLOOR_GIB", floor)
        .output()
        .expect("greenlift runs")
}

// Reads free space through statvfs, which only unix has: off unix the probe
// answers "could not be read" and the command exits 1.
#[cfg(unix)]
#[test]
fn a_disk_above_the_target_has_nothing_to_do() {
    let home = short_temp_dir("reclaim-met");
    let out = reclaim(&home, "1", &["--dry-run"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("nothing to do"), "{text}");
    assert!(text.starts_with("reclaim (dry run)"), "{text}");
}

// Reads free space through statvfs, which only unix has: off unix the probe
// answers "could not be read" and the command exits 1.
#[cfg(unix)]
#[test]
fn json_carries_the_stable_fields() {
    let home = short_temp_dir("reclaim-json");
    let out = reclaim(&home, "1", &["--dry-run", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
    assert_eq!(report["reached_target"], true);
    assert_eq!(report["removed"], 0);
    assert!(report["steps"].as_array().expect("steps").is_empty());
}

#[test]
fn a_bad_floor_is_a_usage_error() {
    let home = short_temp_dir("reclaim-bad");
    let out = reclaim(&home, "ten", &["--dry-run"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("GREENLIFT_DISK_FLOOR_GIB"));
}

#[cfg(unix)]
#[test]
fn a_held_lock_exits_1_with_stderr_closed_as_with_it_open() {
    let home = short_temp_dir("reclaim-held");
    let dir = home.join("state/orchestrator");
    std::fs::create_dir_all(&dir).expect("state");
    let _held = greenlift_core::procs::LockFile::try_acquire_private(&dir.join("reclaim.lock"))
        .expect("lock")
        .expect("free");
    let command = || {
        let mut command = Command::new(BIN);
        command
            .args(["programme", "reclaim"])
            .env("HOME", &*home)
            .env("GREENLIFT_STATE_DIR", home.join("state"))
            .env("GREENLIFT_PROGRAMME_ROOT", &*home)
            .env("GREENLIFT_DISK_FLOOR_GIB", "1");
        command
    };
    let open = command().output().expect("greenlift runs");
    assert_eq!(open.status.code(), Some(1), "{open:?}");
    assert!(
        String::from_utf8_lossy(&open.stderr).contains("reclaim.lock held"),
        "{open:?}"
    );
    let (reader, writer) = std::io::pipe().expect("pipe");
    drop(reader);
    let closed = command().stderr(writer).output().expect("greenlift runs");
    assert_eq!(closed.status.code(), Some(1), "{closed:?}");
}
