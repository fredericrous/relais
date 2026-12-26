//! The upgrade a Homebrew user makes (relais-modularise urban-timber): the
//! `relais` copy is the greenlift binary, so hooks run by the machine's old
//! settings reach it before `greenlift migrate`, and the one stop command
//! the caveats print must reach the old state directory.

use crate::common;

use std::io::Write;
use std::process::Stdio;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

fn run(home: &std::path::Path, args: &[&str], stop_in: Option<&std::path::Path>) -> (i32, String) {
    let mut command = common::greenlift(BIN);
    command.args(args).env("HOME", home);
    command.env_remove("CLAUDE_CONFIG_DIR");
    if let Some(dir) = stop_in {
        command.env("GREENLIFT_STATE_DIR", dir);
    }
    let output = command.output().expect("greenlift runs");
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status.code().unwrap_or(-1), text)
}

#[test]
fn a_hook_before_migrate_leaves_the_machine_migratable() {
    let _permit = common::WorldPermit::acquire(1);
    let scratch = greenlift_core::test_support::short_temp_dir("brew-upgrade");
    let home = scratch.join("home");
    let old_state = home.join(".local/state/relais");
    std::fs::create_dir_all(&old_state).expect("old state");
    std::fs::create_dir_all(home.join(".config/relais")).expect("old config");

    // An old `relais hook` entry fires on the new binary first.
    let mut child = common::greenlift(BIN)
        .arg("hook")
        .env("HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("hook spawns");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(br#"{"hook_event_name":"SessionStart","session_id":"s"}"#)
        .expect("payload");
    child.wait().expect("hook ends");
    assert!(
        !home.join(".local/state/greenlift").exists(),
        "a hook run before migrate must not create the greenlift directory"
    );

    // The refusal prints the stop command; run it as printed.
    let (code, text) = run(&home, &["migrate"], None);
    assert_eq!(code, 3, "{text}");
    assert!(
        text.contains(&format!(
            "GREENLIFT_STATE_DIR=\"{}\" greenlift orchestrator stop",
            old_state.display()
        )),
        "{text}"
    );
    let (code, text) = run(&home, &["orchestrator", "stop"], Some(&old_state));
    assert_eq!(code, 0, "{text}");
    assert!(
        !home.join(".local/state/greenlift").exists(),
        "the stop must land in the old directory, not create the new one"
    );

    let (code, text) = run(&home, &["migrate"], None);
    assert_eq!(code, 0, "{text}");
    assert!(home.join(".local/state/greenlift").is_dir());
}
