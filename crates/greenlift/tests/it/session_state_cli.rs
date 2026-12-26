//! `greenlift native session-state` as the plugin calls it (t26): the real
//! binary, the plugin's exact argv, a scratch state directory and a fake
//! Claude Code registry.
#![cfg(unix)]

use std::path::PathBuf;
use std::process::Output;

use greenlift_core::test_support::{temp_dir, TempDir};

use crate::common;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");
const SESSION: &str = "8bb6764f-151b-4253-babc-3bdc164677a0";

struct World {
    root: TempDir,
}

impl World {
    fn new() -> Self {
        let root = temp_dir("session-state-cli");
        for sub in ["state", "claude/sessions"] {
            std::fs::create_dir_all(root.join(sub)).expect("scratch dir");
        }
        Self { root }
    }

    /// A registry file naming `SESSION` with this test process as its pid.
    fn register_session(&self) {
        self.register_session_as("cli");
    }

    fn register_session_as(&self, entrypoint: &str) {
        std::fs::write(
            self.root.join("claude/sessions/1.json"),
            format!(
                r#"{{"pid":{},"sessionId":"{SESSION}","cwd":"/registry-cwd","entrypoint":"{entrypoint}","peerProtocol":1}}"#,
                std::process::id()
            ),
        )
        .expect("registry file");
    }

    fn last_line(&self) -> serde_json::Value {
        let text = std::fs::read_to_string(self.state_file()).expect("a line");
        serde_json::from_str(text.lines().last().expect("one line")).expect("one JSON line")
    }

    fn state_file(&self) -> PathBuf {
        self.root
            .join("state/sessions")
            .join(format!("{SESSION}.state"))
    }

    /// The argv the plugin builds (claude-plugin/hooks/session-state.ts).
    fn call(&self, session: &str, state: &str, extra: &[&str]) -> Output {
        common::greenlift(BIN)
            .args(["native", "session-state", "--session", session])
            .args(["--state", state])
            .args(extra)
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_CONFIG_DIR", self.root.join("config"))
            .env("CLAUDE_CONFIG_DIR", self.root.join("claude"))
            .env("HOME", &*self.root)
            .output()
            .expect("greenlift runs")
    }
}

#[test]
fn a_session_id_that_is_not_a_uuid_or_an_unknown_state_exits_2() {
    let world = World::new();
    world.register_session();
    assert_eq!(world.call("../x", "idle", &[]).status.code(), Some(2));
    assert_eq!(world.call(SESSION, "napping", &[]).status.code(), Some(2));
    assert!(!world.state_file().exists());
}

#[test]
fn a_kind_without_state_waiting_exits_2() {
    let world = World::new();
    world.register_session();
    let output = world.call(SESSION, "working", &["--kind", "permission_prompt"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!world.state_file().exists());
}

#[test]
fn a_session_the_registry_does_not_name_exits_1_unless_it_ended() {
    let world = World::new();
    let output = world.call(SESSION, "working", &["--cwd", "/w"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(!world.state_file().exists());

    let output = world.call(SESSION, "ended", &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = std::fs::read_to_string(world.state_file()).expect("a line");
    let line: serde_json::Value = serde_json::from_str(text.trim()).expect("one JSON line");
    assert_eq!(line["state"], "ended");
    assert!(line["pid"].is_null());
}

#[test]
fn the_plugins_argv_writes_one_parsable_line_naming_the_registered_session() {
    let world = World::new();
    world.register_session();
    let output = world.call(
        SESSION,
        "waiting",
        &["--kind", "permission_prompt", "--cwd", "/w"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    let text = std::fs::read_to_string(world.state_file()).expect("a line");
    let line: serde_json::Value = serde_json::from_str(text.trim()).expect("one JSON line");
    assert_eq!(line["state"], "waiting");
    assert_eq!(line["kind"], "permission_prompt");
    assert_eq!(line["pid"], std::process::id());
    assert_eq!(line["cwd"], "/w", "the hook's cwd wins over the registry's");
    assert_eq!(line["entrypoint"], "cli");
    assert!(line["tty"].is_null(), "a `cli` session spends no probe");
}

/// What `ps -o tty=` says of this test process, read independently of the
/// code under test.
fn ps_says_tty() -> bool {
    let out = std::process::Command::new("ps")
        .args(["-o", "tty=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps runs");
    let tty = String::from_utf8_lossy(&out.stdout).trim().to_string();
    !(tty.is_empty() || matches!(tty.as_str(), "?" | "??" | "-"))
}

#[test]
fn an_sdk_cli_session_records_whether_its_process_has_a_terminal() {
    let world = World::new();
    world.register_session_as("sdk-cli");
    let output = world.call(SESSION, "working", &["--cwd", "/w"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    let line = world.last_line();
    assert_eq!(line["entrypoint"], "sdk-cli");
    assert_eq!(line["tty"], ps_says_tty(), "{line}");
}
