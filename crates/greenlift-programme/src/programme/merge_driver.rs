//! The git side of the programme-map merge driver: the three
//! `merge.programme-map.*` config keys, the `.gitattributes` line that
//! selects the driver, and the reads and writes of both
//! (docs/plans/2026-12-18-programme-map-merge-driver.md, Install).
//!
//! The text calculations ([`driver_command`], [`attribute_of`],
//! [`with_attribute_line`], [`driver_state`]) are pure; the functions that
//! run git are the shell around them. Nothing here changes an exit code:
//! callers decide what a failure means.

use greenlift_core::git::git_command;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

/// The path pattern the attributes line is about.
pub const MAP_PATTERN: &str = "docs/programmes/*/map.md";

/// The `.gitattributes` line that selects the driver.
pub const ATTRIBUTES_LINE: &str = "docs/programmes/*/map.md merge=programme-map";

/// The config key that holds the driver command.
pub const DRIVER_KEY: &str = "merge.programme-map.driver";

/// The fix command every warning names.
pub const FIX_COMMAND: &str = "greenlift install --git --write";

/// The oldest git that accepts `%S %X %Y` in a merge driver command.
pub const LABELS_MIN_GIT: (u32, u32) = (2, 35);

/// Config writes retry this many times when `config.lock` is held.
const LOCK_RETRIES: u32 = 3;

/// The wait before the first retry; each retry doubles it.
const LOCK_BACKOFF: Duration = Duration::from_millis(40);

/// `text` as one shell word: unchanged when it holds only characters a
/// shell leaves alone, else single-quoted.
pub fn shell_quote(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:=@%+,".contains(c));
    if plain {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// The driver command for the greenlift binary at `greenlift`: the merge, then,
/// when it fails with anything but a refusal, git's own text merge.
pub fn driver_command(greenlift: &Path) -> String {
    let quoted = shell_quote(&greenlift.to_string_lossy());
    format!(
        "{quoted} programme merge-map %O %A %B %P %L %S %X %Y || {{ rc=$?; [ $rc -eq 1 ] && exit 1; echo \"greenlift programme merge-map: driver failed (exit $rc), text merge used; fix: {FIX_COMMAND}\" >&2; git merge-file --marker-size=%L -L %X -L %S -L %Y %A %O %B; exit $?; }}"
    )
}

/// The three keys and the values they hold for the binary at `greenlift`, in
/// the order they are printed and written.
pub fn config_keys(greenlift: &Path) -> [(&'static str, String); 3] {
    [
        (
            "merge.programme-map.name",
            "greenlift programme map".to_string(),
        ),
        (DRIVER_KEY, driver_command(greenlift)),
        ("merge.programme-map.recursive", "text".to_string()),
    ]
}

/// What a repository's `.gitattributes` says about its programme maps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attribute {
    /// The line selecting the driver.
    Driver,
    /// Another setting of `merge` for the maps, as written (`merge=text`,
    /// `-merge`): an explicit choice (the `merge=text` opt-out above all)
    /// that install and self-healing keep.
    OptOut(String),
    /// No line about the maps' merge.
    Absent,
}

/// The attribute the last line naming [`MAP_PATTERN`] gives `merge`.
pub fn attribute_of(attributes: &str) -> Attribute {
    let mut found = Attribute::Absent;
    for line in attributes.lines() {
        let mut words = line.split_whitespace();
        if words.next() != Some(MAP_PATTERN) {
            continue;
        }
        for word in words {
            if let Some(value) = word.strip_prefix("merge=") {
                found = match value {
                    "programme-map" => Attribute::Driver,
                    other => Attribute::OptOut(format!("merge={other}")),
                };
            } else if matches!(word, "merge" | "-merge" | "!merge") {
                // Set, unset and unspecified are choices too: a later driver
                // line must not override them.
                found = Attribute::OptOut(word.to_string());
            }
        }
    }
    found
}

/// `attributes` with [`ATTRIBUTES_LINE`] appended, or `None` when the maps
/// already have a `merge=` line (the driver's or an opt-out).
pub fn with_attribute_line(attributes: &str) -> Option<String> {
    if attribute_of(attributes) != Attribute::Absent {
        return None;
    }
    let mut text = attributes.to_string();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(ATTRIBUTES_LINE);
    text.push('\n');
    Some(text)
}

/// How the configured driver compares with the one this binary would write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriverState {
    Present,
    /// A driver is configured and it is another command.
    Stale(String),
    Missing,
}

/// [`DriverState`] of `configured` against `expected`.
pub fn driver_state(configured: Option<&str>, expected: &str) -> DriverState {
    match configured {
        None => DriverState::Missing,
        Some(value) if value == expected => DriverState::Present,
        Some(value) => DriverState::Stale(value.to_string()),
    }
}

/// The path of the binary a driver command runs, undoing [`shell_quote`].
pub fn command_program(command: &str) -> String {
    let command = command.trim_start();
    if let Some(rest) = command.strip_prefix('\'') {
        let mut program = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            if c != '\'' {
                program.push(c);
                continue;
            }
            // `'\''` is an escaped quote inside a quoted word.
            let tail: String = chars.clone().take(3).collect();
            if tail == "\\''" {
                program.push('\'');
                chars.nth(2);
            } else {
                break;
            }
        }
        return program;
    }
    command.split_whitespace().next().unwrap_or("").to_string()
}

/// Whether a `git --version` line names a git that accepts `%S %X %Y`.
pub fn git_supports_labels(version_line: &str) -> bool {
    let numbers: Vec<u32> = version_line
        .split_whitespace()
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
        .map(|word| {
            word.split('.')
                .map_while(|part| {
                    part.chars()
                        .take_while(char::is_ascii_digit)
                        .collect::<String>()
                        .parse()
                        .ok()
                })
                .collect()
        })
        .unwrap_or_default();
    match numbers.as_slice() {
        [major, minor, ..] => (*major, *minor) >= LABELS_MIN_GIT,
        _ => false,
    }
}

/// A git command that could not be run or answered with a failure.
#[derive(Debug)]
pub struct GitFailure {
    pub detail: String,
}

impl std::fmt::Display for GitFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

impl std::error::Error for GitFailure {}

fn run(repo: &Path, args: &[&str]) -> Result<Output, GitFailure> {
    git_command(repo)
        .args(args)
        .output()
        .map_err(|error| GitFailure {
            detail: format!("git {}: {error}", args.join(" ")),
        })
}

fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string()
}

/// The root of the work tree `dir` is in, or `None` outside a repository.
/// `dir` may be absent on disk: its nearest existing ancestor is used.
pub fn work_tree_root(dir: &Path) -> Option<PathBuf> {
    let existing = dir.ancestors().find(|ancestor| ancestor.is_dir())?;
    let output = run(existing, &["rev-parse", "--show-toplevel"]).ok()?;
    output
        .status
        .success()
        .then(|| PathBuf::from(stdout_of(&output)))
}

/// The clone's shared config file (`<common git dir>/config`).
pub fn common_config_path(repo: &Path) -> Option<PathBuf> {
    let output = run(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .ok()?;
    output
        .status
        .success()
        .then(|| PathBuf::from(stdout_of(&output)).join("config"))
}

/// The attribute `repo`'s root `.gitattributes` gives its maps; an absent
/// or unreadable file gives [`Attribute::Absent`].
pub fn attribute_in(repo: &Path) -> Attribute {
    std::fs::read_to_string(repo.join(".gitattributes"))
        .map_or(Attribute::Absent, |text| attribute_of(&text))
}

/// A config value as git resolves it, with the scope that supplies it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Configured {
    pub value: String,
    pub scope: String,
}

/// The value of `key` as git resolves it in `repo`, or `None` when unset.
pub fn configured(repo: &Path, key: &str) -> Option<Configured> {
    let output = run(repo, &["config", "--show-scope", "--get", key]).ok()?;
    if !output.status.success() {
        return None;
    }
    let text = stdout_of(&output);
    let (scope, value) = text.split_once('\t')?;
    Some(Configured {
        value: value.to_string(),
        scope: scope.to_string(),
    })
}

/// The value of `key` in the clone's own config only, which is where install
/// writes.
fn local_value(repo: &Path, key: &str) -> Option<String> {
    let output = run(repo, &["config", "--local", "--get", key]).ok()?;
    output.status.success().then(|| stdout_of(&output))
}

/// What a write of the keys did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeysWritten {
    /// Every key already held its value.
    Unchanged,
    /// These keys were set or rewritten.
    Changed(Vec<&'static str>),
}

/// Sets each of `keys` that does not already hold its value in the clone's
/// common config. Each key is read first and written only when it differs;
/// a `config.lock` held by another process is retried [`LOCK_RETRIES`]
/// times with doubling backoff, and a value another process wrote in the
/// meantime is not a failure.
pub fn write_keys(repo: &Path, keys: &[(&'static str, String)]) -> Result<KeysWritten, GitFailure> {
    let mut changed = Vec::new();
    for (key, value) in keys {
        if local_value(repo, key).as_deref() == Some(value.as_str()) {
            continue;
        }
        write_key(repo, key, value)?;
        changed.push(*key);
    }
    Ok(if changed.is_empty() {
        KeysWritten::Unchanged
    } else {
        KeysWritten::Changed(changed)
    })
}

fn write_key(repo: &Path, key: &str, value: &str) -> Result<(), GitFailure> {
    let mut wait = LOCK_BACKOFF;
    let mut attempt = 0;
    loop {
        let output = run(repo, &["config", "--local", key, value])?;
        if output.status.success() {
            return Ok(());
        }
        if local_value(repo, key).as_deref() == Some(value) {
            return Ok(());
        }
        if attempt == LOCK_RETRIES {
            return Err(GitFailure {
                detail: format!(
                    "git config {key}: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            });
        }
        attempt += 1;
        std::thread::sleep(wait);
        wait *= 2;
    }
}

/// What a self-healing attempt did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heal {
    /// Nothing to do: the repository does not select the driver, is not a
    /// repository, or the keys are current.
    Nothing,
    /// The keys were written to this config file.
    Written { config: PathBuf },
    /// The write failed; the warning names the command that does it.
    Failed { warning: String },
}

/// The self-healing write of `claim` and the drive pass: when the work tree
/// at `dir` selects the driver in its `.gitattributes` and the keys are
/// missing or stale for the binary at `greenlift`, writes them to the clone's
/// common config. Config only; the attributes file is never touched.
pub fn heal(dir: &Path, greenlift: &Path) -> Heal {
    let Some(root) = work_tree_root(dir) else {
        return Heal::Nothing;
    };
    if attribute_in(&root) != Attribute::Driver {
        return Heal::Nothing;
    }
    match write_keys(&root, &config_keys(greenlift)) {
        Ok(KeysWritten::Unchanged) => Heal::Nothing,
        Ok(KeysWritten::Changed(_)) => Heal::Written {
            config: common_config_path(&root).unwrap_or_else(|| root.join(".git/config")),
        },
        Err(error) => Heal::Failed {
            warning: format!("could not write {DRIVER_KEY} ({error}); run: {FIX_COMMAND}"),
        },
    }
}

/// The stderr line for a [`Heal`], or `None` when there is nothing to say.
pub fn heal_line(outcome: &Heal) -> Option<String> {
    match outcome {
        Heal::Nothing => None,
        Heal::Written { config } => Some(format!(
            "greenlift: wrote {DRIVER_KEY} to {}",
            config.display()
        )),
        Heal::Failed { warning } => Some(format!("greenlift: warning: {warning}")),
    }
}

/// Adds [`ATTRIBUTES_LINE`] to `root`'s `.gitattributes` unless the maps
/// already have a `merge=` line. Returns whether the file changed.
pub fn add_attribute_line(root: &Path) -> std::io::Result<bool> {
    let path = root.join(".gitattributes");
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    match with_attribute_line(&existing) {
        Some(text) => {
            // Temp file then rename, so an interrupt never leaves a truncated
            // tracked file; the original's permissions are kept.
            let temp = root.join(".gitattributes.greenlift-tmp");
            let written = std::fs::write(&temp, text)
                .and_then(|()| match std::fs::metadata(&path) {
                    Ok(meta) => std::fs::set_permissions(&temp, meta.permissions()),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(error) => Err(error),
                })
                .and_then(|()| std::fs::rename(&temp, &path));
            if written.is_err() {
                let _ = std::fs::remove_file(&temp); // best-effort cleanup; the write error is returned below
            }
            written?;
            Ok(true)
        }
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_quotes_a_path_with_a_space() {
        let command = driver_command(Path::new("/opt/my tools/greenlift"));
        assert!(command.starts_with(
            "'/opt/my tools/greenlift' programme merge-map %O %A %B %P %L %S %X %Y || { rc=$?;"
        ));
        assert!(command.contains("fix: greenlift install --git --write\" >&2;"));
    }

    #[test]
    fn the_program_is_read_back_from_the_command() {
        for path in [
            "/usr/bin/greenlift",
            "/opt/my tools/greenlift",
            "/o'k/greenlift",
        ] {
            assert_eq!(command_program(&driver_command(Path::new(path))), path);
        }
    }

    #[test]
    fn the_last_line_about_the_maps_decides() {
        assert_eq!(attribute_of(""), Attribute::Absent);
        assert_eq!(
            attribute_of("*.md text\ndocs/programmes/*/map.md merge=programme-map\n"),
            Attribute::Driver
        );
        assert_eq!(
            attribute_of("docs/programmes/*/map.md merge=programme-map\ndocs/programmes/*/map.md merge=text\n"),
            Attribute::OptOut("merge=text".into())
        );
        assert_eq!(
            attribute_of("docs/programmes/*/map.md -diff\n"),
            Attribute::Absent
        );
    }

    #[test]
    fn the_set_unset_and_unspecified_forms_are_opt_outs_the_install_keeps() {
        for word in ["merge", "-merge", "!merge"] {
            let line = format!("docs/programmes/*/map.md {word}\n");
            assert_eq!(attribute_of(&line), Attribute::OptOut(word.into()));
            assert_eq!(with_attribute_line(&line), None, "{word}");
        }
    }

    #[test]
    fn the_line_is_added_once_and_an_opt_out_is_kept() {
        let added = with_attribute_line("a text").unwrap();
        assert_eq!(
            added,
            "a text\ndocs/programmes/*/map.md merge=programme-map\n"
        );
        assert_eq!(with_attribute_line(&added), None);
        assert_eq!(
            with_attribute_line("docs/programmes/*/map.md merge=text\n"),
            None
        );
    }

    #[test]
    fn the_driver_states() {
        assert_eq!(driver_state(None, "x"), DriverState::Missing);
        assert_eq!(driver_state(Some("x"), "x"), DriverState::Present);
        assert_eq!(driver_state(Some("y"), "x"), DriverState::Stale("y".into()));
    }

    #[test]
    fn git_versions_with_labels() {
        assert!(git_supports_labels("git version 2.56.1"));
        assert!(git_supports_labels("git version 2.35.0"));
        assert!(git_supports_labels("git version 3.0.0"));
        assert!(git_supports_labels("git version 2.39.5 (Apple Git-154)"));
        assert!(!git_supports_labels("git version 2.34.9"));
        assert!(!git_supports_labels("garbage"));
    }
}
