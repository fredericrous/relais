//! `greenlift install --watcher` / `greenlift uninstall --watcher` (drive-only
//! t22): the launchd job's plist, previewed, written and removed, through
//! the real binary with a scratch `HOME`, state directory and a fake
//! `launchctl` that records its calls.
#![cfg(target_os = "macos")]

use std::path::PathBuf;
use std::process::{Command, Output};

use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

/// A fake `launchctl`: appends its arguments to `$FAKE_LOG`, exits 113 on
/// `bootout` (not loaded) and `$FAKE_BOOTSTRAP_EXIT` (default 0) on
/// `bootstrap`.
const FAKE_LAUNCHCTL: &str = "#!/bin/sh\n\
    echo \"$*\" >> \"$FAKE_LOG\"\n\
    case \"$1\" in\n\
      bootout) echo 'Boot-out failed: 113: Could not find specified service' >&2; exit 113 ;;\n\
      bootstrap) exit \"${FAKE_BOOTSTRAP_EXIT:-0}\" ;;\n\
    esac\n";

struct World {
    _scratch: TempDir,
    root: PathBuf,
}

impl World {
    fn new(tag: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let scratch = short_temp_dir(&format!("watcher-{tag}"));
        let root = scratch.to_path_buf();
        for dir in ["home", "state", "bin"] {
            std::fs::create_dir_all(root.join(dir)).expect("dir");
        }
        let fake = root.join("launchctl");
        std::fs::write(&fake, FAKE_LAUNCHCTL).expect("fake");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        std::os::unix::fs::symlink(BIN, root.join("bin").join("greenlift"))
            .expect("greenlift on PATH");
        Self {
            _scratch: scratch,
            root,
        }
    }

    fn plist(&self) -> PathBuf {
        self.root
            .join("home/Library/LaunchAgents/greenlift.programme-watch.plist")
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.root.join("launchctl.log")).unwrap_or_default()
    }

    fn run(&self, args: &[&str], bootstrap_exit: Option<&str>) -> Output {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_") || name.starts_with("CLAUDE") {
                command.env_remove(&key);
            }
        }
        // Never the person's herdr: a test launch opened viewer panes in it.
        command.env("GREENLIFT_HERDR", "off");
        command
            .env("HOME", self.root.join("home"))
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_LAUNCHCTL", self.root.join("launchctl"))
            .env("FAKE_LOG", self.root.join("launchctl.log"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.root.join("bin").display()),
            )
            .args(args);
        if let Some(code) = bootstrap_exit {
            command.env("FAKE_BOOTSTRAP_EXIT", code);
        }
        command.output().expect("greenlift runs")
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn uid() -> String {
    text(&Command::new("id").arg("-u").output().expect("id").stdout)
        .trim()
        .to_string()
}

#[test]
fn a_preview_writes_nothing_and_says_how_to_apply() {
    let world = World::new("preview");
    let out = world.run(&["install", "--watcher"], None);
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        stdout.contains(&format!("would write {}", world.plist().display())),
        "{stdout}"
    );
    assert!(stdout.contains("<!-- greenlift-owned -->"), "{stdout}");
    assert!(
        stdout.contains(&format!(
            "<string>{}</string>",
            world.root.join("bin").join("greenlift").display()
        )),
        "the job names the greenlift on PATH: {stdout}"
    );
    assert!(
        stdout.contains(&format!("bootout gui/{}/greenlift.programme-watch", uid())),
        "{stdout}"
    );
    assert!(
        stdout
            .trim_end()
            .ends_with("to apply, run: greenlift install --watcher --write"),
        "{stdout}"
    );
    assert!(!world.plist().exists());
    assert_eq!(world.calls(), "");
}

#[test]
fn write_loads_the_job_and_uninstall_removes_it() {
    let world = World::new("write");
    let out = world.run(&["install", "--watcher", "--write"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        out.stdout.is_empty(),
        "a write's messages are talk: {}",
        text(&out.stdout)
    );
    let plist = std::fs::read_to_string(world.plist()).expect("plist written");
    assert!(plist.contains("<string>tick</string>"));
    assert!(plist.contains(&format!(
        "<string>{}</string>",
        world.root.join("state/watch/launchd.err").display()
    )));
    assert_eq!(
        world.calls(),
        format!(
            "bootout gui/{uid}/greenlift.programme-watch\nbootstrap gui/{uid} {}\n",
            world.plist().display(),
            uid = uid()
        ),
        "a bootout that finds nothing loaded (113) does not stop the load"
    );
    assert!(stderr.contains("tail -f "), "{stderr}");
    assert!(stderr.contains("watch/no-resume/<session>"), "{stderr}");

    let out = world.run(&["uninstall", "--watcher"], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.plist().exists(), "a preview removes nothing");
    let out = world.run(&["uninstall", "--watcher", "--write"], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(!world.plist().exists());
    assert!(world.calls().ends_with(&format!(
        "bootout gui/{}/greenlift.programme-watch\n",
        uid()
    )));
}

#[test]
fn a_foreign_plist_is_left_alone_and_a_failed_load_exits_1() {
    let world = World::new("foreign");
    std::fs::create_dir_all(world.plist().parent().expect("dir")).expect("dir");
    std::fs::write(world.plist(), "<plist/>").expect("foreign");
    let out = world.run(&["install", "--watcher", "--write"], None);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("not greenlift's"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(world.plist()).expect("kept"),
        "<plist/>"
    );
    let out = world.run(&["uninstall", "--watcher", "--write"], None);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert!(world.plist().exists());
    assert_eq!(world.calls(), "");

    std::fs::remove_file(world.plist()).expect("rm");
    let out = world.run(&["install", "--watcher", "--write"], Some("5"));
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("bootstrap"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn install_names_both_targets_when_given_none() {
    let world = World::new("none");
    let out = world.run(&["install"], None);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("--watcher"),
        "{}",
        text(&out.stderr)
    );
}

fn set_tick(world: &World, line: &str) {
    let dir = world.root.join("home/.config/greenlift");
    std::fs::create_dir_all(&dir).expect("config dir");
    std::fs::write(dir.join("machine.toml"), line).expect("machine.toml");
}

#[test]
fn a_pane_machine_refuses_the_watcher_and_writes_no_plist() {
    let world = World::new("pane");
    set_tick(&world, "tick = \"pane\"\nschema_version = 1\n");
    for args in [
        &["install", "--watcher"][..],
        &["install", "--watcher", "--write"][..],
    ] {
        let out = world.run(args, None);
        assert_ne!(out.status.code(), Some(0), "{args:?}");
        let stderr = text(&out.stderr);
        assert!(stderr.contains("tick = \"pane\""), "{stderr}");
        assert!(!world.plist().exists());
        assert_eq!(world.calls(), "");
    }
}

#[test]
fn a_launchd_setting_installs_as_before() {
    let world = World::new("launchd");
    set_tick(&world, "tick = \"launchd\"\nschema_version = 1\n");
    let out = world.run(&["install", "--watcher", "--write"], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.plist().exists());
}

#[test]
fn doctor_on_a_pane_machine_names_the_plist_and_the_uninstall() {
    let world = World::new("doctor");
    let out = world.run(&["install", "--watcher", "--write"], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    set_tick(&world, "tick = \"pane\"\nschema_version = 1\n");
    let out = world.run(&["doctor", "--json"], None);
    let stdout = text(&out.stdout);
    let doc: serde_json::Value = serde_json::from_str(&stdout).expect("json");
    let finding = doc["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|f| f["component"] == "tick_setting")
        .unwrap_or_else(|| panic!("no tick finding: {stdout}"));
    assert_eq!(finding["level"], "warn");
    let detail = finding["detail"].as_str().expect("detail");
    assert!(
        detail.contains(&world.plist().display().to_string()),
        "{detail}"
    );
    assert!(
        detail.contains("greenlift uninstall --watcher --write"),
        "{detail}"
    );
}

#[test]
fn an_unknown_tick_value_refuses_instead_of_reading_as_launchd() {
    let world = World::new("tick-typo");
    set_tick(&world, "tick = \"pnae\"\nschema_version = 1\n");
    let out = world.run(&["install", "--watcher", "--write"], None);
    assert_ne!(out.status.code(), Some(0));
    assert!(text(&out.stderr).contains("tick"), "{}", text(&out.stderr));
    assert!(!world.plist().exists());
}

#[test]
fn a_machine_toml_that_is_not_toml_refuses_the_watcher() {
    let world = World::new("tick-broken");
    set_tick(&world, "tick = \n");
    let out = world.run(&["install", "--watcher", "--write"], None);
    assert_ne!(out.status.code(), Some(0));
    assert!(!world.plist().exists());
    assert_eq!(world.calls(), "");
}
