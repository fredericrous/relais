//! `scripts/test-tmpdir.sh`, the runner `.cargo/config.toml` gives cargo on
//! unix: each test binary has its own TMPDIR, removed when it ends. These
//! tests fail when the runner is no longer wired in, or no longer cleans up.

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn script() -> PathBuf {
    let found = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|dir| dir.join("scripts/test-tmpdir.sh"))
        .find(|path| path.is_file());
    found.expect("scripts/test-tmpdir.sh")
}

/// A scratch root, and `/bin/sh` under a `deps/` path as the test binary: a
/// link, since a file just written can be busy when it is executed.
fn scratch(name: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(name);
    let root = dir.join("root");
    std::fs::create_dir_all(&root).expect("root");
    std::fs::create_dir_all(dir.join("deps")).expect("deps");
    let binary = dir.join("deps/fake");
    symlink("/bin/sh", &binary).expect("link");
    (root, binary)
}

fn run(root: &Path, binary: &Path, body: &str) -> Output {
    Command::new(script())
        .arg(binary)
        .args(["-c", body])
        .env("TMPDIR", root)
        .output()
        .expect("run the script")
}

fn entries(root: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(root)
        .expect("read the root")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .into_string()
                .expect("name")
        })
        .collect();
    names.sort();
    names
}

#[test]
fn cargo_gives_this_test_binary_its_own_tmpdir() {
    let dir = std::env::temp_dir();
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let runner = std::os::unix::process::parent_id();
    assert!(
        name.starts_with('c') && name.ends_with(&format!(".{runner}")),
        "TMPDIR is {}, not a directory of scripts/test-tmpdir.sh, so what the \
         tests write there stays. Run `cargo test` inside this repository, \
         where .cargo/config.toml names the runner.",
        dir.display()
    );
}

#[test]
fn nothing_stays_however_the_binary_ends() {
    let (root, binary) = scratch("ends");
    let write = "mkdir -p \"$TMPDIR/a/b\" && echo x > \"$TMPDIR/a/b/f\" || exit 9;";
    for (end, status) in [
        ("exit 0", 0),
        ("exit 101", 101),
        ("kill -9 $$", 137),
        ("chmod 000 \"$TMPDIR/a\"", 0),
    ] {
        let out = run(&root, &binary, &format!("{write} {end}"));
        assert_eq!(out.status.code(), Some(status), "{end}: {out:?}");
        assert_eq!(entries(&root), Vec::<String>::new(), "{end}");
    }
}

#[test]
fn a_directory_that_stays_fails_a_passing_run() {
    let (root, binary) = scratch("stays");
    // A PATH with the script's other tools, but no `rm`, and no `sleep` to
    // wait for.
    let tools = root.with_file_name("tools");
    std::fs::create_dir_all(&tools).expect("tools");
    let path = std::env::var_os("PATH").expect("PATH");
    for tool in ["uname", "cksum", "cut", "mkdir", "find", "head"] {
        let real = std::env::split_paths(&path)
            .map(|dir| dir.join(tool))
            .find(|file| file.is_file())
            .expect(tool);
        symlink(real, tools.join(tool)).expect("link");
    }
    for (end, status) in [(0, 1), (101, 101)] {
        let out = Command::new(script())
            .arg(&binary)
            .args(["-c", &format!("echo x > \"$TMPDIR/left\"; exit {end}")])
            .env("TMPDIR", &root)
            .env("PATH", &tools)
            .output()
            .expect("run the script");
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(status), "{said}");
        assert!(said.contains(&format!("the tests exited {end}")), "{said}");
        assert!(said.contains("/left"), "{said}");
    }
}

#[test]
fn a_run_removes_what_a_dead_run_of_this_host_left() {
    let (root, binary) = scratch("sweep");
    let out = run(&root, &binary, "basename \"$TMPDIR\"");
    let own = String::from_utf8(out.stdout).expect("utf-8");
    let (host, _) = own.trim().split_once('.').expect("host.pid");

    let mut gone = Command::new("true").spawn().expect("spawn");
    gone.wait().expect("wait");
    let live = format!("{host}.{}", std::process::id());
    let elsewhere = format!("{host}9.{}", gone.id());
    for name in [&format!("{host}.{}", gone.id()), &live, &elsewhere] {
        std::fs::create_dir_all(root.join(name).join("sub")).expect("entry");
    }

    assert!(run(&root, &binary, "exit 0").status.success());
    let mut kept = vec![live, elsewhere];
    kept.sort();
    assert_eq!(entries(&root), kept);
}
