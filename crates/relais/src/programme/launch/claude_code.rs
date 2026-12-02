//! The Claude Code launcher: the one [`Launcher`] that spawns a process.
//! It runs `claude -p` (or the program `RELAIS_LAUNCHER` names) in its own
//! session, with stdout in the launch's result file.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use super::{
    is_identity_variable, Ended, Launch, Launcher, Running, CLAUDE_PROGRAM, DRIVER_ENV,
    LAUNCHER_ENV,
};

/// The Claude Code launcher: `<program> -p <brief> --session-id <id>
/// --output-format json`, in its own session and process group, so a
/// launcher that is killed leaves the ticket running, with stdout in the
/// launch's result file.
pub struct ClaudeCode {
    program: PathBuf,
}

impl ClaudeCode {
    /// `claude`, or the program [`LAUNCHER_ENV`] names.
    pub fn from_environment() -> Self {
        let program = std::env::var_os(LAUNCHER_ENV)
            .filter(|value| !value.is_empty())
            .map_or_else(|| PathBuf::from(CLAUDE_PROGRAM), PathBuf::from);
        Self { program }
    }

    fn command(&self, launch: &Launch, stdout: File) -> Command {
        let mut command = Command::new(&self.program);
        command
            .arg("-p")
            .arg(&launch.brief)
            .args(["--session-id", &launch.session])
            .args(["--output-format", "json"])
            .args(["--permission-mode", &launch.permission_mode])
            .args(["-n", &launch.name]);
        if let Some(model) = &launch.model {
            command.args(["--model", model]);
        }
        for (name, _) in std::env::vars_os() {
            if is_identity_variable(&name) {
                command.env_remove(&name);
            }
        }
        command
            .env("RELAIS_SESSION_ID", &launch.session)
            .env(DRIVER_ENV, &launch.driver)
            .current_dir(&launch.cwd)
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(Stdio::inherit());
        greenlift_core::procs::own_session(command)
    }
}

impl Launcher for ClaudeCode {
    fn start(&self, launch: &Launch) -> io::Result<Box<dyn Running>> {
        let stdout = create_result_file(&launch.result_file)?;
        let child = self.command(launch, stdout).spawn()?;
        Ok(Box::new(ChildSession(child)))
    }

    fn describe(&self) -> String {
        self.program.display().to_string()
    }
}

struct ChildSession(Child);

impl Running for ChildSession {
    fn try_end(&mut self) -> io::Result<Option<Ended>> {
        Ok(self.0.try_wait()?.map(|status| Ended {
            exit: exit_of(status),
        }))
    }

    fn pid(&self) -> Option<u32> {
        Some(self.0.id())
    }
}

fn exit_of(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    -1
}

/// The result file, readable by its owner only, in a directory only its
/// owner can list: it holds the session's whole final answer.
fn create_result_file(path: &Path) -> io::Result<File> {
    let mut dir = std::fs::DirBuilder::new();
    dir.recursive(true);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        dir.mode(0o700);
        options.mode(0o600);
    }
    if let Some(parent) = path.parent() {
        dir.create(parent)?;
    }
    options.open(path)
}
