//! The launchd job that runs `greenlift programme tick` every minute (drive-only
//! t22, fleet-orchestrator t27): the watch, then the drive of every eligible
//! map. Its plist, where it goes, which `greenlift` it names, and the
//! `launchctl` calls that load and unload it.
//! macOS only; the CLI refuses elsewhere and names what to schedule.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The job's launchd label, and the plist's file stem.
pub const LABEL: &str = "greenlift.programme-watch";

/// The comment that marks the plist as greenlift's: a file without it is
/// someone else's and is never overwritten or removed.
pub const OWNED_MARK: &str = "<!-- greenlift-owned -->";

/// The `launchctl` to run instead of `/bin/launchctl` (tests).
pub const LAUNCHCTL_ENV: &str = "GREENLIFT_LAUNCHCTL";

/// What the job runs after the `greenlift` binary.
pub const TICK_ARGS: [&str; 2] = ["programme", "tick"];

/// How often launchd starts the job.
pub const INTERVAL_SECS: u32 = 60;

/// The variables the job keeps from the install's environment, when set,
/// after `PATH`: launchd starts a job with almost none of them.
pub const KEPT_ENV: [&str; 5] = [
    "GREENLIFT_STATE_DIR",
    "CLAUDE_CONFIG_DIR",
    "GREENLIFT_LAUNCHER",
    "GREENLIFT_PROGRAMME_ROOT",
    greenlift_programme::programme::outage::PROBE_ENV,
];

/// The tick mode the `machine.toml` at `path` states: the default when the
/// file is absent or has no `tick` key, and `Err` with a sentence when it
/// cannot be read or parsed or `tick` holds an unknown value, so a typo or a
/// broken file does not read as `launchd`.
pub fn tick_mode(path: &Path) -> Result<greenlift_policy::policy::TickMode, String> {
    use greenlift_policy::policy::TickMode;
    match std::fs::read_to_string(path) {
        Ok(text) => TickMode::in_text(&text).map(Option::unwrap_or_default),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(TickMode::default()),
        Err(error) => Err(error.to_string()),
    }
}

/// `~/Library/LaunchAgents/greenlift.programme-watch.plist`.
pub fn plist_path(home: &Path) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join(format!("{LABEL}.plist"))
}

/// What the plist says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// The `greenlift` the job runs.
    pub greenlift: PathBuf,
    /// The job's stderr: `<state>/watch/launchd.err`.
    pub stderr: PathBuf,
    /// `PATH` first, then each of [`KEPT_ENV`] that was set.
    pub env: Vec<(String, String)>,
}

impl Job {
    /// The job as the install's environment describes it.
    pub fn from_environment(greenlift: PathBuf, state_dir: &Path) -> Self {
        let mut env = Vec::new();
        for name in std::iter::once("PATH").chain(KEPT_ENV) {
            if let Some(value) = std::env::var_os(name).filter(|value| !value.is_empty()) {
                env.push((name.to_string(), value.to_string_lossy().into_owned()));
            }
        }
        Self {
            greenlift,
            stderr: state_dir
                .join(greenlift_core::paths::WATCH_DIR)
                .join(greenlift_core::paths::LAUNCHD_ERR_FILE),
            env,
        }
    }

    /// The command line the job runs, for messages.
    pub fn command_line(&self) -> String {
        std::iter::once(self.greenlift.display().to_string())
            .chain(TICK_ARGS.iter().map(|arg| (*arg).to_string()))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// `text` escaped for an XML text node.
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The plist, starting with [`OWNED_MARK`] after the XML declaration.
pub fn render(job: &Job) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
    );
    out.push_str(OWNED_MARK);
    out.push_str("\n<!-- written by `greenlift install --watcher`; removed by `greenlift uninstall --watcher --write` -->\n");
    out.push_str("<plist version=\"1.0\">\n<dict>\n");
    out.push_str(&format!("  <key>Label</key>\n  <string>{LABEL}</string>\n"));
    out.push_str("  <key>ProgramArguments</key>\n  <array>\n");
    out.push_str(&format!(
        "    <string>{}</string>\n",
        xml(&job.greenlift.to_string_lossy())
    ));
    for arg in TICK_ARGS {
        out.push_str(&format!("    <string>{arg}</string>\n"));
    }
    out.push_str("  </array>\n");
    out.push_str(&format!(
        "  <key>StartInterval</key>\n  <integer>{INTERVAL_SECS}</integer>\n"
    ));
    out.push_str("  <key>RunAtLoad</key>\n  <true/>\n");
    out.push_str("  <key>AbandonProcessGroup</key>\n  <true/>\n");
    // Standard, not Background: measured 2026-12-03, a Background job's
    // 60 s timer ran every 90 s or more under load; Standard ran every 62-66 s.
    out.push_str("  <key>ProcessType</key>\n  <string>Standard</string>\n");
    out.push_str("  <key>StandardOutPath</key>\n  <string>/dev/null</string>\n");
    out.push_str(&format!(
        "  <key>StandardErrorPath</key>\n  <string>{}</string>\n",
        xml(&job.stderr.to_string_lossy())
    ));
    if !job.env.is_empty() {
        out.push_str("  <key>EnvironmentVariables</key>\n  <dict>\n");
        for (name, value) in &job.env {
            out.push_str(&format!(
                "    <key>{}</key>\n    <string>{}</string>\n",
                xml(name),
                xml(value)
            ));
        }
        out.push_str("  </dict>\n");
    }
    out.push_str("</dict>\n</plist>\n");
    out
}

/// Whether `path` is a Homebrew versioned path: a `Cellar` directory
/// component, gone at the next upgrade.
fn under_cellar(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == OsStr::new("Cellar"))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// The `greenlift` the job names: the first executable `greenlift` on `path_var`
/// whose path has no `Cellar` component, else `current` when it has none.
/// The path is not resolved: `/usr/local/bin/greenlift` outlives an upgrade,
/// the `Cellar` file it points to does not.
pub fn choose_greenlift(
    path_var: Option<&OsStr>,
    current: Option<PathBuf>,
) -> Result<PathBuf, String> {
    let on_path = path_var
        .into_iter()
        .flat_map(std::env::split_paths)
        .find_map(|dir| {
            let candidate = dir.join("greenlift");
            (is_executable(&candidate) && !under_cellar(&candidate)).then_some(candidate)
        });
    if let Some(found) = on_path {
        return Ok(found);
    }
    match current {
        Some(current) if !under_cellar(&current) => Ok(current),
        Some(current) => Err(format!(
            "{} is under Homebrew's Cellar, which the next upgrade removes, and no other greenlift is on PATH; put a stable greenlift on PATH (brew link greenlift) and run it again",
            current.display()
        )),
        None => Err("no greenlift on PATH and the running binary's path is unknown".into()),
    }
}

/// What is at the plist's path now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Present {
    Missing,
    /// greenlift's, with its text.
    Ours(String),
    /// Someone else's file, or one that cannot be read: left alone.
    Foreign,
}

pub fn present(path: &Path) -> Present {
    match std::fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Present::Missing,
        Ok(text) if text.contains(OWNED_MARK) => Present::Ours(text),
        _ => Present::Foreign,
    }
}

/// Writes the plist atomically, creating `LaunchAgents` when missing.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let staging = dir.join(format!(".{LABEL}.{}.tmp", std::process::id()));
    std::fs::write(&staging, text)?;
    std::fs::rename(&staging, path)
}

/// `launchctl`: [`LAUNCHCTL_ENV`] when set, else `/bin/launchctl`.
pub fn launchctl() -> PathBuf {
    std::env::var_os(LAUNCHCTL_ENV)
        .filter(|value| !value.is_empty())
        .map_or_else(|| PathBuf::from("/bin/launchctl"), PathBuf::from)
}

/// The user's launchd domain, `gui/<uid>`.
#[cfg(unix)]
pub fn domain() -> String {
    format!("gui/{}", greenlift_core::procs::uid())
}

/// No launchd here: the CLI refuses before asking.
#[cfg(not(unix))]
pub fn domain() -> String {
    "gui/0".into()
}

/// The `launchctl` argument lists: unload, then load.
pub fn bootout_args(domain: &str) -> Vec<String> {
    vec!["bootout".into(), format!("{domain}/{LABEL}")]
}

pub fn bootstrap_args(domain: &str, plist: &Path) -> Vec<String> {
    vec![
        "bootstrap".into(),
        domain.to_string(),
        plist.to_string_lossy().into_owned(),
    ]
}

/// How long one `launchctl` call may take before it is killed.
pub const LAUNCHCTL_BUDGET: std::time::Duration = std::time::Duration::from_secs(30);

/// Runs `launchctl <args>` with its output captured, killed past
/// [`LAUNCHCTL_BUDGET`] (a `TimedOut` error). The pipes are read once it
/// exits: `bootstrap` and `bootout` print a few lines, far below a pipe's
/// buffer.
pub fn run_launchctl(args: &[String]) -> io::Result<Output> {
    let mut child = Command::new(launchctl())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let deadline = std::time::Instant::now() + LAUNCHCTL_BUDGET;
    loop {
        if child.try_wait()?.is_some() {
            return child.wait_with_output();
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill(); // past its budget; the error below says so
            let _ = child.wait(); // reaping only
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "launchctl gave no answer within {} s",
                    LAUNCHCTL_BUDGET.as_secs()
                ),
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        Job {
            greenlift: PathBuf::from("/usr/local/bin/greenlift"),
            stderr: PathBuf::from("/s/watch/launchd.err"),
            env: vec![
                ("PATH".into(), "/usr/bin:/bin".into()),
                ("GREENLIFT_STATE_DIR".into(), "/s & <t>".into()),
            ],
        }
    }

    #[test]
    fn the_plist_runs_watch_every_minute_and_is_marked_ours() {
        let text = render(&job());
        assert!(text.contains(OWNED_MARK));
        assert!(text.contains("<string>greenlift.programme-watch</string>"));
        assert!(text.contains(
            "    <string>/usr/local/bin/greenlift</string>\n    <string>programme</string>\n    <string>tick</string>\n"
        ));
        assert!(text.contains("<key>StartInterval</key>\n  <integer>60</integer>"));
        assert!(text.contains("<key>AbandonProcessGroup</key>\n  <true/>"));
        assert!(text.contains("<key>ProcessType</key>\n  <string>Standard</string>"));
        assert!(text.contains("<key>StandardOutPath</key>\n  <string>/dev/null</string>"));
        assert!(text.contains("<string>/s/watch/launchd.err</string>"));
        assert!(text.contains("<key>PATH</key>\n    <string>/usr/bin:/bin</string>"));
        assert!(
            text.contains("<string>/s &amp; &lt;t&gt;</string>"),
            "{text}"
        );
        assert_eq!(
            job().command_line(),
            "/usr/local/bin/greenlift programme tick"
        );
        let plutil = Path::new("/usr/bin/plutil");
        if plutil.exists() {
            let dir = greenlift_core::test_support::temp_dir("watcher-plist");
            let path = dir.join("job.plist");
            std::fs::write(&path, &text).unwrap();
            let lint = Command::new(plutil)
                .arg("-lint")
                .arg(&path)
                .output()
                .unwrap();
            assert!(
                lint.status.success(),
                "{}",
                String::from_utf8_lossy(&lint.stdout)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_job_names_a_greenlift_outside_the_cellar() {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("watcher-greenlift");
        let cellar = dir.join("Cellar").join("greenlift").join("1.0").join("bin");
        let stable = dir.join("bin");
        for bin in [&cellar, &stable] {
            std::fs::create_dir_all(bin).unwrap();
            let file = bin.join("greenlift");
            std::fs::write(&file, "").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::join_paths([&cellar, &stable]).unwrap();
        assert_eq!(
            choose_greenlift(Some(&path), None),
            Ok(stable.join("greenlift"))
        );
        let only_cellar = std::env::join_paths([&cellar]).unwrap();
        assert_eq!(
            choose_greenlift(
                Some(&only_cellar),
                Some(PathBuf::from("/w/target/debug/greenlift"))
            ),
            Ok(PathBuf::from("/w/target/debug/greenlift"))
        );
        let refused = choose_greenlift(Some(&only_cellar), Some(cellar.join("greenlift")));
        assert!(refused.unwrap_err().contains("Cellar"));
    }

    #[test]
    fn only_a_marked_file_is_ours() {
        let dir = greenlift_core::test_support::temp_dir("watcher-present");
        let path = plist_path(&dir);
        assert_eq!(present(&path), Present::Missing);
        write(&path, &render(&job())).unwrap();
        assert!(matches!(present(&path), Present::Ours(_)));
        std::fs::write(&path, "<plist/>").unwrap();
        assert_eq!(present(&path), Present::Foreign);
        assert_eq!(
            bootstrap_args("gui/501", &path)[..2],
            ["bootstrap".to_string(), "gui/501".to_string()]
        );
        assert_eq!(
            bootout_args("gui/501"),
            ["bootout", "gui/501/greenlift.programme-watch"]
        );
    }
}
