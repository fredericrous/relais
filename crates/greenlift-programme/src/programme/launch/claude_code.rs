//! The Claude Code launcher: the one [`Launcher`] that spawns a process.
//! It runs `claude -p` (or the program `GREENLIFT_LAUNCHER` names) in its own
//! session, with stdout in the launch's result file.
//!
//! On Unix the session is detached from the launcher's process tree: a
//! short-lived `sh` starts it in the background and exits, so the session's
//! parent becomes init. Claude Code's `TaskStop` kills a background call's
//! whole tree, own process group or not (measured 2026-12-02, drive-only
//! t11), and a driver stops its launch calls before it clears.

#[cfg(not(unix))]
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
#[cfg(not(unix))]
use std::process::Child;
use std::process::{Command, Stdio};

#[cfg(unix)]
use super::record;
use super::{
    is_identity_variable, Ended, Launch, Launcher, Running, CLAUDE_PROGRAM, DRIVER_ENV,
    LAUNCHER_ENV,
};

/// The detaching shell: `sh -c DETACH greenlift-launch <out> <err> <exit>
/// <program> <args…>`. A subshell starts the program with stdout in `<out>`
/// and stderr in `<err>`, prints its pid, lets go of the pipe, waits for it
/// and writes its exit status to `<exit>`; the outer shell does not wait, so
/// the subshell and the program are reparented to init.
#[cfg(unix)]
const DETACH: &str = r#"out=$1 err=$2 code=$3; shift 3
( "$@" >"$out" 2>"$err" </dev/null & c=$!
  echo "$c"; exec >/dev/null 2>&1
  wait "$c"; echo $? >"$code" ) </dev/null &"#;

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

    /// `program` instead of `claude`, whatever [`LAUNCHER_ENV`] says.
    pub fn at(program: PathBuf) -> Self {
        Self { program }
    }

    /// The program and its arguments, run through [`DETACH`] on Unix.
    fn session_args(&self, launch: &Launch) -> Vec<std::ffi::OsString> {
        let mut args: Vec<std::ffi::OsString> = vec![self.program.clone().into_os_string()];
        for arg in [
            "-p",
            &launch.brief,
            "--session-id",
            &launch.session,
            "--output-format",
            "json",
            "--permission-mode",
            &launch.permission_mode,
            "-n",
            &launch.name,
        ] {
            args.push(arg.into());
        }
        if let Some(model) = &launch.model {
            args.push("--model".into());
            args.push(model.into());
        }
        args
    }

    /// `command` with the session's environment and directory.
    fn with_environment(launch: &Launch, command: Command) -> Command {
        let mut command = strip_inherited(command);
        match &launch.budget_cap {
            Some(cap) => command.env(crate::programme::budget::CAP_ENV, cap),
            None => command.env_remove(crate::programme::budget::CAP_ENV),
        };
        if let Some(grant) = &launch.grant {
            command.env(crate::programme::drive::GRANT_ENV, grant);
        }
        command
            .env("GREENLIFT_SESSION_ID", &launch.session)
            .env(DRIVER_ENV, &launch.driver)
            .current_dir(&launch.cwd)
            .stdin(Stdio::null());
        command
    }

    #[cfg(not(unix))]
    fn command(&self, launch: &Launch, stdout: File) -> Command {
        let args = self.session_args(launch);
        let mut program = Command::new(&args[0]);
        program.args(&args[1..]);
        let mut command = Self::with_environment(launch, program);
        command.stdout(stdout).stderr(Stdio::inherit());
        greenlift_core::procs::own_session(command)
    }

    #[cfg(unix)]
    fn detached(&self, launch: &Launch) -> io::Result<Box<dyn Running>> {
        let launches = launch
            .result_file
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let err_file = record::err_path(launches, &launch.session);
        let exit_file = record::exit_path(launches, &launch.session);
        let pid = self.spawn_detached(
            [&launch.result_file, &err_file, &exit_file],
            self.session_args(launch),
            |shell| Self::with_environment(launch, shell),
        )?;
        Ok(Box::new(DetachedSession {
            pid,
            started: greenlift_core::procs::start_time(pid),
            since: std::time::Instant::now(),
            exit_file,
        }))
    }
    /// Runs `args` through [`DETACH`], with stdout, stderr and the exit
    /// status in `files`, each created owner-only first; returns the pid the
    /// detaching shell printed.
    #[cfg(unix)]
    fn spawn_detached(
        &self,
        files: [&Path; 3],
        args: Vec<std::ffi::OsString>,
        environment: impl FnOnce(Command) -> Command,
    ) -> io::Result<u32> {
        use std::io::Read;
        // The shell would start a missing program and report 127 later;
        // a program that cannot run is a failed start, before anything runs.
        executable(&self.program)?;
        // Created here, owner-only; the shell's `>` keeps each mode.
        for file in files {
            drop(create_result_file(file)?);
        }
        let mut shell = Command::new("/bin/sh");
        shell
            .arg("-c")
            .arg(DETACH)
            .arg("greenlift-launch")
            .args(files)
            .args(args);
        let mut command = environment(shell);
        command.stdout(Stdio::piped()).stderr(Stdio::inherit());
        let mut shell = greenlift_core::procs::own_session(command).spawn()?;
        let mut printed = String::new();
        if let Some(mut out) = shell.stdout.take() {
            out.read_to_string(&mut printed)?;
        }
        let status = shell.wait()?;
        printed.trim().parse().map_err(|_| {
            io::Error::other(format!(
                "the detaching shell printed no pid (exit {}): {printed:?}",
                exit_of(status)
            ))
        })
    }

    /// Resumes an existing session detached, as a launch is started (drive-only
    /// t22): `<program> -p <prompt> --resume <session> --output-format json
    /// --permission-mode <mode>`, in `resume.cwd`, stdin `/dev/null`, the
    /// caller's identity variables removed and `GREENLIFT_SESSION_ID` set to the
    /// session. No `--session-id` and no `-n`: the session keeps its id and
    /// its name. Returns the session's pid.
    #[cfg(unix)]
    fn resume_detached(&self, resume: &Resume) -> io::Result<u32> {
        let args = resume_argv(&self.program, resume);
        let files = resume.files();
        self.spawn_detached([&files[0], &files[1], &files[2]], args, |command| {
            Self::with_resume_environment(resume, command)
        })
    }

    /// `command` with the resumed session's environment and directory.
    #[cfg(unix)]
    fn with_resume_environment(resume: &Resume, command: Command) -> Command {
        let mut command = strip_inherited(command);
        command
            .env("GREENLIFT_SESSION_ID", &resume.session)
            .current_dir(&resume.cwd)
            .stdin(Stdio::null());
        command
    }

    /// A resume is a detached session; elsewhere it is not supported yet.
    #[cfg(not(unix))]
    fn resume_detached(&self, _resume: &Resume) -> io::Result<u32> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "resuming a session detached is Unix only",
        ))
    }
}

/// The argv of a detached resume: `claude -p <prompt> --resume <session>
/// --output-format json --permission-mode <mode>`, and `--model <model>`
/// when the budget moves the driver (fleet-orchestrator t28).
#[cfg(unix)]
fn resume_argv(program: &Path, resume: &Resume) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = vec![program.as_os_str().to_owned()];
    for arg in [
        "-p",
        &resume.prompt,
        "--resume",
        &resume.session,
        "--output-format",
        "json",
        "--permission-mode",
        &resume.permission_mode,
    ] {
        args.push(arg.into());
    }
    if let Some(model) = &resume.model {
        args.push("--model".into());
        args.push(model.into());
    }
    args
}

/// What [`ClaudeCode::resume`] resumes, and where its output goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resume {
    pub session: String,
    pub cwd: PathBuf,
    pub prompt: String,
    pub permission_mode: String,
    /// `<dir>/<session>-<unix secs>`: `.json` is stdout, `.err` stderr and
    /// `.exit` the exit status.
    pub output_stem: PathBuf,
    /// `--model`: the cheaper model a budget downshift resumes a driver on
    /// (t28); `None` keeps the session's own.
    pub model: Option<String>,
}

impl Resume {
    /// The stdout, stderr and exit-status files.
    pub fn files(&self) -> [PathBuf; 3] {
        ["json", "err", "exit"].map(|ext| self.output_stem.with_extension(ext))
    }
}

impl super::Resumer for ClaudeCode {
    fn resume(&self, resume: &Resume) -> io::Result<u32> {
        self.resume_detached(resume)
    }
}

impl Launcher for ClaudeCode {
    #[cfg(unix)]
    fn start(&self, launch: &Launch) -> io::Result<Box<dyn Running>> {
        self.detached(launch)
    }

    #[cfg(not(unix))]
    fn start(&self, launch: &Launch) -> io::Result<Box<dyn Running>> {
        let stdout = create_result_file(&launch.result_file)?;
        let child = self.command(launch, stdout).spawn()?;
        Ok(Box::new(ChildSession(child)))
    }

    fn describe(&self) -> String {
        self.program.display().to_string()
    }

    fn can_spawn(&self) -> bool {
        #[cfg(unix)]
        return executable(&self.program).is_ok();
        #[cfg(not(unix))]
        return self.program.is_file();
    }
}

/// `program` as `exec` would find it: a path, or a name on `PATH`, that is
/// an executable file. `NotFound` otherwise.
#[cfg(unix)]
fn executable(program: &Path) -> io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let runs = |path: &Path| {
        std::fs::metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    let found = if program.components().count() > 1 || program.is_absolute() {
        runs(program).then(|| program.to_path_buf())
    } else {
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(program))
                .find(|candidate| runs(candidate))
        })
    };
    found.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("{}: no such executable", program.display()),
        )
    })
}

/// A session reparented to init: not this process's child, so it is
/// watched by its pid and start time, and its exit status read from the
/// file the detaching shell writes.
#[cfg(unix)]
struct DetachedSession {
    pid: u32,
    started: Option<String>,
    /// When it was started: with no start token, its pid is believed for
    /// [`record::UNTOKENED_LIFE_SECS`] only, as `launches` believes it.
    since: std::time::Instant,
    exit_file: PathBuf,
}

#[cfg(unix)]
impl Running for DetachedSession {
    fn try_end(&mut self) -> io::Result<Option<Ended>> {
        if let Some(exit) = record::read_exit(&self.exit_file) {
            return Ok(Some(Ended { exit: Some(exit) }));
        }
        let believed = self.started.is_some()
            || self.since.elapsed().as_secs() < record::UNTOKENED_LIFE_SECS.unsigned_abs();
        if believed && greenlift_core::procs::same_process(self.pid, self.started.as_deref()) {
            return Ok(None);
        }
        // Gone: the shell writes the status a moment after the exit.
        for _ in 0..10 {
            if let Some(exit) = record::read_exit(&self.exit_file) {
                return Ok(Some(Ended { exit: Some(exit) }));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Ok(Some(Ended { exit: None }))
    }

    fn pid(&self) -> Option<u32> {
        Some(self.pid)
    }
}

#[cfg(not(unix))]
struct ChildSession(Child);

#[cfg(not(unix))]
impl Running for ChildSession {
    fn try_end(&mut self) -> io::Result<Option<Ended>> {
        Ok(self.0.try_wait()?.map(|status| Ended {
            exit: Some(exit_of(status)),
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
fn create_result_file(path: &Path) -> io::Result<std::fs::File> {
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

/// What a spawned or resumed session never inherits from the caller: its
/// identity variables, and the drive pass's proof of itself (a ticket session
/// is not a pass).
fn strip_inherited(mut command: Command) -> Command {
    for (name, _) in std::env::vars_os() {
        if is_identity_variable(&name) {
            command.env_remove(&name);
        }
    }
    command.env_remove(crate::programme::drive::PASS_ENV);
    command.env_remove(crate::programme::drive::GRANT_ENV);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn resume_on(model: Option<&str>) -> Resume {
        Resume {
            session: "s-1".into(),
            cwd: PathBuf::from("/tmp"),
            prompt: "resume".into(),
            permission_mode: "auto".into(),
            output_stem: PathBuf::from("/tmp/s-1"),
            model: model.map(str::to_string),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_resume_names_the_model_only_when_the_budget_moves_it() {
        let program = Path::new("claude");
        let plain = resume_argv(program, &resume_on(None));
        assert!(!plain.iter().any(|arg| arg == "--model"), "{plain:?}");
        let moved = resume_argv(program, &resume_on(Some("sonnet")));
        let at = moved
            .iter()
            .position(|arg| arg == "--model")
            .expect("--model");
        assert_eq!(moved[at + 1], "sonnet");
    }

    #[test]
    fn a_launched_session_never_inherits_the_pass_proof() {
        let launch = Launch {
            session: "s-1".into(),
            driver: "d-1".into(),
            name: "p/t1".into(),
            cwd: PathBuf::from("/tmp"),
            brief: String::new(),
            model: None,
            budget_cap: None,
            permission_mode: "auto".into(),
            result_file: PathBuf::from("/tmp/s-1.json"),
            grant: None,
        };
        let launched = ClaudeCode::with_environment(&launch, Command::new("claude"));
        #[cfg(unix)]
        let resumed = ClaudeCode::with_resume_environment(&resume_on(None), Command::new("claude"));
        #[cfg(unix)]
        let commands = [&launched, &resumed];
        #[cfg(not(unix))]
        let commands = [&launched];
        for command in commands {
            let removed = command
                .get_envs()
                .any(|(name, value)| name == crate::programme::drive::PASS_ENV && value.is_none());
            assert!(
                removed,
                "GREENLIFT_DRIVE_PASS must be removed from the session"
            );
            let grant_removed = command
                .get_envs()
                .any(|(name, value)| name == crate::programme::drive::GRANT_ENV && value.is_none());
            assert!(grant_removed, "GREENLIFT_DRIVE_GRANT must be removed");
        }
    }

    #[test]
    fn an_event_run_carries_its_grant_and_a_ticket_session_none() {
        let mut launch = Launch {
            session: "s-1".into(),
            driver: "d-1".into(),
            name: "p/ended".into(),
            cwd: PathBuf::from("/tmp"),
            brief: String::new(),
            model: None,
            budget_cap: None,
            permission_mode: "auto".into(),
            result_file: PathBuf::from("/tmp/s-1.json"),
            grant: Some("p/t1".into()),
        };
        let granted = ClaudeCode::with_environment(&launch, Command::new("claude"));
        let value = granted
            .get_envs()
            .find(|(name, _)| *name == crate::programme::drive::GRANT_ENV)
            .and_then(|(_, value)| value);
        assert_eq!(value, Some(std::ffi::OsStr::new("p/t1")));
        launch.grant = None;
        let plain = ClaudeCode::with_environment(&launch, Command::new("claude"));
        assert!(plain
            .get_envs()
            .any(|(name, value)| name == crate::programme::drive::GRANT_ENV && value.is_none()));
    }
}
