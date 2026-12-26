//! `greenlift install --claude`, `uninstall --claude` and `doctor` against
//! the greenlift Claude Code plugin, through the real binary: a fake `claude`
//! on PATH that records its argv and answers `plugin list --json` from a
//! fixture, a temp HOME, and a temp state directory. Nothing here touches
//! the real `~/.claude`, and the real Claude Code is never run.
//!
//! Unix only: the fake `claude` is a `sh` script.
#![cfg(unix)]

use crate::common;
use crate::fake_bin;

use std::path::{Path, PathBuf};
use std::process::Output;

use greenlift_core::ids::sha256_hex;
use greenlift_core::test_support::short_temp_dir;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Records every call, answers `plugin list --json` with `list.json`, and
/// fails the one call whose arguments are the first line of `fail`,
/// printing the rest of that file on stderr.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
echo "$*" >> "$FAKE_CLAUDE_DIR/argv.log"
if [ "$1 $2 $3" = "plugin list --json" ]; then
    cat "$FAKE_CLAUDE_DIR/list.json"
    exit 0
fi
if [ -f "$FAKE_CLAUDE_DIR/fail" ] && [ "$*" = "$(head -n 1 "$FAKE_CLAUDE_DIR/fail")" ]; then
    tail -n +2 "$FAKE_CLAUDE_DIR/fail" >&2
    exit 1
fi
exit 0
"#;

struct World {
    _scratch: greenlift_core::test_support::TempDir,
    root: PathBuf,
    /// The fake's directory: its `claude`, `argv.log`, `list.json`, `fail`.
    fake: PathBuf,
    project: PathBuf,
    state: PathBuf,
    /// Released only after the scratch directory is gone, so the cap bounds
    /// live worlds, not finished ones.
    _permit: std::sync::Arc<common::WorldPermit>,
}

impl World {
    fn new(tag: &str) -> Self {
        Self::with_permit(tag, std::sync::Arc::new(common::WorldPermit::acquire(1)))
    }

    /// Builds a world under a permit the caller already holds, so a test
    /// with several worlds takes one `acquire(n)` for all of them.
    fn with_permit(tag: &str, permit: std::sync::Arc<common::WorldPermit>) -> Self {
        let scratch = short_temp_dir(&format!("pi-{tag}"));
        let root = scratch.to_path_buf();
        let fake = root.join("fake");
        let project = root.join("project");
        let state = root.join("state");
        for dir in [&fake, &project, &state, &root.join("cfg")] {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        let claude = fake.join("claude");
        fake_bin::install_script(&claude, FAKE_CLAUDE);
        let world = Self {
            _permit: permit,
            _scratch: scratch,
            root,
            fake,
            project,
            state,
        };
        world.list("[]");
        world
    }

    /// What `claude plugin list --json` answers.
    fn list(&self, json: &str) {
        std::fs::write(self.fake.join("list.json"), json).expect("list.json");
    }

    fn list_with(&self, version: &str, enabled: bool) {
        self.list(&format!(
            r#"[{{"id": "greenlift@greenlift-local", "version": "{version}", "scope": "user",
                 "enabled": {enabled}, "installPath": "/cache", "readFromFolder": true}}]"#
        ));
    }

    /// Make the call `args` fail with `stderr`.
    fn fail(&self, args: &str, stderr: &str) {
        std::fs::write(self.fake.join("fail"), format!("{args}\n{stderr}\n")).expect("fail");
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.fake.join("argv.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn marketplace(&self) -> PathBuf {
        self.state.join("claude-marketplace")
    }

    fn greenlift(&self, args: &[&str]) -> Output {
        common::greenlift(BIN)
            .args(args)
            .current_dir(&self.project)
            .env_remove("GREENLIFT_CLAUDE_BIN")
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.fake.to_string_lossy()),
            )
            .env("FAKE_CLAUDE_DIR", &self.fake)
            .env("GREENLIFT_STATE_DIR", &self.state)
            .env("GREENLIFT_CONFIG_DIR", self.root.join("cfg"))
            .env("HOME", &self.root)
            .env("USERPROFILE", &self.root)
            .output()
            .expect("greenlift runs")
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

#[test]
fn a_first_install_writes_the_marketplace_then_adds_it_and_installs_the_plugin() {
    let world = World::new("first");
    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let marketplace = world.marketplace();
    assert_eq!(
        world.calls(),
        vec![
            "plugin list --json".to_string(),
            format!("plugin marketplace add {}", marketplace.display()),
            "plugin install greenlift@greenlift-local".to_string(),
        ]
    );
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(marketplace.join(".claude-plugin/marketplace.json"))
            .expect("marketplace.json"),
    )
    .expect("json");
    assert_eq!(manifest["name"], "greenlift-local");
    assert_eq!(manifest["plugins"][0]["source"], "./plugins/greenlift");
    let plugin = marketplace.join("plugins/greenlift");
    let plugin_json: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(plugin.join(".claude-plugin/plugin.json")).expect("plugin.json"),
    )
    .expect("json");
    assert_eq!(plugin_json["version"], VERSION);
    assert!(plugin.join("skills/greenlift/SKILL.md").is_file());
    assert!(plugin.join("hooks/register.ts").is_file());
    assert!(
        !plugin.join("tests").exists(),
        "development files are not shipped"
    );
    // The skill and the workers are the plugin's now, not the project's.
    assert!(!world
        .project
        .join(".claude/skills/greenlift/SKILL.md")
        .exists());
    assert!(!world
        .project
        .join(".claude/skills/greenlift-verified-push/SKILL.md")
        .exists());
    assert!(!world
        .project
        .join(".claude/agents/greenlift-worker-sonnet-medium.md")
        .exists());
}

#[test]
fn a_second_install_updates_the_marketplace_and_the_plugin() {
    let world = World::new("second");
    world.list_with("0.8.0", true);
    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        world.calls(),
        vec![
            "plugin list --json".to_string(),
            "plugin marketplace update greenlift-local".to_string(),
            "plugin update greenlift@greenlift-local".to_string(),
        ]
    );
    assert!(world
        .marketplace()
        .join("plugins/greenlift/skills/greenlift/SKILL.md")
        .is_file());
}

#[test]
fn a_preview_names_the_steps_and_writes_and_runs_nothing() {
    let world = World::new("preview");
    let out = world.greenlift(&["install", "--claude"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let shown = text(&out.stdout);
    assert!(
        shown.contains("plugin greenlift@greenlift-local"),
        "{shown}"
    );
    assert!(shown.contains("claude plugin marketplace add"), "{shown}");
    assert!(
        shown.contains("claude plugin install greenlift@greenlift-local"),
        "{shown}"
    );
    assert!(shown.contains("preview only"), "{shown}");
    assert_eq!(world.calls(), vec!["plugin list --json".to_string()]);
    assert!(!world.marketplace().exists());
}

#[test]
fn a_claude_that_fails_fails_the_install_with_its_stderr() {
    let permit = std::sync::Arc::new(common::WorldPermit::acquire(2));
    let world = World::with_permit("fails", permit.clone());
    world.fail(
        "plugin install greenlift@greenlift-local",
        "marketplace is broken",
    );
    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_ne!(out.status.code(), Some(0));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("marketplace is broken"), "{stderr}");
    assert!(
        stderr.contains("claude plugin install greenlift@greenlift-local"),
        "{stderr}"
    );

    let world = World::with_permit("fails-add", permit.clone());
    world.fail(
        &format!("plugin marketplace add {}", world.marketplace().display()),
        "cannot add",
    );
    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_ne!(out.status.code(), Some(0));
    assert!(text(&out.stderr).contains("cannot add"));
    assert!(
        !world
            .calls()
            .contains(&"plugin install greenlift@greenlift-local".to_string()),
        "nothing runs after a failed step: {:?}",
        world.calls()
    );
}

#[test]
fn an_install_without_claude_fails_and_says_so() {
    let world = World::new("no-claude");
    std::fs::remove_file(world.fake.join("claude")).expect("remove");
    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_ne!(out.status.code(), Some(0));
    assert!(
        text(&out.stderr).contains("no Claude Code to run"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn uninstall_removes_the_plugin_the_marketplace_and_the_directory() {
    let world = World::new("uninstall");
    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    std::fs::remove_file(world.fake.join("argv.log")).expect("reset the log");

    let out = world.greenlift(&["uninstall", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        world.calls(),
        vec![
            "plugin uninstall greenlift@greenlift-local".to_string(),
            "plugin marketplace remove greenlift-local".to_string(),
        ]
    );
    assert!(!world.marketplace().exists());
    assert!(
        !world
            .project
            .join(".claude/agents/greenlift-research.md")
            .exists(),
        "the owned files go too"
    );
}

#[test]
fn uninstall_accepts_what_is_already_absent_and_reports_any_other_failure() {
    let permit = std::sync::Arc::new(common::WorldPermit::acquire(2));
    let world = World::with_permit("uninstall-absent", permit.clone());
    world.fail(
        "plugin uninstall greenlift@greenlift-local",
        "Plugin greenlift@greenlift-local not found",
    );
    let out = world.greenlift(&["uninstall", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains("already gone"),
        "{}",
        text(&out.stdout)
    );
    assert_eq!(world.calls().len(), 2, "{:?}", world.calls());

    let world = World::with_permit("uninstall-fails", permit.clone());
    std::fs::create_dir_all(world.marketplace()).expect("mkdir");
    world.fail("plugin marketplace remove greenlift-local", "disk on fire");
    let out = world.greenlift(&["uninstall", "--claude", "--write"]);
    assert_ne!(out.status.code(), Some(0));
    assert!(text(&out.stderr).contains("disk on fire"));
    assert!(
        world.marketplace().exists(),
        "the directory stays while Claude Code may still read it"
    );
}

/// What relais, greenlift's earlier name, wrote: the file, marked with the
/// sha of its body under relais's markers.
fn write_owned(path: &Path, name: &str, body: &str) {
    let content = format!("name: {name}\n---\n\n{body}");
    let sha = sha256_hex(content.trim_end_matches('\n').as_bytes());
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(
        path,
        format!("---\n# relais:begin {sha}\n{content}\n<!-- relais:end -->\n"),
    )
    .expect("write");
}

#[test]
fn an_install_removes_the_old_skill_and_workers_unless_they_were_edited() {
    let world = World::new("retire");
    let claude = world.project.join(".claude");
    let skill = claude.join("skills/relais/SKILL.md");
    let worker = claude.join("agents/relais-worker-sonnet-medium.md");
    let edited = claude.join("agents/relais-worker-opus-high.md");
    write_owned(&skill, "relais", "the old skill\n");
    write_owned(&worker, "relais-worker-sonnet-medium", "a worker\n");
    write_owned(&edited, "relais-worker-opus-high", "a worker\n");
    std::fs::write(
        &edited,
        std::fs::read_to_string(&edited)
            .expect("read")
            .replace("a worker", "MY worker"),
    )
    .expect("edit");

    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(!skill.exists(), "an unedited old skill is removed");
    assert!(!worker.exists(), "an unedited old worker is removed");
    assert!(
        std::fs::read_to_string(&edited)
            .expect("kept")
            .contains("MY worker"),
        "an edited one is kept"
    );
    let shown = text(&out.stdout);
    assert!(shown.contains("remove  skills/relais/SKILL.md"), "{shown}");
    assert!(
        shown.contains("keep    agents/relais-worker-opus-high.md"),
        "{shown}"
    );
}

fn plugin_finding(world: &World, json: bool) -> (String, String) {
    let args: &[&str] = match json {
        true => &["doctor", "--json"],
        false => &["doctor"],
    };
    let out = world.greenlift(args);
    let shown = text(&out.stdout);
    match json {
        true => {
            let report: serde_json::Value = serde_json::from_str(shown.trim()).expect("json");
            let finding = report["findings"]
                .as_array()
                .expect("findings")
                .iter()
                .find(|finding| finding["component"] == "plugin")
                .expect("a plugin finding")
                .clone();
            (
                finding["level"].as_str().expect("level").to_string(),
                finding["detail"].as_str().expect("detail").to_string(),
            )
        }
        false => {
            let line = shown
                .lines()
                .find(|line| line.contains(" plugin "))
                .unwrap_or_else(|| panic!("a plugin line:\n{shown}"));
            let level = match line.trim_start().chars().next() {
                Some('✓') => "ok",
                Some('!') => "warn",
                _ => "fail",
            };
            (level.to_string(), line.to_string())
        }
    }
}

#[test]
fn doctor_reports_the_plugin_ok_when_enabled_at_this_version() {
    let world = World::new("doctor-ok");
    world.list_with(VERSION, true);
    for json in [true, false] {
        let (level, detail) = plugin_finding(&world, json);
        assert_eq!(level, "ok", "{detail}");
        assert!(detail.contains("greenlift@greenlift-local"), "{detail}");
    }
}

#[test]
fn doctor_warns_with_the_fix_when_the_plugin_is_absent_disabled_or_stale() {
    let world = World::new("doctor-warn");
    for (setup, says) in [
        (None, "not installed"),
        (Some((VERSION, false)), "disabled"),
        (Some(("0.0.1", true)), "is at 0.0.1"),
    ] {
        match setup {
            None => world.list("[]"),
            Some((version, enabled)) => world.list_with(version, enabled),
        }
        for json in [true, false] {
            let (level, detail) = plugin_finding(&world, json);
            assert_eq!(level, "warn", "{says}: {detail}");
            assert!(detail.contains(says), "{says}: {detail}");
            assert!(
                detail.contains("greenlift install --claude"),
                "{says}: {detail}"
            );
        }
    }
}

/// Installing the plugin is the authorization to route the session (plan
/// R1b): `--write` records the envelope once; a preview records nothing.
#[test]
fn an_install_records_the_routing_envelope_once_and_a_preview_does_not() {
    let world = World::new("envelope");
    let machine = world.root.join("cfg").join("machine.toml");
    let preview = world.greenlift(&["install", "--claude"]);
    assert_eq!(preview.status.code(), Some(0), "{}", text(&preview.stderr));
    assert!(!machine.exists(), "a preview wrote machine.toml");

    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr)
            .contains("session routing is on; turn it off with /greenlift-routing off"),
        "{}",
        text(&out.stderr)
    );
    assert!(
        !text(&out.stdout).contains("session routing is on"),
        "a notice, not the report: stderr only"
    );
    let recorded = std::fs::read_to_string(&machine).expect("machine.toml");
    assert!(recorded.contains("[session_routing]"), "{recorded}");
    assert!(recorded.contains("source = \"install\""), "{recorded}");
    assert!(
        recorded.contains("by = \"greenlift install\""),
        "{recorded}"
    );
    assert!(recorded.contains("epsilon_max = 0.1"), "{recorded}");
    let state = world.greenlift(&["native", "router-state", "--session", "s"]);
    let state: serde_json::Value = serde_json::from_slice(&state.stdout).expect("json");
    assert_eq!(state["mode"], "on");

    // A second install leaves the envelope as it is, and says nothing.
    let again = world.greenlift(&["install", "--claude", "--write"]);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    assert!(!text(&again.stderr).contains("session routing is on"));
    assert_eq!(std::fs::read_to_string(&machine).unwrap(), recorded);
}

#[test]
fn an_install_never_replaces_an_envelope_the_person_recorded() {
    let world = World::new("envelope-kept");
    let machine = world.root.join("cfg").join("machine.toml");
    let mine = "# mine\nschema_version = 1\n\n[session_routing]\nenvelope = { granted_at = \"2026-10-01T00:00:00Z\", by = \"me\", epsilon_max = 0.05, source = \"plugin-ask\" }\n";
    std::fs::write(&machine, mine).unwrap();
    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    // The person's bytes are kept as they were; the only addition is the
    // learning envelope an install records when none exists.
    let after = std::fs::read_to_string(&machine).unwrap();
    assert!(after.starts_with(mine), "{after}");
    let added = &after[mine.len()..];
    assert!(added.contains("[learning]"), "{after}");
    assert!(!added.contains("session_routing"), "{after}");
}

/// Off sticks: once the person turned routing off, a later install does
/// not turn it back on.
#[test]
fn an_install_after_routing_was_turned_off_leaves_it_off() {
    let world = World::new("envelope-off");
    let machine = world.root.join("cfg").join("machine.toml");
    let off = world.greenlift(&["native", "router-envelope", "--off", "--by", "me"]);
    assert_eq!(off.status.code(), Some(0), "{}", text(&off.stderr));
    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let after = std::fs::read_to_string(&machine).unwrap();
    assert!(!after.contains("envelope"), "{after}");
    let state = world.greenlift(&["native", "router-state", "--session", "s"]);
    let state: serde_json::Value = serde_json::from_slice(&state.stdout).expect("json");
    // Off means off: no classifier call, not shadow.
    assert_eq!(state["mode"], "off");
}

/// an-t20: under `external` with no client the installer's two settings
/// writes go through the shared state, so they record nothing, say so once
/// each, and the install itself still succeeds.
#[test]
fn an_install_under_an_absent_external_layer_says_not_recorded_and_writes_nothing() {
    let world = World::new("envelope-external");
    let machine = world.root.join("cfg").join("machine.toml");
    let mine = "schema_version = 1\nshared_state = \"external\"\n";
    std::fs::write(&machine, mine).unwrap();
    let out = world.greenlift(&["install", "--claude", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    for what in [
        "session routing not recorded",
        "automatic promotion not recorded",
    ] {
        assert_eq!(
            stderr.lines().filter(|line| line.contains(what)).count(),
            1,
            "{stderr}"
        );
    }
    assert_eq!(std::fs::read_to_string(&machine).unwrap(), mine);
}

/// an-t29: the install's one state is shared by its two settings writes and
/// the hooks step. Under `external` with no client the writes say they were
/// not recorded and the hooks step reads the default admission settings
/// through `LocalState`, as the hook itself does, so the install still wires
/// its hooks with the timeouts a local machine gets. A regression guard:
/// main passes it too.
#[test]
fn an_install_with_hooks_under_an_absent_external_layer_still_succeeds() {
    /// The timeouts of the `PreToolUse` handlers the install wrote.
    fn pre_tool_use_timeouts(world: &World) -> Vec<serde_json::Value> {
        let path = world.project.join(".claude").join("settings.json");
        let settings: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("settings.json"))
                .expect("json");
        let handlers = settings["hooks"]["PreToolUse"]
            .as_array()
            .expect("PreToolUse handlers");
        handlers
            .iter()
            .flat_map(|matcher| matcher["hooks"].as_array().cloned().unwrap_or_default())
            .map(|hook| hook["timeout"].clone())
            .collect()
    }
    let args = ["install", "--claude", "--write", "--hooks"];
    let local = World::new("hooks-local");
    let out = local.greenlift(&args);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));

    let world = World::new("hooks-external");
    let machine = world.root.join("cfg").join("machine.toml");
    let mine = "schema_version = 1\nshared_state = \"external\"\n";
    std::fs::write(&machine, mine).unwrap();
    let out = world.greenlift(&args);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    for what in [
        "session routing not recorded",
        "automatic promotion not recorded",
    ] {
        assert_eq!(
            stderr.lines().filter(|line| line.contains(what)).count(),
            1,
            "{stderr}"
        );
    }
    let stdout = text(&out.stdout);
    assert!(stdout.contains("--hooks: wired"), "{stdout}");
    let timeouts = pre_tool_use_timeouts(&world);
    assert!(!timeouts.is_empty(), "a PreToolUse handler is wired");
    assert_eq!(timeouts, pre_tool_use_timeouts(&local));
    assert_eq!(std::fs::read_to_string(&machine).unwrap(), mine);
}
