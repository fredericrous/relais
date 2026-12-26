//! `greenlift find-session` through the real binary (fleet-orchestrator t54): a
//! session named in Claude Code's registry is found by that name once its
//! registry file is gone and its last state line reads `ended`.
#![cfg(unix)]

use std::path::Path;
use std::process::{Command, Output, Stdio};

use greenlift_core::test_support::temp_dir;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");
const SESSION: &str = "f006b0e9-1111-4222-8333-444444444444";

fn greenlift(root: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .env("HOME", root.join("home"))
        .env("GREENLIFT_CONFIG_DIR", root.join("config"))
        .env("GREENLIFT_STATE_DIR", root.join("state"))
        .env("CLAUDE_CONFIG_DIR", root.join("claude"))
        .stdin(Stdio::null())
        .output()
        .expect("greenlift runs")
}

fn session_state(root: &Path, state: &str) {
    let out = greenlift(
        root,
        &[
            "native",
            "session-state",
            "--session",
            SESSION,
            "--state",
            state,
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn an_ended_session_is_found_by_the_name_its_registry_file_gave() {
    let root = temp_dir("find-session");
    for sub in ["home", "config", "state", "claude/sessions"] {
        std::fs::create_dir_all(root.join(sub)).expect("scratch dir");
    }
    let registry = root
        .join("claude/sessions")
        .join(format!("{}.json", std::process::id()));
    std::fs::write(
        &registry,
        format!(
            r#"{{"pid":{},"sessionId":"{SESSION}","cwd":"/w","entrypoint":"cli","peerProtocol":1,"name":"follow-ups/held","nameSince":1797506177611}}"#,
            std::process::id()
        ),
    )
    .expect("registry file");
    session_state(&root, "working");
    let found = greenlift(&root, &["find-session", "follow-ups/held"]);
    assert!(found.status.success());
    assert_eq!(
        String::from_utf8_lossy(&found.stdout),
        format!("follow-ups/held\t{SESSION}\tworking\t\n")
    );

    // The session exits: its registry file goes, then the hook writes `ended`.
    std::fs::remove_file(&registry).expect("registry file removed");
    session_state(&root, "ended");
    let found = greenlift(&root, &["find-session", "follow-ups/held"]);
    assert!(found.status.success());
    let text = String::from_utf8_lossy(&found.stdout).into_owned();
    let fields: Vec<&str> = text.trim_end_matches('\n').split('\t').collect();
    assert_eq!(
        &fields[..3],
        ["follow-ups/held", SESSION, "ended"],
        "{text}"
    );
    assert!(
        fields[3].ends_with('Z') && fields[3].contains('T'),
        "{text}"
    );

    let json = greenlift(&root, &["find-session", "--json", "follow-ups/held"]);
    let object: serde_json::Value =
        serde_json::from_slice(&json.stdout).expect("one JSON object per line");
    assert_eq!(object["id"], SESSION);
    assert_eq!(object["state"], "ended");
    assert_eq!(object["ended_at"], fields[3]);

    let miss = greenlift(&root, &["find-session", "nope"]);
    assert_eq!(miss.status.code(), Some(10));
    assert!(miss.stdout.is_empty());
    assert!(String::from_utf8_lossy(&miss.stderr).contains("no session named \"nope\""));
}
