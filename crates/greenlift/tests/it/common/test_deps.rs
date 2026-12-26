//! External tools a test needs that the repository does not build.
//!
//! A missing one skips the test on a laptop and fails it in CI
//! (`code.test-skip-in-ci`, ADR-0117).

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Names the greengate to test against. A set value is final.
const GREENGATE_VARIABLE: &str = "GREENLIFT_TEST_GREENGATE";

/// Either of these set to `true` makes a missing tool a failure.
const FATAL_VARIABLES: [&str; 2] = ["CI", "REQUIRE_TEST_DEPS"];

/// The greengate binary: `GREENLIFT_TEST_GREENGATE` when set, else the first one
/// on `PATH`. `None` means the test is to return: the skip is already printed.
///
/// # Panics
///
/// When greengate is missing and `CI` or `REQUIRE_TEST_DEPS` is `true`.
pub fn greengate() -> Option<PathBuf> {
    let (found, looked_in) = match std::env::var_os(GREENGATE_VARIABLE) {
        Some(named) => {
            let looked_in = format!("{GREENGATE_VARIABLE}={}", Path::new(&named).display());
            (executable(Path::new(&named)), looked_in)
        }
        None => {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let found =
                std::env::split_paths(&path).find_map(|dir| executable(&dir.join("greengate")));
            (found, "every directory of PATH".to_string())
        }
    };
    if found.is_some() {
        return found;
    }
    let message = format!(
        "greengate is missing: looked in {looked_in}. Fix: install greengate on PATH, or set \
         {GREENGATE_VARIABLE} to its binary."
    );
    let fatal = FATAL_VARIABLES
        .into_iter()
        .find(|name| std::env::var(name).is_ok_and(|value| value == "true"));
    if let Some(name) = fatal {
        panic!("{message} Fatal because {name}=true.");
    }
    // Not `eprintln!`, which libtest captures: a plain `cargo test` shows this.
    writeln!(std::io::stderr(), "SKIPPED (missing dependency): {message}")
        .expect("stderr is writable");
    None
}

/// `candidate` as an absolute path, when it is an executable file.
fn executable(candidate: &Path) -> Option<PathBuf> {
    let metadata = std::fs::metadata(candidate).ok()?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
        return None;
    }
    std::path::absolute(candidate).ok()
}
