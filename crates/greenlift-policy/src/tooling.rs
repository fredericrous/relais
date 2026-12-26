//! What is installed on this machine (SPEC §5).
//!
//! Which programs answer on `PATH`, where they resolve to, and what
//! version they report. A fact about the machine, not a decision:
//! `policy` intersects declarations and never looks at `PATH`, and every
//! caller that needs the answer — `doctor`, `plan`, `run`, the backend's
//! own discovery, the baseline cache key — probes here and hands the
//! result to the pure functions as a value.
//!
//! One helper resolves a program name, on every platform: on Windows an
//! executable is `git.exe`, `claude.cmd` or a `.ps1` shim, and a lookup
//! that only tries the bare name finds nothing at all (audit C2). The
//! resolution itself is a pure function over a directory listing, so it
//! is tested on Unix too.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::policy::{BlockCode, Blocker, DependencyMode, RepoPolicy, TOPO_KEY};
use greenlift_core::procs::{run_with_timeout, Ended};

/// How long a `--version`/`--help` probe may take. A probe is a question
/// about the machine, not work: an integration that will not answer in
/// this long is an integration that is not answering (audit V6).
///
/// Generous, because the answer decides whether a run happens at all: a
/// node-based CLI on a machine already running a build takes seconds to
/// start, and reporting THAT as "not installed" would block a run over a
/// busy laptop.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// How long one guidance question (`greentopo rules`, `greentopo relevant`)
/// may take. Guidance is advisory and the run waits for it before it
/// starts, so it gets a bound of its own, far below a probe's: a slow
/// greentopo is a gap in the guidance, not a delayed run.
pub const GUIDANCE_TIMEOUT: Duration = Duration::from_secs(5);

/// Availability of required integrations at run time. Kept out of
/// `effective_authority` on purpose: the intersection stays a pure function
/// over policy files, while PATH probing belongs to doctor, plan and run.
pub fn probe_integrations(repo: &RepoPolicy) -> Vec<Blocker> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    probe_integrations_in(repo, &path)
}

/// [`probe_integrations`] against the given search path, so a test points
/// it at a directory of its own without touching the process environment.
pub(crate) fn probe_integrations_in(repo: &RepoPolicy, path: &std::ffi::OsStr) -> Vec<Blocker> {
    let dirs: Vec<PathBuf> = std::env::split_paths(path).collect();
    let extensions = path_extensions(std::env::var_os("PATHEXT").as_ref());
    let mut blockers = Vec::new();
    for (name, dependency) in repo.integrations.entries() {
        if let Some(dependency) = dependency {
            match dependency.mode() {
                DependencyMode::Required => {
                    let bin = dependency.bin().unwrap_or(default_bin(name));
                    if which_in(bin, &dirs, &extensions).is_none() {
                        // Present in some form but not a runnable file (a
                        // dangling link, a directory): a broken install,
                        // named as one rather than as an absence.
                        let detail = match found_in_any_form(bin, &dirs, &extensions) {
                            Some(found) => not_runnable_detail(name, bin, &found),
                            None => missing_integration_detail(name, bin, dependency.bin()),
                        };
                        blockers.push(Blocker {
                            code: BlockCode::IntegrationMissing,
                            detail,
                        });
                    }
                }
                // An optional integration that is missing is a gap the
                // report carries (`verify::integration_gaps`), never a
                // blocker; one that is off is not consulted at all.
                DependencyMode::Optional | DependencyMode::Off => {}
            }
        }
    }
    blockers
}

/// Where this machine's `PATH` holds `bin` in some form that is not a
/// runnable file (a dangling link, a directory), if it does: a broken
/// install, which `greenlift doctor` and the run probe both name as found.
/// `None` when `bin` resolves as a file, or when nothing of that name is
/// there at all.
pub fn not_runnable_on_path(bin: &str) -> Option<PathBuf> {
    let (dirs, extensions) = path_search();
    not_runnable_in(bin, &dirs, &extensions)
}

/// [`not_runnable_on_path`] over the given directories and suffixes. A name
/// that carries a path is checked where it is, never joined onto a PATH
/// directory, as [`which_in`] does.
pub fn not_runnable_in(bin: &str, dirs: &[PathBuf], extensions: &[String]) -> Option<PathBuf> {
    match which_in(bin, dirs, extensions) {
        Some(_) => None,
        None => found_in_any_form(bin, dirs, extensions),
    }
}

/// The first candidate of `bin` that exists in any form, for a caller that
/// already knows it does not resolve as a file.
fn found_in_any_form(bin: &str, dirs: &[PathBuf], extensions: &[String]) -> Option<PathBuf> {
    if Path::new(bin).components().count() > 1 {
        let named = PathBuf::from(bin);
        return exists_in_any_form(&named).then_some(named);
    }
    resolve_in(bin, dirs, extensions, &exists_in_any_form)
}

/// The one sentence for a required integration whose binary is found but is
/// not a runnable file: the run's blocker and `greenlift doctor` print it alike.
pub fn not_runnable_detail(name: &str, bin: &str, found: &Path) -> String {
    format!(
        "required integration `{name}` is found at `{}` but it is not a runnable file; \
         reinstall `{bin}`, or set [integrations] {name} = \"optional\" in greenlift.toml",
        found.display()
    )
}

/// The blocker text for a required integration that is not on PATH.
fn missing_integration_detail(name: &str, bin: &str, declared_bin: Option<&str>) -> String {
    if name == TOPO_KEY {
        return match declared_bin {
            Some(declared) => format!(
                "required integration `{TOPO_KEY}` (binary `{bin}`) is not available on PATH; \
                 install `{declared}`, or set [integrations] {TOPO_KEY} = \"optional\" in greenlift.toml"
            ),
            None => format!(
                "required integration `{TOPO_KEY}` is not available on PATH; \
                 install {bin}, or set [integrations] {TOPO_KEY} = \"optional\" in greenlift.toml"
            ),
        };
    }
    format!(
        "required integration `{name}` is not available on PATH; \
         set [integrations] {name} = \"optional\" in greenlift.toml \
         to run without it"
    )
}

/// The binary an integration's config key names when the declaration gives
/// no `bin`: the one place the key-to-binary mapping lives (doctor and
/// verification ask it too). The key `amont_agent` keeps its name until the
/// census; its binary is `greenbelay` (ADR-0071: no `amont-agent` copy is
/// installed). Every other key is its binary's name.
pub fn default_bin(name: &str) -> &str {
    match name {
        "amont_agent" => "greenbelay",
        other => other,
    }
}

/// Does anything of this name exist, in any form: a file, a directory, a
/// dangling link, a file that is not executable? A broken install is
/// present, so it is chosen and fails loudly instead of being skipped.
pub fn exists_in_any_form(candidate: &Path) -> bool {
    match std::fs::symlink_metadata(candidate) {
        Ok(_) => true,
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// The executable suffixes a program name may carry on this platform.
/// Unix has none; Windows has `PATHEXT`, and a program is only
/// executable with one of them — `.COM;.EXE;.BAT;.CMD` at a minimum,
/// plus the `.ps1` shims npm-installed CLIs ship.
pub fn path_extensions(pathext: Option<&OsString>) -> Vec<String> {
    if !cfg!(windows) {
        return vec![String::new()];
    }
    // The exact name first: a program that already carries its suffix
    // must not resolve to `git.exe.exe`.
    let mut extensions = vec![String::new()];
    let declared = pathext
        .map(|raw| raw.to_string_lossy().into_owned())
        .unwrap_or_default();
    for extension in declared.split(';') {
        push_extension(&mut extensions, extension);
    }
    // The documented defaults, plus the `.cmd`/`.ps1` shims npm and pnpm
    // install CLIs as — executable through the shell, and not always in
    // a machine's PATHEXT.
    for extension in [".com", ".exe", ".bat", ".cmd", ".ps1"] {
        push_extension(&mut extensions, extension);
    }
    extensions
}

fn push_extension(into: &mut Vec<String>, extension: &str) {
    let extension = extension.trim().to_ascii_lowercase();
    if extension.starts_with('.') && !into.iter().any(|seen| seen == &extension) {
        into.push(extension);
    }
}

/// Resolve a program name against a list of directories, trying each
/// executable suffix in turn. Pure: the directories, the suffixes and the
/// existence test are all given, which is what makes the Windows
/// behaviour testable on a Unix machine.
pub fn resolve_in(
    name: &str,
    dirs: &[PathBuf],
    extensions: &[String],
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    for dir in dirs {
        for extension in extensions {
            let candidate = dir.join(format!("{name}{extension}"));
            if exists(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Where this machine's `PATH` resolves a program name, if anywhere.
pub fn which(name: &str) -> Option<PathBuf> {
    let (dirs, extensions) = path_search();
    which_in(name, &dirs, &extensions)
}

/// This process's `PATH` directories and executable suffixes, read once
/// for one lookup.
fn path_search() -> (Vec<PathBuf>, Vec<String>) {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::env::split_paths(&path).collect();
    (dirs, path_extensions(std::env::var_os("PATHEXT").as_ref()))
}

/// [`which`] over the given directories and suffixes. A name that already
/// carries a path is checked as it is, never looked up; a candidate counts
/// only when it is a file.
fn which_in(name: &str, dirs: &[PathBuf], extensions: &[String]) -> Option<PathBuf> {
    if Path::new(name).components().count() > 1 {
        let named = PathBuf::from(name);
        return named.is_file().then_some(named);
    }
    resolve_in(name, dirs, extensions, &|candidate| candidate.is_file())
}

/// Is this binary on PATH?
pub fn binary_available(bin: &str) -> bool {
    which(bin).is_some()
}

/// Is the integration's binary on PATH? By the integration's config name
/// (`amont_agent` → `greenbelay`), ignoring any `bin` override.
pub fn integration_available(name: &str) -> bool {
    let name = name.replace('-', "_");
    binary_available(default_bin(&name))
}

/// A program as this machine resolves it: where it lives and what it
/// says its version is. Both halves matter — two machines with the same
/// `cargo --version` and different `cargo` on PATH are two toolchains.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProgramVersion {
    pub program: String,
    pub path: String,
    pub version: String,
}

/// Why a program could not be versioned. Not an error in itself — it is
/// the reason a baseline verdict cannot be cached (SPEC §18).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionUnknown {
    /// Nothing on PATH answers to this name.
    NotOnPath { program: String },
    /// It is there, but `--version` did not end in a readable answer.
    NoAnswer { program: String, detail: String },
}

impl std::fmt::Display for VersionUnknown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOnPath { program } => {
                write!(f, "`{program}` is not on PATH")
            }
            Self::NoAnswer { program, detail } => {
                write!(f, "`{program} --version` did not answer: {detail}")
            }
        }
    }
}

impl std::error::Error for VersionUnknown {}

/// Resolve a program and ask it for its version, under the probe timeout
/// and the run's cancel flag. The pair (resolved path, reported version)
/// is what identifies a toolchain; either half missing means this
/// machine cannot say what would run.
pub fn program_version(
    program: &str,
    cancel: Option<&AtomicBool>,
) -> Result<ProgramVersion, VersionUnknown> {
    let path = which(program).ok_or_else(|| VersionUnknown::NotOnPath {
        program: program.to_string(),
    })?;
    let mut command = std::process::Command::new(&path);
    command.arg("--version");
    let end = run_with_timeout(command, PROBE_TIMEOUT, None, cancel).map_err(|e| {
        VersionUnknown::NoAnswer {
            program: program.to_string(),
            detail: e.to_string(),
        }
    })?;
    if end.ended != Ended::Exited(0) {
        return Err(VersionUnknown::NoAnswer {
            program: program.to_string(),
            detail: end.ended.describe(),
        });
    }
    let version = first_line(&end.stdout)
        .or_else(|| first_line(&end.stderr))
        .ok_or_else(|| VersionUnknown::NoAnswer {
            program: program.to_string(),
            detail: "it printed nothing".to_string(),
        })?;
    Ok(ProgramVersion {
        program: program.to_string(),
        path: path.to_string_lossy().into_owned(),
        version,
    })
}

fn first_line(text: &str) -> Option<String> {
    text.lines()
        .next()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
}

/// `<tool> --version`'s first line, or `None` when the tool is absent or
/// will not answer — recorded in the context manifest, which is where a
/// run names the toolchain it was verified with.
pub fn integration_version(name: &str) -> Option<String> {
    program_version_text(default_bin(name))
}

/// [`integration_version`] for a program the caller already chose, so the
/// version recorded is that of the binary the run spawns.
pub fn program_version_text(program: &str) -> Option<String> {
    program_version(program, None)
        .ok()
        .map(|resolved| resolved.version)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The config key carries an underscore; the binary on PATH carries
    /// a hyphen, and a probe against the wrong spelling reports every
    /// machine as missing the integration.
    #[test]
    fn the_agent_integration_key_names_the_greenbelay_binary() {
        assert_eq!(default_bin("amont_agent"), "greenbelay");
    }

    /// The decision corpus key names the `greentopo` binary and nothing
    /// else: with only the old `aval` binary on PATH, a required greentopo
    /// is missing, and the blocker never names the old binary.
    #[test]
    fn only_aval_on_path_leaves_a_required_greentopo_missing() {
        let root = greenlift_core::test_support::temp_dir("probe-only-aval");
        let dir = root.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aval"), "").unwrap();
        let policy = RepoPolicy::from_toml_str(
            "schema_version = 1\n[integrations]\ngreentopo = \"required\"\n",
        )
        .unwrap();
        let blockers = probe_integrations_in(&policy, dir.as_os_str());
        let [blocker] = blockers.as_slice() else {
            panic!("{blockers:?}")
        };
        assert_eq!(blocker.code, BlockCode::IntegrationMissing);
        assert_eq!(
            blocker.detail,
            "required integration `greentopo` is not available on PATH; \
             install greentopo, or set [integrations] greentopo = \"optional\" in greenlift.toml"
        );
        assert!(!blocker.detail.contains("aval"), "{}", blocker.detail);

        std::fs::write(dir.join("greentopo"), "").unwrap();
        assert!(probe_integrations_in(&policy, dir.as_os_str()).is_empty());
    }

    /// A dangling `greentopo` blocks as a broken install, not as an
    /// absence (ADR-0073), and the text says which.
    #[cfg(unix)]
    #[test]
    fn a_dangling_greentopo_blocks_as_a_broken_install() {
        let root = greenlift_core::test_support::temp_dir("probe-dangling");
        let dir = root.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(root.join("gone"), dir.join("greentopo")).unwrap();
        let policy = RepoPolicy::from_toml_str(
            "schema_version = 1\n[integrations]\ngreentopo = \"required\"\n",
        )
        .unwrap();
        let blockers = probe_integrations_in(&policy, dir.as_os_str());
        let [blocker] = blockers.as_slice() else {
            panic!("{blockers:?}")
        };
        assert_eq!(blocker.code, BlockCode::IntegrationMissing);
        assert_eq!(
            blocker.detail,
            format!(
                "required integration `greentopo` is found at `{}` but it is not a runnable \
                 file; reinstall `greentopo`, or set [integrations] greentopo = \"optional\" in \
                 greenlift.toml",
                dir.join("greentopo").display()
            )
        );
    }

    /// A declared `bin` that is a dangling link is a broken install too,
    /// named where it is: bare (looked up on PATH) or with a path (checked
    /// in place, never joined onto a PATH directory).
    #[cfg(unix)]
    #[test]
    fn a_dangling_declared_bin_blocks_as_a_broken_install() {
        let root = greenlift_core::test_support::temp_dir("probe-dangling-declared");
        let dir = root.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(root.join("gone"), dir.join("topo-x")).unwrap();
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let link = dir.join("topo-x");
        for (bin, path) in [
            ("topo-x".to_string(), &dir),
            (link.display().to_string(), &empty),
        ] {
            let policy = RepoPolicy::from_toml_str(&format!(
                "schema_version = 1\n[integrations]\ngreentopo = {{ mode = \"required\", bin = {bin:?} }}\n"
            ))
            .unwrap();
            let blockers = probe_integrations_in(&policy, path.as_os_str());
            let [blocker] = blockers.as_slice() else {
                panic!("{blockers:?}")
            };
            assert_eq!(blocker.code, BlockCode::IntegrationMissing);
            assert_eq!(
                blocker.detail,
                format!(
                    "required integration `greentopo` is found at `{}` but it is not a runnable \
                     file; reinstall `{bin}`, or set [integrations] greentopo = \"optional\" in \
                     greenlift.toml",
                    link.display()
                ),
                "bin {bin}"
            );
        }
        // Nothing of that name anywhere: an absence, not a broken install.
        assert_eq!(
            not_runnable_in("topo-x", std::slice::from_ref(&empty), &[String::new()]),
            None
        );
        assert_eq!(
            not_runnable_in(
                &empty.join("nope").display().to_string(),
                &[],
                &[String::new()]
            ),
            None
        );
    }

    /// A relative name that carries a path is checked from the working
    /// directory as it is, never joined onto a PATH directory.
    #[test]
    fn a_relative_name_with_a_path_is_checked_as_it_is() {
        let empty = greenlift_core::test_support::temp_dir("which-relative");
        let here = std::env::current_dir().unwrap();
        let relative = "src/tooling.rs";
        assert!(
            here.join(relative).is_file(),
            "cargo runs tests from the crate root"
        );
        assert_eq!(
            which_in(relative, &[empty.to_path_buf()], &[String::new()]),
            Some(PathBuf::from(relative))
        );
        assert_eq!(
            which_in("src/no-such-file", &[empty.to_path_buf()], &[String::new()]),
            None
        );
    }

    /// A declared `bin` that carries a path is checked as it is, not
    /// joined onto each PATH directory.
    #[test]
    fn a_declared_bin_with_a_path_is_checked_where_it_is() {
        let root = greenlift_core::test_support::temp_dir("probe-declared-path");
        let tool = root.join("tools").join("greentopo");
        std::fs::create_dir_all(tool.parent().unwrap()).unwrap();
        std::fs::write(&tool, "").unwrap();
        let policy = RepoPolicy::from_toml_str(&format!(
            "schema_version = 1\n[integrations]\ngreentopo = {{ mode = \"required\", bin = {:?} }}\n",
            tool.display().to_string()
        ))
        .unwrap();
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(probe_integrations_in(&policy, empty.as_os_str()).is_empty());
    }

    #[test]
    fn the_greentopo_blocker_names_a_declared_bin() {
        assert_eq!(
            missing_integration_detail(TOPO_KEY, "/opt/x/topo", Some("/opt/x/topo")),
            "required integration `greentopo` (binary `/opt/x/topo`) is not available on PATH; \
             install `/opt/x/topo`, or set [integrations] greentopo = \"optional\" in greenlift.toml"
        );
    }

    #[test]
    fn a_declared_bin_wins_over_the_default() {
        let policy = RepoPolicy::from_toml_str(
            "schema_version = 1\n[integrations]\ngreentopo = { mode = \"required\", bin = \"greenlift-test-no-such-bin\" }\n",
        )
        .unwrap();
        let blockers = probe_integrations(&policy);
        let [blocker] = blockers.as_slice() else {
            panic!("{blockers:?}")
        };
        assert!(blocker.detail.contains("greenlift-test-no-such-bin"));
    }

    /// A name no machine has on PATH is missing; the interpreter running
    /// this test is not.
    #[test]
    fn a_binary_is_missing_when_no_path_entry_holds_it() {
        assert!(!binary_available("greenlift-no-such-binary-4f3a"));
        assert!(integration_version("greenlift-no-such-binary-4f3a").is_none());
        assert!(matches!(
            program_version("greenlift-no-such-binary-4f3a", None),
            Err(VersionUnknown::NotOnPath { .. })
        ));
    }

    /// C2: on Windows the file is `git.exe` or `claude.cmd`, never the
    /// bare name — a lookup that tries only the bare name finds nothing
    /// and `doctor` reports a machine with git installed as having none.
    /// The resolution is a pure function of a directory listing, so this
    /// runs everywhere.
    #[test]
    fn a_windows_program_resolves_through_its_pathext_suffix() {
        let dirs = vec![PathBuf::from("C:/tools"), PathBuf::from("C:/npm")];
        let listing = [
            "C:/tools/git.exe",
            "C:/npm/claude.cmd",
            "C:/npm/greentopo.ps1",
        ];
        let exists = |candidate: &Path| listing.iter().any(|entry| Path::new(entry) == candidate);
        let extensions: Vec<String> = [".com", ".exe", ".bat", ".cmd", ".ps1"]
            .iter()
            .map(|ext| ext.to_string())
            .collect();
        let bare = vec![String::new()];

        assert_eq!(
            resolve_in("git", &dirs, &extensions, &exists),
            Some(PathBuf::from("C:/tools/git.exe"))
        );
        assert_eq!(
            resolve_in("claude", &dirs, &extensions, &exists),
            Some(PathBuf::from("C:/npm/claude.cmd")),
            "an npm-installed CLI is a .cmd shim"
        );
        assert_eq!(
            resolve_in("greentopo", &dirs, &extensions, &exists),
            Some(PathBuf::from("C:/npm/greentopo.ps1"))
        );
        assert_eq!(
            resolve_in("git", &dirs, &bare, &exists),
            None,
            "the extensionless lookup is what found nothing on Windows"
        );
        assert_eq!(resolve_in("nope", &dirs, &extensions, &exists), None);
    }

    /// The suffix list comes from `PATHEXT` where the platform has one,
    /// with the shim suffixes npm installs added, and is a single empty
    /// suffix everywhere else.
    #[test]
    fn the_suffix_list_is_the_platforms_own() {
        let declared = OsString::from(".COM;.EXE;.BAT");
        let extensions = path_extensions(Some(&declared));
        if cfg!(windows) {
            assert_eq!(extensions[0], "", "the exact name is tried first");
            assert!(extensions.iter().any(|ext| ext == ".exe"));
            assert!(extensions.iter().any(|ext| ext == ".cmd"), "{extensions:?}");
            assert!(extensions.iter().any(|ext| ext == ".ps1"), "{extensions:?}");
            assert!(path_extensions(None).iter().any(|ext| ext == ".exe"));
        } else {
            assert_eq!(extensions, vec![String::new()]);
        }
    }

    /// A program that is on PATH answers with a version and the path it
    /// resolved to: the pair is the toolchain identity a baseline cache
    /// key is built from (SPEC §18).
    #[test]
    fn a_program_on_path_reports_a_version_and_where_it_resolved() {
        let resolved = program_version("git", None).expect("git is installed for these tests");
        assert!(resolved.version.to_lowercase().contains("git"));
        assert!(resolved.path.ends_with("git") || resolved.path.contains("git"));
        assert_eq!(resolved.program, "git");
    }
}
