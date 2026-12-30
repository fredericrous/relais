//! The feature map (`features/*.md`, ADR-0099) keeps an owner for the lease
//! fence (ADR-0122): a change to it brings the feature's Rules into the
//! review. Each row is one `code:` entry of the owning feature, as written.

use std::io::{ErrorKind, Result};
use std::path::Path;

const OWNER: &str = "features/share-state-between-nodes.md";

const FENCE: [&str; 5] = [
    "crates/greenlift/src/cli/native/lease_fence.rs",
    "crates/greenlift/src/cli/native.rs:LeaseFence",
    "claude-plugin/hooks/lease-fence.ts",
    "claude-plugin/hooks/fx.ts:launchedSession",
    "README.md:lease-fence",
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
fn problems(feature: &str, rows: &[&str], read: impl Fn(&str) -> Result<String>) -> Vec<String> {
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
            Some(format!("{OWNER}: {row}: {cause}"))
        })
        .collect()
}

#[test]
fn the_lease_fence_has_an_owner_in_the_feature_map() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |path: &str| std::fs::read_to_string(root.join(path));
    let feature = read(OWNER).expect("the owning feature file");
    let found = problems(&feature, &FENCE, read);
    assert!(found.is_empty(), "\n{}", found.join("\n"));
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
        problems(feature, &rows, read),
        [
            "b.rs:Other: no such entry; add it to `code:`",
            "after.rs: no such entry; add it to `code:`",
            "b.rs:Gone: b.rs does not hold `Gone`; name what it holds",
            "gone.rs: gone.rs does not exist; name its new path",
            "locked.rs: locked.rs cannot be read: permission denied",
        ]
        .map(|problem| format!("{OWNER}: {problem}"))
    );
}
