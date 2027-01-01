//! The feature map (`features/*.md`, ADR-0099) keeps an owner for the lease
//! fence (ADR-0122) and for the stop signals of a command: a change to either
//! brings the feature's Rules into the review. Each row is one `code:` entry
//! of the owning feature, as written.

use std::io::{ErrorKind, Result};
use std::path::Path;

const FENCE_OWNER: &str = "features/share-state-between-nodes.md";

const FENCE: [&str; 5] = [
    "crates/greenlift/src/cli/native/lease_fence.rs",
    "crates/greenlift/src/cli/native.rs:LeaseFence",
    "claude-plugin/hooks/lease-fence.ts",
    "claude-plugin/hooks/fx.ts:launchedSession",
    "README.md:lease-fence",
];

const STOP_OWNER: &str = "features/stop-a-running-command.md";

/// Each symbol is a definition or the one call, so that a comment naming the
/// function does not stand in for it.
const STOP: [&str; 18] = [
    "crates/greenlift-core/src/procs.rs:fn run_read_with_timeout(",
    "crates/greenlift-core/src/procs.rs:fn run_interruptible(",
    "crates/greenlift-core/src/procs.rs:fn terminate_and_wait(",
    "crates/greenlift-core/src/procs.rs:const CANCEL_GRACE",
    "crates/greenlift-core/src/procs.rs:fn receive_unless_stopped",
    "crates/greenlift-core/src/procs.rs:static READS",
    "crates/greenlift-core/src/procs.rs:fn second_asked(",
    "crates/greenlift-core/src/procs.rs:fn stop_deferring(",
    "crates/greenlift/src/cli/programme/launch/signals.rs:interrupt::reading()",
    "crates/greenlift/src/cli/programme/reap.rs:interrupt::reading()",
    "crates/greenlift-programme/src/programme/load/git.rs:interrupt::reading()",
    "crates/greenlift-programme/src/programme/load/fetch.rs:interrupt::reading()",
    "crates/greenlift-programme/src/programme/reap.rs:run_interruptible(",
    "crates/greenlift-programme/src/programme/repos/clone.rs:run_interruptible(",
    "crates/greenlift-programme/src/programme/reclaim/repository/git.rs:run_interruptible(",
    "crates/greenlift/src/cli/programme/stranded/repository.rs:fn fetch_board(",
    "crates/greenlift/src/cli/programme/stranded/repository.rs:interrupt::reading()",
    "crates/greenlift-programme/src/programme/reap/fetch.rs:fn fetch_process(",
];

/// The `code:` entries of a feature file's front matter.
fn code_entries(feature: &str) -> Vec<&str> {
    feature
        .lines()
        .skip(1)
        .take_while(|line| *line != "---")
        .skip_while(|line| *line != "code:")
        .skip(1)
        .map_while(|line| line.strip_prefix("  - "))
        .collect()
}

/// One line per row the feature does not own, or whose file or symbol is gone.
/// `read` gives a file's text by its repository path.
fn problems(
    owner: &str,
    feature: &str,
    rows: &[&str],
    read: impl Fn(&str) -> Result<String>,
) -> Vec<String> {
    let entries = code_entries(feature);
    rows.iter()
        .filter_map(|row| {
            let (path, symbol) = row
                .split_once(':')
                .map_or((*row, None), |(path, symbol)| (path, Some(symbol)));
            let cause = match (entries.contains(row), read(path)) {
                (false, _) => "no such entry; add it to `code:`".to_string(),
                (true, Err(error)) if error.kind() == ErrorKind::NotFound => {
                    format!("{path} does not exist; name its new path")
                }
                (true, Err(error)) => format!("{path} cannot be read: {error}"),
                (true, Ok(text)) => symbol
                    .filter(|symbol| !text.contains(symbol))
                    .map(|symbol| format!("{path} does not hold `{symbol}`; name what it holds"))?,
            };
            Some(format!("{owner}: {row}: {cause}"))
        })
        .collect()
}

/// Fails unless the feature file at `owner` holds every row and each row's
/// file and symbol exist.
fn assert_owned(owner: &str, rows: &[&str]) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |path: &str| std::fs::read_to_string(root.join(path));
    let feature = read(owner).unwrap_or_else(|error| panic!("{owner}: {error}"));
    let found = problems(owner, &feature, rows, read);
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn the_lease_fence_has_an_owner_in_the_feature_map() {
    assert_owned(FENCE_OWNER, &FENCE);
}

#[test]
fn the_stop_signals_have_an_owner_in_the_feature_map() {
    assert_owned(STOP_OWNER, &STOP);
}

#[test]
fn a_missing_entry_file_or_symbol_is_named() {
    // CRLF, as a Windows checkout may have it.
    let feature = "---\r\nid: x\r\ncode:\r\n  - a.rs\r\n  - b.rs:Gone\r\n  - b.rs:Kept\r\n  - gone.rs\r\n  - locked.rs\r\n---\r\n# X\r\n  - after.rs\r\n";
    let read = |path: &str| match path {
        "gone.rs" => Err(ErrorKind::NotFound.into()),
        "locked.rs" => Err(ErrorKind::PermissionDenied.into()),
        _ => Ok("fn Kept() {}".to_string()),
    };
    let rows = [
        "a.rs",
        "b.rs:Kept",
        "b.rs:Other",
        "after.rs",
        "b.rs:Gone",
        "gone.rs",
        "locked.rs",
    ];
    assert_eq!(
        problems("o.md", feature, &rows, read),
        [
            "b.rs:Other: no such entry; add it to `code:`",
            "after.rs: no such entry; add it to `code:`",
            "b.rs:Gone: b.rs does not hold `Gone`; name what it holds",
            "gone.rs: gone.rs does not exist; name its new path",
            "locked.rs: locked.rs cannot be read: permission denied",
        ]
        .map(|problem| format!("o.md: {problem}"))
    );
}
