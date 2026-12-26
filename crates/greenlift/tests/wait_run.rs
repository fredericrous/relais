//! `greenlift wait run`: the exits and the last line through the real binary,
//! on a scratch state directory with no runs in it (ADR-0114).
#![cfg(unix)]

use std::process::{Command, Output};

use greenlift_core::test_support::short_temp_dir;
use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

fn wait_run(tag: &str, args: &[&str]) -> Output {
    let scratch = short_temp_dir(&format!("wait-{tag}"));
    let state = scratch.to_path_buf().join("state");
    std::fs::create_dir_all(&state).expect("state dir");
    Command::new(BIN)
        .args(["wait", "run"])
        .args(args)
        .env("GREENLIFT_STATE_DIR", &state)
        .env("HOME", scratch.to_path_buf())
        .output()
        .expect("greenlift runs")
}

#[test]
fn an_unknown_run_exits_3_and_prints_no_rerun_line() {
    let out = wait_run("unknown", &["nosuchrun", "--wait", "0"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("unknown run nosuchrun"), "{err}");
    assert!(!err.contains("rerun:"), "{err}");
}

#[test]
fn a_cap_above_570_is_a_usage_error() {
    let out = wait_run("cap", &["r1", "--wait", "571"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
}

#[test]
fn json_prints_one_object_for_an_unknown_run() {
    let out = wait_run("json", &["nosuchrun", "--wait", "0", "--json"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let object: Value = serde_json::from_slice(&out.stdout).expect("one JSON object");
    assert_eq!(object["verb"], "greenlift wait run");
    assert_eq!(object["target"], "nosuchrun");
    assert_eq!(object["state"], "unknown");
    assert_eq!(object["exit"], 3);
    assert_eq!(object["cap_s"], 0);
    assert!(object.get("rerun").is_none());
}
