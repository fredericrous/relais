//! Release acceptance scenarios (SPEC §14, §21, §23) through the real
//! binary: a temporary repository, a fake `claude` that behaves by model
//! and prompt, an isolated state directory, and the CLI as the user
//! would call it. The library-level tests exercise the same paths with
//! mock backends; these prove the wiring — config files, trust grants,
//! the lazily started coordinator, exit codes and artifacts.
//!
//! Unix only: every scenario here drives the fake `claude`, which is a
//! `sh` script. The ones that need no worker — `init`, `install`,
//! `uninstall`, `doctor`, a blocked `plan`, `coordinator status` with
//! no daemon, and the exit-code table — are in `portable_scenarios.rs`
//! and run on Windows too, along with the library-level tests.
#![cfg(unix)]

use crate::common;
use crate::fake_bin;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use greenlift_core::test_support::short_temp_dir;
use greenlift_policy::policy::RepoPolicy;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

/// What the fake agents cost: a native worker is priced from the usage the
/// plugin reports, so the world prices its models so that the fake's 100
/// input and 10 output tokens are the $0.01 its headless result reported.
/// No disk floor: these scenarios run real checks on whatever machine runs
/// the suite, and a full disk there must not hold every one of them in the
/// disk queue. The floor itself is tested with a stubbed probe.
const NO_DISK_FLOOR: &str = "[resources]\nmin_free_bytes = 0\n";

const PRICING: &str = "[pricing]\nversion = \"suite\"\n\n[[pricing.models]]\n\
ids = [\"haiku\", \"sonnet\", \"fable\"]\ninput = 90000000\noutput = 100000000\n\
cache_read = 0\ncache_write_5m = 0\ncache_write_1h = 0\n";

/// One isolated world: repo, state dir, config dir, fake claude. Short
/// paths under /tmp because the coordinator socket lives in the state
/// dir and Unix socket paths are limited to ~100 bytes.
///
/// `_scratch` is the same `Drop` guard `test_support::short_temp_dir`
/// gives the library's own tests — this suite is a separate crate and
/// cannot reach a `pub(crate)` helper, which is why `test_support` is
/// `pub`. `root` stays a plain `PathBuf`, derived from the guard, since
/// the rest of this file joins paths off it throughout.
struct World {
    _scratch: greenlift_core::test_support::TempDir,
    root: PathBuf,
    repo: PathBuf,
    state: PathBuf,
    config: PathBuf,
    claude: PathBuf,
    /// Released only once this world is gone — declared last so it drops
    /// after `_scratch`, which is what actually tears the world down.
    /// Bounding live worlds is what keeps a saturated machine from
    /// failing a candidate that passes (relais#115).
    _permit: std::sync::Arc<common::WorldPermit>,
}

impl World {
    fn new(tag: &str) -> Self {
        // Before any directory or process exists: the point is to bound
        // how many of these are ALIVE, not how many have finished.
        Self::with_permit(tag, std::sync::Arc::new(common::WorldPermit::acquire(1)))
    }

    /// Builds a world under a permit the caller already holds, so a test
    /// with several worlds takes one `acquire(n)` for all of them.
    fn with_permit(tag: &str, permit: std::sync::Arc<common::WorldPermit>) -> Self {
        let scratch = short_temp_dir(&format!("it-{tag}"));
        let root = scratch.to_path_buf();
        let repo = root.join("repo");
        let state = root.join("state");
        let config = root.join("cfg");
        std::fs::create_dir_all(&repo).expect("repo");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::create_dir_all(&config).expect("config");
        let no_hooks = root.join("no-hooks");
        std::fs::create_dir_all(&no_hooks).expect("hooks");
        git(&repo, &["init", "-q"]);
        git(
            &repo,
            &["config", "core.hooksPath", &no_hooks.to_string_lossy()],
        );
        git(&repo, &["config", "user.email", "t@t"]);
        git(&repo, &["config", "user.name", "t"]);
        std::fs::create_dir_all(repo.join("src")).expect("src");
        std::fs::write(repo.join("src/main.rs"), "fn main() {}\n").expect("write");
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "base"]);
        let claude = root.join("claude");
        fake_bin::install_script(&claude, FAKE_CLAUDE);
        Self {
            _scratch: scratch,
            root,
            repo,
            state,
            config,
            claude,
            _permit: permit,
        }
    }

    /// greenlift.toml with the integrations off (this world has no greentopo or
    /// amont on PATH) and a check that is green only once src/main.rs is
    /// gone — the fix-the-failing-state shape the fake worker knows.
    fn write_policy(&self, max_attempts: u32) -> String {
        self.write_policy_with_wall(max_attempts, 120)
    }

    /// `write_policy` for a scenario that needs a run to stop on
    /// `scope_exceeded`: the fake worker's one-line `src/tick-*.txt` would
    /// otherwise be widened by the small-overflow rule (SPEC §8).
    fn write_policy_stopping_on_scope(&self, max_attempts: u32) -> String {
        self.write_policy_with_execution(
            max_attempts,
            120,
            "widen_scope_small_max_files = 0\n",
            "[[verification.profiles.default.commands]]\n\
             argv = [\"sh\", \"-c\", \"test ! -f src/main.rs\"]\n\
             timeout_seconds = 30\n",
        )
    }

    fn write_policy_with_wall(&self, max_attempts: u32, max_wall_seconds: u64) -> String {
        self.write_policy_verifying(
            max_attempts,
            max_wall_seconds,
            "[[verification.profiles.default.commands]]\n\
             argv = [\"sh\", \"-c\", \"test ! -f src/main.rs\"]\n\
             timeout_seconds = 30\n",
        )
    }

    /// A policy whose verification block the scenario writes itself.
    fn write_policy_verifying(
        &self,
        max_attempts: u32,
        max_wall_seconds: u64,
        verification: &str,
    ) -> String {
        self.write_policy_with_execution(max_attempts, max_wall_seconds, "", verification)
    }

    /// `write_policy_verifying` with extra lines in `[execution]`.
    fn write_policy_with_execution(
        &self,
        max_attempts: u32,
        max_wall_seconds: u64,
        extra_execution: &str,
        verification: &str,
    ) -> String {
        let policy = format!(
            r#"schema_version = 1

[models.research]
id = "haiku"

[models.implementation]
id = "sonnet"

[models.escalation]
id = "fable"

[execution]
max_attempts = {max_attempts}
max_repairs_before_escalation = 1
max_wall_seconds = {max_wall_seconds}
{extra_execution}
[integrations]
greentopo = "off"
amont = "off"
amont_agent = "off"

{verification}"#
        );
        std::fs::write(self.repo.join("greenlift.toml"), &policy).expect("policy");
        git(&self.repo, &["add", "greenlift.toml"]);
        git(&self.repo, &["commit", "-q", "-m", "policy"]);
        RepoPolicy::from_toml_str(&policy)
            .expect("valid policy")
            .authority_hash()
    }

    /// A trust grant is bound to the declaration AND to the repository
    /// it was reviewed for, so the key is the pair (P2), and every grant
    /// names its reviewer (P10).
    fn write_machine(&self, authority_hash: &str, extra: &str) {
        let key = greenlift_policy::policy::grant_key(
            authority_hash,
            &greenlift_verify::repo::identity(&self.repo),
        );
        std::fs::write(
            self.config.join("machine.toml"),
            format!(
                "schema_version = 1\n{extra}\n{PRICING}\n{NO_DISK_FLOOR}\n[trust.\"{key}\"]\n                 granted_at = \"2026-09-18\"\nreviewed_by = \"the release suite\"\n"
            ),
        )
        .expect("machine");
    }

    fn write_task(&self, name: &str, review: &str) -> PathBuf {
        self.write_task_for(name, "Remove the obsolete entry point", review)
    }

    /// The objective is what carries a prompt marker to the fake worker.
    fn write_task_for(&self, name: &str, objective: &str, review: &str) -> PathBuf {
        self.write_task_scoped(name, objective, review, &["src/**"])
    }

    fn write_task_scoped(
        &self,
        name: &str,
        objective: &str,
        review: &str,
        write_scope: &[&str],
    ) -> PathBuf {
        let path = self.root.join(name);
        std::fs::write(
            &path,
            serde_json::json!({
                "schema_version": 1,
                "kind": "change",
                "objective": objective,
                "base_ref": "HEAD",
                "write_scope": write_scope,
                "acceptance": ["src/main.rs no longer exists"],
                "verification_profile": "default",
                "review": review,
            })
            .to_string(),
        )
        .expect("task");
        path
    }

    /// A task carrying a read hint, for the scenarios that need `plan`
    /// and `run` to agree on whether it resolves at the base revision.
    fn write_task_with_read_hint(&self, name: &str, review: &str, read_hint: &str) -> PathBuf {
        let path = self.root.join(name);
        std::fs::write(
            &path,
            serde_json::json!({
                "schema_version": 1,
                "kind": "change",
                "objective": "Remove the obsolete entry point",
                "base_ref": "HEAD",
                "write_scope": ["src/**"],
                "read_hints": [read_hint],
                "acceptance": ["src/main.rs no longer exists"],
                "verification_profile": "default",
                "review": review,
            })
            .to_string(),
        )
        .expect("task");
        path
    }

    fn greenlift(&self, args: &[&str]) -> Output {
        self.greenlift_with_env(args, &[])
    }

    /// The same, with extra environment variables set on the CHILD
    /// `greenlift` process only — never `std::env::set_var` on this test
    /// process itself, which is process-global and racy under the
    /// threaded test runner (see `paths::resolve_home`). Used to point a
    /// scenario's `greenlift` subprocess at a fake `amont` on its own PATH
    /// without touching any other test's environment.
    fn greenlift_with_env(&self, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
        // `greenlift run` starts only from the greenlift plugin: the world plays it.
        if args.first() == Some(&"run") {
            return self.plugin().run(args, extra_env);
        }
        self.command(extra_env)
            .args(args)
            .output()
            .expect("greenlift runs")
    }

    /// A `greenlift` command run with a terminal as its stdin and output,
    /// as the person types one: `--actor person` is refused anywhere
    /// else. The pty's output (stdout and stderr together) comes back as
    /// BOTH of the returned streams.
    #[cfg(unix)]
    fn greenlift_on_a_terminal(&self, args: &[&str]) -> Output {
        let inner = self.command(&[]);
        let mut script = Command::new("script");
        if cfg!(target_os = "macos") {
            script.args(["-q", "/dev/null"]).arg(inner.get_program());
            script.args(inner.get_args());
        } else {
            let mut line = vec![inner.get_program().to_string_lossy().into_owned()];
            line.extend(inner.get_args().map(|a| a.to_string_lossy().into_owned()));
            line.extend(args.iter().map(|a| a.to_string()));
            let quoted: Vec<String> = line
                .iter()
                .map(|word| format!("'{}'", word.replace('\'', "'\\''")))
                .collect();
            script.args(["-qec", &quoted.join(" "), "/dev/null"]);
        }
        if cfg!(target_os = "macos") {
            script.args(args);
        }
        if let Some(dir) = inner.get_current_dir() {
            script.current_dir(dir);
        }
        for (key, value) in inner.get_envs() {
            match value {
                Some(value) => script.env(key, value),
                None => script.env_remove(key),
            };
        }
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GREENLIFT_") {
                script.env_remove(&key);
            }
        }
        for (key, value) in inner.get_envs() {
            if let Some(value) = value {
                script.env(key, value);
            }
        }
        let mut output = script
            .stdin(std::process::Stdio::null())
            .output()
            .expect("script runs");
        output.stderr = output.stdout.clone();
        output
    }

    /// A `greenlift` command in this world's environment.
    fn command(&self, extra_env: &[(&str, &str)]) -> Command {
        let mut cmd = common::greenlift(BIN);
        cmd.current_dir(&self.repo)
            .env("GREENLIFT_STATE_DIR", &self.state)
            .env("GREENLIFT_CONFIG_DIR", &self.config)
            .env("GREENLIFT_CLAUDE_BIN", &self.claude)
            .env("GREENLIFT_SESSION_ID", "tab-test")
            // Hermetic: a suite run inside a greenlift worker inherits the
            // plugin's host, which would admit what these tests refuse.
            .env_remove("GREENLIFT_HOST");
        for (key, value) in extra_env {
            cmd.env(key, value);
        }
        cmd
    }

    fn plugin(&self) -> ScriptedPlugin {
        ScriptedPlugin {
            repo: self.repo.clone(),
            state: self.state.clone(),
            config: self.config.clone(),
            claude: self.claude.clone(),
            resolves_to: None,
        }
    }

    fn stop_coordinator(&self) {
        let _ = self.greenlift(&["coordinator", "stop"]);
    }

    fn run_id_of(stdout: &str) -> String {
        stdout
            .lines()
            .find_map(|line| line.strip_prefix("run:"))
            .map(|id| id.trim().to_string())
            .expect("run id line")
    }

    /// How many times the fake harness was launched for a prompt. The
    /// probe calls (`--version`, `--help`) exit before counting.
    fn worker_launches(&self) -> usize {
        std::fs::read_to_string(self.root.join("invocations.log"))
            .map(|log| log.lines().count())
            .unwrap_or(0)
    }

    /// The run's own artifact directory.
    fn run_dir(&self, run_id: &str) -> PathBuf {
        self.state.join("runs").join(run_id)
    }

    /// The run's task worktree — a SIBLING of the artifact directory, so
    /// that nothing the run records is the worker's cwd parent.
    fn worktree(&self, run_id: &str) -> PathBuf {
        self.state.join("worktrees").join(run_id).join("task")
    }

    /// The single run this world has made. Outcomes other than
    /// `accepted` print no run-id line on stdout, and the directory is
    /// the same identity the ledger uses.
    fn only_run_id(&self) -> String {
        let mut ids: Vec<String> = std::fs::read_dir(self.state.join("runs"))
            .expect("runs directory")
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(ids.len(), 1, "exactly one run: {ids:?}");
        ids.pop().expect("one")
    }

    /// Poll a condition until it holds, up to `seconds`. Everything in
    /// this suite that has to wait for another process waits this way: a
    /// fixed sleep is a guess that is either too short on a loaded CI
    /// runner or wasted time on an idle workstation.
    fn poll_until(condition: impl Fn() -> bool, seconds: u64) -> bool {
        for _ in 0..(seconds * 20) {
            if condition() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    /// Wait for a path to appear, up to `seconds`. Used to prove a
    /// worker's background write really happened before asserting that
    /// the candidate does not contain it.
    fn wait_for(path: &Path, seconds: u64) -> bool {
        Self::poll_until(|| path.exists(), seconds)
    }

    /// Wait for a path to go away. The coordinator unlinks its endpoint
    /// on the way out, so this is how a test knows the daemon it asked to
    /// stop has actually stopped.
    fn wait_for_gone(path: &Path, seconds: u64) -> bool {
        Self::poll_until(|| !path.exists(), seconds)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.stop_coordinator();
        // Worktrees registered in the repo point into the state dir;
        // `_scratch`'s own `Drop`, run after this body, removes
        // everything together.
    }
}

/// The greenlift plugin, scripted: what Claude Code does with the protocol
/// lines of a `greenlift run` (SPEC §23, §29). It says hello, answers each
/// `spawn` and `continue` by running the fake harness in the request's
/// directory as the agent, and tells the coordinator through `greenlift native
/// bound` and `stopped` what the agent did and spent.
#[derive(Clone)]
struct ScriptedPlugin {
    repo: PathBuf,
    state: PathBuf,
    config: PathBuf,
    claude: PathBuf,
    /// The model id every agent reports it ran as; `None` reports the alias
    /// it was asked for.
    resolves_to: Option<&'static str>,
}

impl ScriptedPlugin {
    fn command(&self) -> Command {
        let mut cmd = common::greenlift(BIN);
        cmd.current_dir(&self.repo)
            .env("GREENLIFT_STATE_DIR", &self.state)
            .env("GREENLIFT_CONFIG_DIR", &self.config)
            .env("GREENLIFT_CLAUDE_BIN", &self.claude)
            .env("GREENLIFT_SESSION_ID", "tab-test")
            // Hermetic: a suite run inside a greenlift worker inherits the
            // plugin's host, which would admit what these tests refuse.
            .env_remove("GREENLIFT_HOST");
        cmd
    }

    /// One `greenlift native` call, retried as the plugin retries.
    fn native(&self, args: &[&str], stdin: &str) {
        use std::io::Write;
        for _ in 0..20 {
            let mut child = self
                .command()
                .arg("native")
                .args(args)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("greenlift native");
            let mut input = child.stdin.take().expect("stdin");
            // The call may exit before reading a payload it does not use.
            input.write_all(stdin.as_bytes()).ok();
            drop(input);
            if child.wait().expect("native").success() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    /// The agent: the fake harness, run in `cwd` with the prompt on stdin.
    fn agent(
        &self,
        groups: &std::sync::Mutex<Vec<u32>>,
        cwd: &Path,
        model: &str,
        prompt: &str,
    ) -> serde_json::Value {
        use std::io::Write;
        use std::os::unix::process::CommandExt;
        let mut child = Command::new(&self.claude)
            .args(["-p", "--model", model, "--output-format", "json"])
            .current_dir(cwd)
            .process_group(0)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("the fake harness");
        groups.lock().expect("groups").push(child.id());
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(prompt.as_bytes())
            .expect("prompt");
        let pgid = child.id();
        let out = child.wait_with_output().expect("agent output");
        // An agent that has answered is over, background work included:
        // its group goes now, not when the whole run ends, so a load that
        // slows the run cannot let a late write land.
        // Through the library, as greenlift itself does: one kill path, no
        // dependence on how a platform's kill(1) parses a negative operand.
        let _ = greenlift_core::procs::kill_group(pgid);
        // Reaped and killed: the pid may be reused, so the end-of-run sweep
        // must not signal this group again.
        groups
            .lock()
            .expect("groups")
            .retain(|group| *group != pgid);
        text(&out.stdout)
            .lines()
            .rev()
            .find_map(|line| serde_json::from_str(line).ok())
            .unwrap_or(serde_json::Value::Null)
    }

    /// Bind the agent, then report how its run ended.
    fn report(&self, dispatch: &str, agent: &str, model: &str, result: &serde_json::Value) {
        self.native(&["bound", "--dispatch", dispatch, "--agent", agent], "");
        let usage = &result["usage"];
        let status = if result.is_null() {
            "killed"
        } else {
            "completed"
        };
        let payload = serde_json::json!({
            "agent": agent,
            "status": status,
            "usage": {
                "input_tokens": usage["input_tokens"],
                "output_tokens": usage["output_tokens"],
                "cache_read_input_tokens": 0,
                "cache_creation_input_tokens": 0,
                "model": self.resolves_to.unwrap_or(model),
            },
            "answer": result["result"],
        });
        self.native(&["stopped", "--dispatch", dispatch], &payload.to_string());
    }

    /// Run `greenlift run` as the plugin would. A caller that asked for
    /// `--protocol` gets the protocol lines as stdout; any other gets the
    /// human lines the run's own stdout used to hold.
    fn run(&self, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
        use std::io::{BufRead, Read};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};
        self.native(&["hello", "--session", "tab-test"], "");
        let ends = Arc::new(AtomicBool::new(false));
        let hello = {
            let (plugin, ends) = (self.clone(), Arc::clone(&ends));
            std::thread::spawn(move || {
                // The plugin says hello every 30 s; a run lapses at 60.
                let mut waited = 0;
                while !ends.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    waited += 1;
                    if waited == 100 {
                        waited = 0;
                        plugin.native(&["hello", "--session", "tab-test"], "");
                    }
                }
            })
        };
        let wants_protocol = args.contains(&"--protocol");
        let mut cmd = self.command();
        cmd.args(args).env("GREENLIFT_HOST", "claude-code-mod");
        for (key, value) in extra_env {
            cmd.env(key, value);
        }
        if !wants_protocol {
            cmd.arg("--protocol");
        }
        let mut child = cmd
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("greenlift run");
        let mut stderr_pipe = child.stderr.take().expect("stderr");
        let stderr_reader = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stderr_pipe.read_to_end(&mut bytes).ok();
            bytes
        });
        let groups = Arc::new(Mutex::new(Vec::<u32>::new()));
        let mut agents = std::collections::BTreeMap::<String, (PathBuf, String)>::new();
        let mut workers = Vec::new();
        let mut protocol = String::new();
        for line in std::io::BufReader::new(child.stdout.take().expect("stdout")).lines() {
            let line = line.expect("a line");
            protocol.push_str(&line);
            protocol.push('\n');
            let Ok(request) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            let field = |key: &str| request[key].as_str().unwrap_or_default().to_string();
            let (dispatch, agent, cwd, model, prompt) = match field("greenlift").as_str() {
                "spawn" => {
                    let agent = format!("ag{}", agents.len() + 1);
                    let (cwd, model) = (PathBuf::from(field("cwd")), field("model"));
                    agents.insert(agent.clone(), (cwd.clone(), model.clone()));
                    (field("dispatch"), agent, cwd, model, field("prompt"))
                }
                "continue" => {
                    let agent = field("agent");
                    let (cwd, model) = agents.get(&agent).cloned().expect("a known agent");
                    (field("dispatch"), agent, cwd, model, field("message"))
                }
                _ => continue,
            };
            let (plugin, groups) = (self.clone(), Arc::clone(&groups));
            workers.push(std::thread::spawn(move || {
                let result = plugin.agent(&groups, &cwd, &model, &prompt);
                plugin.report(&dispatch, &agent, &model, &result);
            }));
        }
        let status = child.wait().expect("greenlift run ends");
        ends.store(true, Ordering::SeqCst);
        // An agent the run gave up on (a wall clock, a cancel) is killed.
        for group in groups.lock().expect("groups").iter() {
            let _ = greenlift_core::procs::kill_group(*group);
        }
        for worker in workers {
            worker.join().expect("agent thread");
        }
        hello.join().expect("hello thread");
        let stderr = stderr_reader.join().expect("stderr reader");
        let stdout = if wants_protocol {
            protocol.into_bytes()
        } else {
            text(&stderr)
                .lines()
                .filter(|line| {
                    ["accepted:", "receipt:", "patch:", "cost:", "run:"]
                        .iter()
                        .any(|prefix| line.starts_with(prefix))
                })
                .map(|line| format!("{line}\n"))
                .collect::<String>()
                .into_bytes()
        };
        Output {
            status,
            stdout,
            stderr,
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

/// The fake harness: answers --version/--help like Claude Code, and on
/// `-p` reads the prompt from stdin and acts by model and prompt.
/// sonnet churns (a new file each time, never the fix); fable fixes;
/// the reviewer answers FINDINGS: none. Usage is reported as Claude Code
/// does, so cost accounting is actual.
///
/// Prompt markers select misbehaviour, so one script covers every
/// scenario: "blockage-please" claims blockage; "sleep-please" outlives
/// the run's wall clock and is killed; "tests-only-please" writes only
/// `tests/extra_test.rs`; "report-please" answers and writes nothing;
/// "policy-edit-please" edits the
/// repository's own `greenlift.toml`; "late-write-please" writes a file in
/// the background AFTER printing its terminal result.
///
/// Every `-p` launch appends a line to `invocations.log`, which is how a
/// scenario proves that no second worker was started.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
case "$1" in
  --version) echo "2.1.291 (fake-claude)"; exit 0 ;;
  --help) echo "usage: claude -p --model <model> --effort <level> --output-format <format> --max-budget-usd <amount> --disallowed-tools <tools...> --settings <file-or-json>"; exit 0 ;;
  plugin) echo "[]"; exit 0 ;;
esac
here=$(dirname "$0")
printf '%s\n' "$@" > "$here/argv-last.log"
echo launch >> "$here/invocations.log"
prompt=$(cat)
model=""
while [ $# -gt 0 ]; do
  case "$1" in
    --model) model="$2"; shift ;;
  esac
  shift
done
if printf '%s' "$prompt" | grep -q "semantic reviewer"; then
  printf '{"result":"looked at it\\nFINDINGS: none","session_id":"rev-1","total_cost_usd":0.002,"modelUsage":{"%s":{"outputTokens":2}},"permission_denials":[],"usage":{"input_tokens":10,"output_tokens":2}}\n' "$model"
  exit 0
fi
if printf '%s' "$prompt" | grep -q "blockage-please"; then
  printf '{"result":"greenlift-blocked: the vendored crate is missing","session_id":"w-b","total_cost_usd":0.001,"modelUsage":{"%s":{"outputTokens":2}},"permission_denials":[],"usage":{"input_tokens":10,"output_tokens":2}}\n' "$model"
  exit 0
fi
if printf '%s' "$prompt" | grep -q "sleep-please"; then
  # Outlive the run's wall clock: the runner kills the process group and
  # the attempt has no terminal result.
  sleep 60
  exit 0
fi
if printf '%s' "$prompt" | grep -q "policy-edit-please"; then
  printf '\n[execution]\nmax_attempts = 99\n' >> greenlift.toml
  rm -f src/main.rs
  printf '{"result":"DONE","session_id":"w-p","total_cost_usd":0.01,"modelUsage":{"%s":{"outputTokens":10}},"permission_denials":[],"usage":{"input_tokens":100,"output_tokens":10}}\n' "$model"
  exit 0
fi
if printf '%s' "$prompt" | grep -q "late-write-please"; then
  # stdout is redirected away so the pipe closes when this script exits:
  # otherwise the runner would still be reading it when the write lands.
  # The marker is written OUTSIDE the worktree and after the attempted
  # write, so the scenario can prove the background write really ran
  # even when the accepted run has already released the worktree.
  ( sleep 2; echo late > src/late.txt; echo done > "$here/late-write.log" ) >/dev/null 2>&1 &
  rm -f src/main.rs
  printf '{"result":"DONE","session_id":"w-l","total_cost_usd":0.01,"modelUsage":{"%s":{"outputTokens":10}},"permission_denials":[],"usage":{"input_tokens":100,"output_tokens":10}}\n' "$model"
  exit 0
fi
if printf '%s' "$prompt" | grep -q "report-please"; then
  # An inspection's worker: it answers and writes nothing.
  printf '{"result":"the entry point is src/main.rs","session_id":"w-r","total_cost_usd":0.01,"modelUsage":{"%s":{"outputTokens":10}},"permission_denials":[],"usage":{"input_tokens":100,"output_tokens":10}}\n' "$model"
  exit 0
fi
if printf '%s' "$prompt" | grep -q "tests-only-please"; then
  mkdir -p tests
  echo "// extra" > tests/extra_test.rs
  printf '{"result":"DONE","session_id":"w-t","total_cost_usd":0.01,"modelUsage":{"%s":{"outputTokens":10}},"permission_denials":[],"usage":{"input_tokens":100,"output_tokens":10}}\n' "$model"
  exit 0
fi
if printf '%s' "$prompt" | grep -q "an easy one"; then
  rm -f src/main.rs
else
  case "$model" in
    fable) rm -f src/main.rs ;;
    *) echo churn > "src/tick-$$-$(date +%s%N).txt" ;;
  esac
fi
printf '{"result":"DONE","session_id":"w-1","total_cost_usd":0.01,"modelUsage":{"%s":{"outputTokens":10}},"permission_denials":[],"usage":{"input_tokens":100,"output_tokens":10}}\n' "$model"
"#;

// Two worlds' fakes are one already-run inode, so neither pays macOS's
// first-exec check inside greenlift's 30 s `claude --version` probe.
#[test]
fn every_worlds_fake_claude_is_the_one_warmed_inode() {
    let permit = std::sync::Arc::new(common::WorldPermit::acquire(2));
    use std::os::unix::fs::MetadataExt;
    let a = World::with_permit("ino-a", permit.clone());
    let b = World::with_permit("ino-b", permit.clone());
    // A hard link cannot cross filesystems: where the worlds' directory is not
    // on the one holding the shared copy (a gate pod keeps `TMPDIR` on a
    // volume beside `target/`), `install_script` writes a copy per world, as
    // it documents, and there is no shared inode to assert.
    let fake_bins = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("fake-bins");
    let can_link = |world: &std::path::Path| {
        let probe = world.with_file_name("link-probe");
        let linked = std::fs::read_dir(&fake_bins)
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| std::fs::hard_link(entry.path(), &probe).is_ok());
        let _ = std::fs::remove_file(&probe);
        linked
    };
    if !can_link(&a.claude) || !can_link(&b.claude) {
        eprintln!("every_worlds_fake_claude_is_the_one_warmed_inode skipped: no hard link from the shared fakes into a world here");
        return;
    }
    let meta_a = std::fs::metadata(&a.claude).expect("meta a");
    let meta_b = std::fs::metadata(&b.claude).expect("meta b");
    assert_eq!(
        (meta_a.dev(), meta_a.ino()),
        (meta_b.dev(), meta_b.ino()),
        "each world wrote its own fake"
    );
    assert!(meta_a.nlink() >= 3, "shared copy plus two worlds");
}

// SPEC §14: a bounded change routes to the configured model, passes
// required verification and produces a receipt bound to the candidate.
// SPEC §23: the coordinator starts lazily and the run is managed.
#[test]
fn bounded_change_end_to_end_with_receipt_status_explain_report_and_feedback() {
    let world = World::new("e2e");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    // Escalation is what fixes it here; make the route start there so a
    // single attempt suffices: risk floor on src/**.
    let policy_extra = r#"
[[risk]]
paths = ["src/**"]
minimum_tier = "escalation"
"#;
    let mut policy = std::fs::read_to_string(world.repo.join("greenlift.toml")).expect("read");
    policy.push_str(policy_extra);
    std::fs::write(world.repo.join("greenlift.toml"), &policy).expect("write");
    git(&world.repo, &["commit", "-q", "-am", "risk"]);
    let hash = RepoPolicy::from_toml_str(&policy)
        .expect("policy")
        .authority_hash();
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "required");

    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    assert_eq!(plan.status.code(), Some(0), "{}", text(&plan.stderr));
    assert!(
        text(&plan.stdout).contains("route: escalation / fable"),
        "{}",
        text(&plan.stdout)
    );

    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stdout = text(&run.stdout);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{stdout}\n{}",
        text(&run.stderr)
    );
    assert!(stdout.starts_with("accepted: "), "{stdout}");
    let run_id = World::run_id_of(&stdout);
    let run_dir = world.state.join("runs").join(&run_id);
    let receipt: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(run_dir.join("receipt.json")).expect("receipt"),
    )
    .expect("json");
    assert_eq!(receipt["run_id"], run_id);
    assert_eq!(receipt["attempts"], 1);
    assert_eq!(receipt["models_used"], serde_json::json!(["fable"]));
    // A native worker is priced from the usage the plugin reports.
    assert_eq!(receipt["cost_completeness"], "estimated");
    assert!(run_dir.join("candidate-1.patch").exists());
    // Each review dispatch keeps its own answer, `review-<candidate>.<dispatch>.txt`.
    let reviews = std::fs::read_dir(&run_dir)
        .expect("run dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("review-") && name.ends_with(".txt"))
        .count();
    assert_eq!(
        reviews,
        1,
        "one review answer file in {}",
        run_dir.display()
    );
    // The candidate the receipt names is a real commit in the repo.
    let candidate = receipt["candidate_sha"].as_str().unwrap();
    git(&world.repo, &["cat-file", "-e", candidate]);
    // The user's checkout is untouched (SPEC §8).
    assert!(world.repo.join("src/main.rs").exists());

    let status = world.greenlift(&["status", &run_id]);
    assert!(
        text(&status.stdout).contains("accepted"),
        "{}",
        text(&status.stdout)
    );
    let explain = world.greenlift(&["explain", &run_id]);
    let explained = text(&explain.stdout);
    assert!(
        explained.contains("checks_and_review_passed"),
        "{explained}"
    );
    assert!(
        explained.contains("cost: $0.0111 (estimated)"),
        "{explained}"
    );
    let report = world.greenlift(&["report", "--since", "2026-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(report["accepted"], 1, "{report}");
    let feedback = world.greenlift(&[
        "feedback",
        &run_id,
        "--outcome",
        "accepted",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        feedback.status.code(),
        Some(0),
        "{}",
        text(&feedback.stderr)
    );
    let resume = world.greenlift(&["resume", &run_id]);
    assert!(text(&resume.stdout).contains("already terminal"));

    // The coordinator was started lazily and saw this session.
    let coord = world.greenlift(&["coordinator", "status"]);
    let coord_out = text(&coord.stdout);
    assert!(coord_out.contains("sessions: tab-test"), "{coord_out}");
    assert!(coord_out.contains(&run_id), "{coord_out}");
    let doctor = world.greenlift(&["doctor"]);
    assert!(
        text(&doctor.stdout).contains("answers on"),
        "{}",
        text(&doctor.stdout)
    );
}

// SPEC §20 / the outcomes table's first reader: `greenlift report` counts
// an accepted task as "standing" until feedback says the change was
// taken back. Recording `reverted` must not touch the `accepted` count
// — that is the historical fact that a candidate was accepted — but it
// must drop the task out of `standing`, the count of accepted changes
// still in the tree.
#[test]
fn a_reverted_outcome_leaves_accepted_unchanged_and_drops_standing() {
    let world = World::new("revert");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task_for("task.json", "an easy one", "optional");

    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stdout = text(&run.stdout);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{stdout}\n{}",
        text(&run.stderr)
    );
    let run_id = World::run_id_of(&stdout);

    let report = world.greenlift(&["report", "--since", "2026-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(report["accepted"], 1, "{report}");
    assert_eq!(report["standing"], 1, "{report}");

    let feedback = world.greenlift(&[
        "feedback",
        &run_id,
        "--outcome",
        "reverted",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        feedback.status.code(),
        Some(0),
        "{}",
        text(&feedback.stderr)
    );

    let report = world.greenlift(&["report", "--since", "2026-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(
        report["accepted"], 1,
        "a revert never un-accepts the historical fact: {report}"
    );
    assert_eq!(
        report["standing"], 0,
        "but the change is no longer standing: {report}"
    );
}

// `greenlift feedback --note <text>` records free-text context on the
// outcome (issue #98), the same shape as `greenlift decide --note`, and
// `greenlift explain <run>` prints it on the outcome line.
//
// FALSIFY: in `feedback_command` (main.rs), replace the `note` field's
// value with `None` when building `OutcomeDetail` — this test fails
// because `explain`'s outcome line no longer carries the note.
#[test]
fn feedback_note_is_recorded_and_shown_by_explain() {
    let world = World::new("feedback-note");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task_for("task.json", "an easy one", "optional");

    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let run_id = World::run_id_of(&text(&run.stdout));

    let feedback = world.greenlift(&[
        "feedback",
        &run_id,
        "--outcome",
        "accepted",
        "--actor",
        "orchestrator",
        "--note",
        "merged as-is, no follow-up needed",
    ]);
    assert_eq!(
        feedback.status.code(),
        Some(0),
        "{}",
        text(&feedback.stderr)
    );

    let explained = text(&world.greenlift(&["explain", &run_id]).stdout);
    let outcome_line = explained
        .lines()
        .find(|line| line.starts_with("outcome:"))
        .unwrap_or_else(|| panic!("no outcome line: {explained}"));
    assert_eq!(
        outcome_line,
        "outcome: accepted_unchanged — merged as-is, no follow-up needed"
    );
}

// Omitting `--note` records no note, and `explain`'s outcome line
// carries no note suffix at all — not even an empty one.
#[test]
fn feedback_without_a_note_leaves_the_outcome_line_bare() {
    let world = World::new("feedback-no-note");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task_for("task.json", "an easy one", "optional");

    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let run_id = World::run_id_of(&text(&run.stdout));

    let feedback = world.greenlift(&[
        "feedback",
        &run_id,
        "--outcome",
        "accepted",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        feedback.status.code(),
        Some(0),
        "{}",
        text(&feedback.stderr)
    );

    let explained = text(&world.greenlift(&["explain", &run_id]).stdout);
    let outcome_line = explained
        .lines()
        .find(|line| line.starts_with("outcome:"))
        .unwrap_or_else(|| panic!("no outcome line: {explained}"));
    assert_eq!(outcome_line, "outcome: accepted_unchanged");
}

// `greenlift explain <run>` reads that run's OWN latest outcome row
// (`outcome_of_run`, a per-run query), never the task's newest outcome
// filtered by run: a later run of the same task recording its own
// feedback must not hide an earlier run's note when the EARLIER run is
// the one being explained (SPEC §20, issue #98).
#[test]
fn explain_shows_each_runs_own_outcome_note_not_a_later_runs() {
    let world = World::new("feedback-per-run");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task_for("task.json", "an easy one", "optional");

    let first = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let first_run = World::run_id_of(&text(&first.stdout));

    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    let task_id = ledger
        .task_of_run(&greenlift_core::ids::RunId::from_stored(first_run.clone()))
        .expect("query task")
        .expect("first run is on record under a task");

    let feedback_first = world.greenlift(&[
        "feedback",
        &first_run,
        "--outcome",
        "accepted",
        "--actor",
        "orchestrator",
        "--note",
        "run one's own note",
    ]);
    assert_eq!(
        feedback_first.status.code(),
        Some(0),
        "{}",
        text(&feedback_first.stderr)
    );

    let revised = world.write_task_for("task-revised.json", "an easy one, restated", "optional");
    let second = world.greenlift(&[
        "run",
        "--task",
        revised.to_str().unwrap(),
        "--revise",
        task_id.as_str(),
    ]);
    let second_run = World::run_id_of(&text(&second.stdout));

    let feedback_second = world.greenlift(&[
        "feedback",
        &second_run,
        "--outcome",
        "accepted",
        "--actor",
        "orchestrator",
        "--note",
        "run two's own note",
    ]);
    assert_eq!(
        feedback_second.status.code(),
        Some(0),
        "{}",
        text(&feedback_second.stderr)
    );

    let explain_first = text(&world.greenlift(&["explain", &first_run]).stdout);
    let outcome_line = explain_first
        .lines()
        .find(|line| line.starts_with("outcome:"))
        .unwrap_or_else(|| panic!("no outcome line: {explain_first}"));
    assert_eq!(
        outcome_line,
        "outcome: accepted_unchanged — run one's own note"
    );
}

// `greenlift report --by model` groups the window's tasks by the model
// that ran, so a cost comparison is between like task classes rather
// than one number blending every model together (SPEC §11).
#[test]
fn report_by_model_groups_the_accepted_task_under_the_model_that_ran_it() {
    let world = World::new("cohort-model");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task_for("task.json", "an easy one", "optional");

    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stdout = text(&run.stdout);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{stdout}\n{}",
        text(&run.stderr)
    );

    let report = world.greenlift(&["report", "--since", "2026-01-01", "--json", "--by", "model"]);
    assert_eq!(report.status.code(), Some(0), "{}", text(&report.stderr));
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(
        report["accepted"], 1,
        "the default figures are unchanged: {report}"
    );
    assert_eq!(report["cohorts"]["dimension"], "model", "{report}");
    let cohorts = report["cohorts"]["cohorts"]
        .as_array()
        .expect("cohorts array");
    assert_eq!(cohorts.len(), 1, "one model ran: {report}");
    let cohort = &cohorts[0];
    assert_eq!(cohort["key"], "sonnet", "{report}");
    assert_eq!(cohort["tasks"], 1, "{report}");
    assert_eq!(cohort["accepted"], 1, "{report}");
    assert_eq!(cohort["standing"], 1, "{report}");
    assert_eq!(cohort["terminal"], 1, "{report}");
    assert_eq!(cohort["acceptance_rate"], 1.0, "{report}");
}

// `greenlift report --by recipe` runs end to end through the binary: the
// help lists the dimension, the text and the JSON both carry the
// observational sentence and the trial-spend line, and the task's cohort
// is named after how it was routed (SPEC §11).
#[test]
fn report_by_recipe_runs_end_to_end_and_says_it_is_observational() {
    let world = World::new("cohort-recipe");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task_for("task.json", "an easy one", "optional");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(0), "{}", text(&run.stderr));

    let help = world.greenlift(&["report", "--help"]);
    assert!(
        text(&help.stdout).contains("recipe"),
        "{}",
        text(&help.stdout)
    );

    let json = world.greenlift(&[
        "report",
        "--since",
        "2026-01-01",
        "--json",
        "--by",
        "recipe",
    ]);
    assert_eq!(json.status.code(), Some(0), "{}", text(&json.stderr));
    let json: serde_json::Value = serde_json::from_str(&text(&json.stdout)).expect("json");
    assert_eq!(json["cohorts"]["dimension"], "recipe", "{json}");
    assert_eq!(
        json["cohorts"]["cohorts"].as_array().map(Vec::len),
        Some(1),
        "{json}"
    );
    assert!(json["observational"].is_string(), "{json}");
    assert!(json["trial_spend"]["live"]["runs"].is_number(), "{json}");

    let plain = world.greenlift(&["report", "--since", "2026-01-01", "--by", "recipe"]);
    assert_eq!(plain.status.code(), Some(0), "{}", text(&plain.stderr));
    let plain = text(&plain.stdout);
    assert!(plain.contains("trial spend: replay "), "{plain}");
    assert_eq!(
        plain.matches("not a comparison between recipes").count(),
        1,
        "{plain}"
    );
}

// Task-linking: a bare `greenlift run` derives a fresh task; a second run
// of the same contract launched with `--revise <task-id>` joins that
// task instead of starting a new one, so their cost is one denominator.
#[test]
fn a_revised_run_joins_its_declared_tasks_cost() {
    let world = World::new("revise");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task_for("task.json", "an easy one", "optional");

    let first = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let first_stdout = text(&first.stdout);
    assert_eq!(
        first.status.code(),
        Some(0),
        "{first_stdout}\n{}",
        text(&first.stderr)
    );
    let first_run = World::run_id_of(&first_stdout);

    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    let task_id = ledger
        .task_of_run(&greenlift_core::ids::RunId::from_stored(first_run.clone()))
        .expect("query task")
        .expect("first run is on record under a task");

    // A DIFFERENT contract: re-running the identical one derives the
    // identical task from (repo, contract hash) whatever the flag does,
    // so the same assertions would pass with `--revise` ignored. A
    // revision is a different contract for the same task, which is the
    // only shape that can tell the flag apart from the derivation.
    let revised = world.write_task_for("task-revised.json", "an easy one, restated", "optional");
    let second = world.greenlift(&[
        "run",
        "--task",
        revised.to_str().unwrap(),
        "--revise",
        task_id.as_str(),
    ]);
    let second_stdout = text(&second.stdout);
    assert_eq!(
        second.status.code(),
        Some(0),
        "{second_stdout}\n{}",
        text(&second.stderr)
    );
    let second_run = World::run_id_of(&second_stdout);
    assert_ne!(first_run, second_run, "two distinct runs");

    let second_task = ledger
        .task_of_run(&greenlift_core::ids::RunId::from_stored(second_run.clone()))
        .expect("query task")
        .expect("second run is on record under a task");
    assert_eq!(second_task, task_id, "a revised run joins the SAME task");

    let runs = ledger.runs_of_task(&task_id).expect("runs of task");
    assert_eq!(runs.len(), 2, "{runs:?}");

    // And the other half of the discrimination: the same revised
    // contract, run without the flag, is its own task. Without this the
    // test could not tell "the flag joined them" from "everything joins".
    let bare = world.greenlift(&["run", "--task", revised.to_str().unwrap()]);
    let bare_stdout = text(&bare.stdout);
    assert_eq!(
        bare.status.code(),
        Some(0),
        "{bare_stdout}\n{}",
        text(&bare.stderr)
    );
    let bare_task = ledger
        .task_of_run(&greenlift_core::ids::RunId::from_stored(World::run_id_of(
            &bare_stdout,
        )))
        .expect("query task")
        .expect("on record");
    assert_ne!(
        bare_task, task_id,
        "the same contract without --revise starts its own task"
    );

    let cost_first = ledger
        .run_cost(&greenlift_core::ids::RunId::from_stored(first_run))
        .expect("first run cost");
    let cost_second = ledger
        .run_cost(&greenlift_core::ids::RunId::from_stored(second_run))
        .expect("second run cost");
    let task_cost = ledger.task_cost(&task_id).expect("task cost");
    assert!(task_cost > greenlift_core::money::MicroUsd::ZERO);
    assert_eq!(
        task_cost,
        cost_first.saturating_add(cost_second),
        "one task's cost is the sum of both runs"
    );
}

/// A contract that declares a task disagreeing with `--revise`, and a
/// `--revise` naming a task nobody has ever run, are both refused before
/// any worker launches.
#[test]
fn revise_disagreement_and_unknown_task_are_refused_before_dispatch() {
    let world = World::new("revise-refused");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task_for("task.json", "an easy one", "optional");

    let unknown = world.greenlift(&[
        "run",
        "--task",
        task.to_str().unwrap(),
        "--revise",
        "task-0000000000000000",
    ]);
    assert_ne!(unknown.status.code(), Some(0));
    assert_eq!(world.worker_launches(), 0, "no worker for an unknown task");
    assert!(
        text(&unknown.stderr).contains("task-0000000000000000"),
        "{}",
        text(&unknown.stderr)
    );

    // Run once for real to get a task id on record, then declare a
    // DIFFERENT one on the contract than `--revise` names.
    let first = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let first_run = World::run_id_of(&text(&first.stdout));
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    let real_task = ledger
        .task_of_run(&greenlift_core::ids::RunId::from_stored(first_run))
        .expect("query task")
        .expect("run is on record under a task");

    let declared_path = world.root.join("declared.json");
    let mut declared: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&task).expect("read")).expect("json");
    declared["task_id"] = serde_json::json!(real_task.as_str());
    std::fs::write(&declared_path, declared.to_string()).expect("write");

    let launches_before = world.worker_launches();
    let disagreeing = world.greenlift(&[
        "run",
        "--task",
        declared_path.to_str().unwrap(),
        "--revise",
        "task-1111111111111111",
    ]);
    assert_ne!(disagreeing.status.code(), Some(0));
    assert_eq!(
        world.worker_launches(),
        launches_before,
        "no worker for a disagreeing declaration"
    );
    let stderr = text(&disagreeing.stderr);
    assert!(stderr.contains(real_task.as_str()), "{stderr}");
    assert!(stderr.contains("task-1111111111111111"), "{stderr}");
}

// SPEC §14: a failed implementation gets at most the configured repair
// and escalation attempts; all costs stay attributed to one task.
#[test]
fn repair_then_escalation_all_attributed_to_one_run() {
    let world = World::new("esc");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stdout = text(&run.stdout);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{stdout}\n{}",
        text(&run.stderr)
    );
    let run_id = World::run_id_of(&stdout);
    let receipt: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(world.state.join("runs").join(&run_id).join("receipt.json"))
            .expect("receipt"),
    )
    .expect("json");
    assert_eq!(
        receipt["attempts"], 3,
        "initial, one repair, one escalation"
    );
    assert_eq!(
        receipt["models_used"],
        serde_json::json!(["sonnet", "fable"])
    );
    assert_eq!(receipt["cost"], 30_000, "micro-USD, an integer");
    let explained = text(&world.greenlift(&["explain", &run_id]).stdout);
    assert!(explained.contains("repairing"), "{explained}");
    assert!(explained.contains("escalating"), "{explained}");
}

/// Every stdout line of a `--protocol` run, each of which must be a JSON
/// object carrying a `greenlift` key (SPEC §29).
fn protocol_lines(stdout: &str) -> Vec<serde_json::Value> {
    let lines: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| {
            let value: serde_json::Value = serde_json::from_str(line)
                .unwrap_or_else(|e| panic!("stdout line is not JSON ({e}): {line}"));
            assert!(
                value.get("greenlift").is_some(),
                "no `greenlift` key: {line}"
            );
            value
        })
        .collect();
    assert_eq!(
        lines.last().map(|line| line["greenlift"].clone()),
        Some(serde_json::json!("done")),
        "the last line of a run is its `done`: {stdout}"
    );
    // The events are what the callers below compare; the requests and the
    // `done` are the plugin's.
    lines
        .into_iter()
        .filter(|line| line["greenlift"] == "event")
        .collect()
}

/// What a run wrote to its `events.jsonl`, in order.
fn events_jsonl(run_dir: &Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(run_dir.join("events.jsonl"))
        .expect("events.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).expect("an event line is JSON"))
        .collect()
}

fn event_kinds(events: &[serde_json::Value]) -> Vec<String> {
    events
        .iter()
        .map(|event| event["event"]["kind"].as_str().expect("a kind").to_string())
        .collect()
}

/// The channel's numbering: gapless over the events a reader sees. A
/// mirrored `stderr` line carries no `seq` (it is numbered apart).
fn assert_seq_counts_from_zero(events: &[serde_json::Value]) {
    let seqs: Vec<u64> = events
        .iter()
        .filter(|event| event["event"]["kind"] != "stderr")
        .map(|event| event["seq"].as_u64().expect("a seq"))
        .collect();
    assert_eq!(seqs, (0..seqs.len() as u64).collect::<Vec<_>>());
    assert!(events
        .iter()
        .filter(|event| event["event"]["kind"] == "stderr")
        .all(|event| event.get("seq").is_none()));
}

// SPEC §29: under `--protocol` stdout carries protocol lines only; the
// run's events are the same, in the same order, in `events.jsonl`, and a
// run without the flag writes that file and leaves stdout alone.
#[test]
fn a_protocol_run_keeps_stdout_for_events_and_events_jsonl_holds_the_same() {
    let permit = std::sync::Arc::new(common::WorldPermit::acquire(2));
    let protocol_world = World::with_permit("proto", permit.clone());
    let hash = protocol_world.write_policy(3);
    protocol_world.write_machine(&hash, "");
    let task = protocol_world.write_task("task.json", "off");
    let run = protocol_world.greenlift(&["run", "--task", task.to_str().unwrap(), "--protocol"]);
    let stdout = text(&run.stdout);
    let stderr = text(&run.stderr);
    assert_eq!(run.status.code(), Some(0), "{stdout}\n{stderr}");
    let on_stdout = protocol_lines(&stdout);
    assert!(
        stderr.contains("accepted: "),
        "the human lines went to stderr: {stderr}"
    );
    let run_id = on_stdout[0]["run"].as_str().expect("a run id").to_string();
    let written = events_jsonl(&protocol_world.run_dir(&run_id));
    assert_seq_counts_from_zero(&written);
    let protocol_events: Vec<_> = written
        .iter()
        .filter(|event| event["event"]["kind"] != "stderr")
        .cloned()
        .collect();
    assert_eq!(
        on_stdout, protocol_events,
        "stdout and events.jsonl hold the same events in the same order"
    );
    let kinds = event_kinds(&protocol_events);
    for expected in [
        "phase",
        "dispatch_started",
        "dispatch_ended",
        "cost",
        "check_started",
        "check_ended",
        "decision",
        "outcome",
    ] {
        assert!(
            kinds.iter().any(|kind| kind == expected),
            "{expected}: {kinds:?}"
        );
    }
    assert_eq!(kinds.last().map(String::as_str), Some("outcome"));
    // Every step the pane draws, in the order the run takes them; a name
    // seen twice is its detail being filled in.
    let mut steps: Vec<&str> = protocol_events
        .iter()
        .filter(|event| event["event"]["kind"] == "step")
        .filter_map(|event| event["event"]["name"].as_str())
        .collect();
    steps.dedup();
    // The base is deferred (ADR-0013): the first red candidate checks it
    // on demand, under the same step name, after the worktree's setup.
    assert_eq!(
        steps,
        [
            "preflight",
            "baseline",
            "worktree · setup",
            "baseline",
            "receipt"
        ],
        "{kinds:?}"
    );
    let preflight = protocol_events
        .iter()
        .rfind(|event| event["event"]["name"] == "preflight")
        .expect("a preflight step");
    assert_eq!(preflight["event"]["max_attempts"], 3);
    let outcome = &protocol_events.last().expect("an event")["event"];
    assert_eq!(outcome["state"], "accepted");
    assert!(outcome["receipt"]
        .as_str()
        .expect("a receipt path")
        .ends_with("receipt.json"));
    assert!(
        written
            .iter()
            .filter(|event| event["event"]["kind"] == "stderr")
            .any(|event| event["event"]["text"]
                .as_str()
                .is_some_and(|text| text.starts_with("accepted: "))),
        "the run's own human lines are mirrored into events.jsonl"
    );

    let plain_world = World::with_permit("plain", permit.clone());
    let hash = plain_world.write_policy(3);
    plain_world.write_machine(&hash, "");
    let task = plain_world.write_task("task.json", "off");
    let plain = plain_world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let plain_stdout = text(&plain.stdout);
    assert_eq!(plain.status.code(), Some(0), "{plain_stdout}");
    assert!(plain_stdout.starts_with("accepted: "), "{plain_stdout}");
    let plain_events = events_jsonl(&plain_world.run_dir(&World::run_id_of(&plain_stdout)));
    assert_seq_counts_from_zero(&plain_events);
    // The mirrored stderr lines exist only under --protocol; every other
    // event is the same, in the same order, with or without it.
    let without_stderr = |kinds: Vec<String>| -> Vec<String> {
        kinds.into_iter().filter(|kind| kind != "stderr").collect()
    };
    assert_eq!(
        without_stderr(event_kinds(&plain_events)),
        without_stderr(kinds),
        "the same events with or without --protocol"
    );
}

// SPEC §29: a run that ends failed is as much a protocol run as one that
// is accepted: every stdout line is a protocol object and the last is its
// outcome.
#[test]
fn a_failed_protocol_run_ends_with_its_outcome_on_stdout() {
    let world = World::new("proto-fail");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "[spending]\nper_run_micros = 20000\n");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap(), "--protocol"]);
    let stdout = text(&run.stdout);
    assert_eq!(
        run.status.code(),
        Some(5),
        "{stdout}\n{}",
        text(&run.stderr)
    );
    let lines = protocol_lines(&stdout);
    assert_seq_counts_from_zero(&lines);
    let last = lines.last().expect("an event");
    assert_eq!(last["event"]["kind"], "outcome");
    assert_eq!(last["event"]["state"], "budget_exhausted");
    assert!(last["event"]["receipt"].is_null());
    assert!(lines.iter().any(|line| line["event"]["kind"] == "decision"));
}

/// An inspect contract the fake worker answers without writing a file.
fn write_inspect_task(
    world: &World,
    acceptance: serde_json::Value,
    limits: serde_json::Value,
) -> PathBuf {
    let task = world.root.join("inspect.json");
    let contract = serde_json::json!({
        "schema_version": 1,
        "kind": "inspect",
        "objective": "Say what the entry point is (report-please)",
        "base_ref": "HEAD",
        "acceptance": acceptance,
        "verification_profile": "default",
        "review": "off",
        "limits": limits,
    });
    std::fs::write(&task, contract.to_string()).expect("task");
    task
}

// An inspection out of budget after its worker answered names the report
// on stderr, in the `done` line's detail and in `greenlift explain`.
#[test]
fn an_inspection_out_of_budget_names_its_report() {
    let world = World::new("inspect-report");
    let hash = world.write_policy_verifying(
        3,
        300,
        "[[verification.profiles.default.commands]]\n\
         name = \"gate\"\n\
         argv = [\"sh\", \"-c\", \"sleep 120\"]\n\
         timeout_seconds = 180\n",
    );
    world.write_machine(&hash, "");
    let task = write_inspect_task(
        &world,
        serde_json::json!([
            {"statement": "the gate is green", "evidence": {"kind": "check", "name": "gate"}},
        ]),
        serde_json::json!({"total_seconds": 40}),
    );
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap(), "--protocol"]);
    let stderr = text(&run.stderr);
    assert_eq!(run.status.code(), Some(5), "{stderr}");
    let run_id = world.only_run_id();
    let report = world.run_dir(&run_id).join("attempt-1-result.txt");
    let named = format!("the worker's report is kept at {}", report.display());
    assert!(stderr.contains(&named), "{stderr}");
    assert!(stderr.contains("the evidence is preserved"), "{stderr}");
    let done: serde_json::Value =
        serde_json::from_str(text(&run.stdout).lines().last().expect("a line")).expect("json");
    assert_eq!(done["greenlift"], "done");
    assert_eq!(done["outcome"], "budget_exhausted");
    assert!(
        done["detail"].as_str().is_some_and(|d| d.contains(&named)),
        "{done}"
    );
    let explained = text(&world.greenlift(&["explain", &run_id]).stdout);
    assert!(explained.contains(&named), "{explained}");
}

// An inspection that changed nothing and names no check is accepted on its
// report: the profile's command never runs, and the run says so.
#[test]
fn an_unchanged_inspection_is_accepted_with_no_check_run() {
    let world = World::new("inspect-unread");
    let marker = world.root.join("check-ran");
    let hash = world.write_policy_verifying(
        3,
        120,
        &format!(
            "[[verification.profiles.default.commands]]\n\
             argv = [\"touch\", \"{}\"]\n\
             timeout_seconds = 60\n",
            marker.display()
        ),
    );
    world.write_machine(&hash, "");
    let task = write_inspect_task(
        &world,
        serde_json::json!(["the entry point is named"]),
        serde_json::json!({}),
    );
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap(), "--protocol"]);
    assert_eq!(run.status.code(), Some(0), "{}", text(&run.stderr));
    assert!(!marker.exists(), "no check ran");
    let lines = protocol_lines(&text(&run.stdout));
    assert!(
        lines
            .iter()
            .any(|line| line["event"]["what"] == "checks_not_needed"),
        "{lines:?}"
    );
    assert!(!lines
        .iter()
        .any(|line| line["event"]["kind"] == "check_started"));
    let run_dir = world.run_dir(&world.only_run_id());
    let receipt = std::fs::read_to_string(run_dir.join("receipt.json")).expect("receipt");
    assert!(
        receipt.contains("the profile's checks did not run"),
        "{receipt}"
    );
    let report = std::fs::read_to_string(run_dir.join("attempt-1-result.txt")).expect("report");
    assert!(report.contains("src/main.rs"), "{report}");
}

// SPEC §14: budget exhaustion preserves the patch and evidence and
// prevents further dispatch; reports distinguish the outcome.
#[test]
fn budget_exhaustion_preserves_evidence_and_stops_dispatch() {
    let world = World::new("budget");
    let hash = world.write_policy(3);
    // Two sonnet attempts at $0.01 each reach a $0.02 ceiling before the
    // escalation could be bought.
    world.write_machine(&hash, "[spending]\nper_run_micros = 20000\n");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stderr = text(&run.stderr);
    // SPEC §11 exhaustion has its own code now (main.rs's table): a
    // caller that retries on "failed" must not retry on a spent ceiling.
    assert_eq!(run.status.code(), Some(5), "{stderr}");
    assert!(
        outcome_after_session_line(&stderr).starts_with("budget_exhausted:"),
        "{stderr}"
    );
    let runs = std::fs::read_dir(world.state.join("runs"))
        .expect("runs")
        .flatten()
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    assert_eq!(runs.len(), 1);
    assert!(
        runs[0].join("candidate-2.patch").exists(),
        "the patch is preserved"
    );
    assert!(
        !runs[0].join("candidate-3.patch").exists(),
        "no third dispatch"
    );
    // ADR-0066: the rules given as lines are journalled in the run's events
    // (`a_run_journals_the_rules_its_worker_got_as_lines`), never on stderr.
    assert!(!stderr.contains("one line each"), "{stderr}");
    let report: serde_json::Value = serde_json::from_str(&text(
        &world
            .greenlift(&["report", "--since", "2026-01-01", "--json"])
            .stdout,
    ))
    .expect("json");
    assert_eq!(report["accepted"], 0);
    assert_eq!(report["runs"].as_array().map(Vec::len), Some(1));
    assert_eq!(report["runs"][0]["status"], "budget_exhausted");
    assert_eq!(report["runs"][0]["cost_completeness"], "estimated");
}

/// A required greentopo that fails on a key the task binds blocks the run
/// before any dispatch as `greentopo_tool_failure` (exit 3), whether the
/// program runs and fails or cannot be launched at all; only a launch
/// failure names the declared `bin` and greenlift.toml.
#[cfg(unix)]
#[test]
fn a_failing_greentopo_blocks_the_run_as_greentopo_tool_failure() {
    let world = World::new("topo-failure");
    let fails = world.root.join("greentopo-fails");
    fake_bin::install_script(&fails, "#!/bin/sh\nexit 3\n");
    let no_interpreter = world.root.join("greentopo-no-interpreter");
    std::fs::write(&no_interpreter, "#!/nonexistent/interpreter\n").expect("script");
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&no_interpreter, std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
    }
    for (bin, names_bin) in [(&fails, false), (&no_interpreter, true)] {
        let bin = bin.to_str().unwrap();
        let policy = format!(
            r#"schema_version = 1

[models.research]
id = "haiku"

[models.implementation]
id = "sonnet"

[models.escalation]
id = "fable"

[execution]
max_attempts = 1
max_wall_seconds = 120

[integrations]
greentopo = {{ mode = "required", bin = "{bin}" }}
amont = "off"
amont_agent = "off"

[[verification.profiles.default.commands]]
argv = ["sh", "-c", "test ! -f src/main.rs"]
timeout_seconds = 30
"#
        );
        std::fs::write(world.repo.join("greenlift.toml"), &policy).expect("policy");
        git(&world.repo, &["add", "greenlift.toml"]);
        git(&world.repo, &["commit", "-q", "-m", "policy"]);
        let hash = RepoPolicy::from_toml_str(&policy)
            .expect("valid policy")
            .authority_hash();
        world.write_machine(&hash, "");
        let task = world.root.join("task.json");
        std::fs::write(
            &task,
            serde_json::json!({
                "schema_version": 1,
                "kind": "change",
                "objective": "Remove the obsolete entry point",
                "base_ref": "HEAD",
                "write_scope": ["src/**"],
                "acceptance": ["src/main.rs no longer exists"],
                "verification_profile": "default",
                "review": "off",
                "architecture": {"keys": ["code.paradigm"]},
            })
            .to_string(),
        )
        .expect("task");
        let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
        let stdout = text(&run.stdout);
        let stderr = text(&run.stderr);
        assert_eq!(run.status.code(), Some(3), "{bin}: {stderr}");
        assert!(
            stderr.contains("blocked (greentopo_tool_failure): "),
            "{bin}: {stderr}"
        );
        assert!(!stderr.contains("aval"), "{bin}: {stderr}");
        assert!(!stdout.contains("aval"), "{bin}: {stdout}");
        if names_bin {
            assert!(
                stderr.contains(bin) && stderr.contains("greenlift.toml"),
                "{bin}: {stderr}"
            );
        }
        // The fake worker logs every launch beside itself: none happened.
        assert!(
            !world.root.join("invocations.log").exists(),
            "{bin}: a worker was launched"
        );
    }
}

// SPEC §14: missing required integrations, unavailable models and
// missing permissions produce explicit blocked outcomes; dirty source
// worktrees are handled explicitly.
#[test]
fn blocked_outcomes_are_explicit_and_launch_nothing() {
    let world = World::new("blocked");
    let hash = world.write_policy(3);
    let task = world.write_task("task.json", "off");

    // No trust grant: blocked before any dispatch.
    std::fs::write(
        world.config.join("machine.toml"),
        format!("schema_version = 1\n{PRICING}\n{NO_DISK_FLOOR}"),
    )
    .expect("machine");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(3), "{}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains("missing_trust_grant"),
        "{}",
        text(&run.stderr)
    );

    // Model not allowed by the machine.
    world.write_machine(&hash, "allowed_models = [\"haiku\"]\n");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(3), "{}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains("model_unavailable"),
        "{}",
        text(&run.stderr)
    );

    // Harness binary missing: blocked, never a fallback.
    world.write_machine(&hash, "");
    let no_claude = world.root.join("no-such-claude");
    let missing = world.greenlift_with_env(
        &["run", "--task", task.to_str().unwrap()],
        &[("GREENLIFT_CLAUDE_BIN", no_claude.to_str().unwrap())],
    );
    assert_eq!(missing.status.code(), Some(3), "{}", text(&missing.stderr));

    // Dirty tree: explicit, never copied.
    std::fs::write(world.repo.join("src/wip.rs"), "// uncommitted\n").expect("dirty");
    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    assert_eq!(plan.status.code(), Some(3));
    assert!(
        text(&plan.stderr).contains("dirty"),
        "{}",
        text(&plan.stderr)
    );
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(3));
    assert!(
        text(&run.stderr).contains("dirty_base"),
        "{}",
        text(&run.stderr)
    );
    std::fs::remove_file(world.repo.join("src/wip.rs")).expect("clean");

    // Worker-claimed blockage: blocked, not escalated to a stronger model.
    let path = world.root.join("blocked.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point (blockage-please)",
            "base_ref": "HEAD",
            "write_scope": ["src/**"],
            "acceptance": ["src/main.rs no longer exists"],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("task");
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(3), "{}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains("env_missing"),
        "{}",
        text(&run.stderr)
    );
    // Every blocked run is recorded, and none of them produced a
    // candidate: nothing was accepted, nothing was snapshotted.
    let candidates = std::fs::read_dir(world.state.join("runs"))
        .expect("runs")
        .flatten()
        .filter(|entry| entry.path().join("candidate-1.patch").exists())
        .count();
    assert_eq!(candidates, 0, "no blocked run reached a candidate");
}

// #49: a terminal run greenlift itself never accepted — after producing a
// complete candidate, here, exactly the shape the issue measured three
// times — opened no decision row, so a person who finished and merged
// that candidate anyway had no way to say so; the spend stayed on the
// ledger with no acceptance recorded against it. `greenlift decide --answer
// salvaged --candidate <sha>` is that missing answer: it keeps the run's
// own reason for ending rather than replacing it, and `greenlift feedback`
// and the primary metric both count the salvaged run as accepted from
// there on.
#[test]
fn a_salvaged_run_keeps_its_reason_counts_as_accepted_and_takes_feedback() {
    let world = World::new("salvage");
    let hash = world.write_policy(3);
    // Two sonnet attempts at $0.01 each reach a $0.02 ceiling before the
    // escalation could be bought — the run ends `budget_exhausted` with a
    // patch already on disk, the same shape `budget_exhaustion_preserves_evidence_and_stops_dispatch`
    // exercises: a real attempt ran, for a reason unrelated to whether
    // its candidate was any good.
    world.write_machine(&hash, "[spending]\nper_run_micros = 20000\n");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();

    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(report["runs"][0]["status"], "budget_exhausted", "{report}");
    assert_eq!(report["accepted"], 0, "{report}");

    // The ordinary answers do not reach a run that never awaited a
    // person.
    let approve = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "approve",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(approve.status.code(), Some(2), "{}", text(&approve.stderr));

    // `salvaged` requires `--candidate`.
    let no_candidate = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "salvaged",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        no_candidate.status.code(),
        Some(2),
        "{}",
        text(&no_candidate.stderr)
    );
    assert!(text(&no_candidate.stderr).contains("--candidate"));

    let salvage = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "salvaged",
        "--actor",
        "orchestrator",
        "--candidate",
        "handmerged123",
        "--note",
        "finished it by hand after the budget ran out",
    ]);
    assert_eq!(salvage.status.code(), Some(0), "{}", text(&salvage.stderr));
    assert!(text(&salvage.stdout).contains("decision_salvaged"));
    assert!(
        text(&salvage.stdout).contains("limit_reached"),
        "the run's own reason for ending is reported back: {}",
        text(&salvage.stdout)
    );

    // A second salvage of the same run is refused: it already carries a
    // decision.
    let resalvage = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "salvaged",
        "--actor",
        "orchestrator",
        "--candidate",
        "other456",
    ]);
    assert_eq!(
        resalvage.status.code(),
        Some(2),
        "{}",
        text(&resalvage.stderr)
    );

    let explain = world.greenlift(&["explain", &run_id]);
    let explained = text(&explain.stdout);
    assert!(explained.contains("decision_salvaged"), "{explained}");
    assert!(
        explained.contains("limit_reached"),
        "the original reason still shows up on the decision: {explained}"
    );

    // The primary metric now counts this run as accepted, exactly the
    // gap #49 named: greenlift's own spend on a run a person rescued no
    // longer vanishes from the numerator's denominator.
    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(
        report["runs"][0]["status"], "accepted_by_person",
        "{report}"
    );
    assert_eq!(report["accepted"], 1, "{report}");

    // `feedback` now accepts the salvaged run and checks a candidate
    // against the one the salvage recorded, never the discarded attempt.
    let mismatch = world.greenlift(&[
        "feedback",
        &run_id,
        "--outcome",
        "accepted",
        "--candidate",
        "not-the-one",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        mismatch.status.code(),
        Some(2),
        "{}",
        text(&mismatch.stderr)
    );
    assert!(text(&mismatch.stderr).contains("handmerged123"));

    let feedback = world.greenlift(&[
        "feedback",
        &run_id,
        "--outcome",
        "accepted",
        "--candidate",
        "handmerged123",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        feedback.status.code(),
        Some(0),
        "{}",
        text(&feedback.stderr)
    );
}

// #86: a run WAITING on a person can be salvaged too. #49's answer was
// refused whenever a decision row already existed, which conflated the
// second-answer guard it was written for with every run that merely
// stopped for a decision — the shape three packages in this workstream
// took, each finished and merged by hand with no acceptance recorded
// against its spend. Here the run stops `needs_decision` for a reason
// unrelated to the work (the candidate left the write scope); the salvage
// resolves the row already open instead of raising a second, keeps
// `scope_exceeded` as the reason the run stopped, the report counts the
// task as accepted by a person with its cost attached, and `feedback`
// then attaches a correction magnitude to it.
#[test]
fn a_run_waiting_on_a_person_is_salvaged_counted_and_takes_feedback() {
    let world = World::new("salvage-waiting");
    let hash = world.write_policy_stopping_on_scope(3);
    world.write_machine(&hash, "");
    let path = world.root.join("narrow.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point",
            "base_ref": "HEAD",
            "write_scope": ["docs/**"],
            "acceptance": ["src/main.rs no longer exists"],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("task");
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(8), "{}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains("scope_exceeded"),
        "{}",
        text(&run.stderr)
    );
    let run_id = world.only_run_id();

    // The run is waiting: its decision row is open and nothing is
    // accepted yet.
    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(report["runs"][0]["status"], "needs_decision", "{report}");
    assert_eq!(report["accepted"], 0, "{report}");
    assert_eq!(report["open_decisions"][0]["run"], run_id, "{report}");
    let run_cost = report["runs"][0]["cost"]
        .as_u64()
        .expect("a run line carries its cost");

    // A person finished the candidate by hand and merged it: the salvage
    // is accepted on the waiting run, and reports back the reason the run
    // stopped for — not a resolution of the question it raised.
    let salvage = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "salvaged",
        "--actor",
        "orchestrator",
        "--candidate",
        "handmerged789",
        "--note",
        "the scope was fine; merged it by hand",
    ]);
    assert_eq!(salvage.status.code(), Some(0), "{}", text(&salvage.stderr));
    assert!(text(&salvage.stdout).contains("decision_salvaged"));
    assert!(
        text(&salvage.stdout).contains("scope_exceeded"),
        "the reason the run stopped for is reported back: {}",
        text(&salvage.stdout)
    );

    // The row already open was resolved, not left beside a second one,
    // and the run is no longer waiting — so the ordinary answers no
    // longer reach it, and neither does a second salvage.
    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert!(
        report["open_decisions"]
            .as_array()
            .expect("array")
            .is_empty(),
        "{report}"
    );
    assert_eq!(
        report["runs"][0]["status"], "accepted_by_person",
        "{report}"
    );
    let redecide = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "decided",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        redecide.status.code(),
        Some(2),
        "{}",
        text(&redecide.stderr)
    );
    let resalvage = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "salvaged",
        "--actor",
        "orchestrator",
        "--candidate",
        "other456",
    ]);
    assert_eq!(
        resalvage.status.code(),
        Some(2),
        "{}",
        text(&resalvage.stderr)
    );

    // `explain` shows the salvage on the decision the run itself raised,
    // with the reason it stopped for kept beside the resolution.
    let explain = world.greenlift(&["explain", &run_id]);
    let explained = text(&explain.stdout);
    assert!(explained.contains("decision_salvaged"), "{explained}");
    assert!(explained.contains("scope_exceeded"), "{explained}");
    assert!(explained.contains("orchestrator"), "{explained}");

    // The primary metric counts the task as accepted by a person, with
    // the run's own spend attached to it — the number three packages in
    // this workstream could only improve by not being rescued.
    assert_eq!(report["accepted"], 1, "{report}");
    assert_eq!(report["accepted_tasks_by_person"], 1, "{report}");
    assert_eq!(report["accepted_tasks_by_greenlift"], 0, "{report}");
    let task = &report["tasks"][0];
    assert_eq!(task["accepted"], true, "{report}");
    assert_eq!(task["accepted_by_person"], true, "{report}");
    assert_eq!(task["cost"], run_cost, "{report}");
    assert_eq!(report["total_cost"], run_cost, "{report}");

    // `feedback` then attaches a magnitude against the candidate the
    // salvage recorded — the sequence the three packages could not
    // express.
    let feedback = world.greenlift(&[
        "feedback",
        &run_id,
        "--outcome",
        "corrected",
        "--candidate",
        "handmerged789",
        "--magnitude",
        "0.25",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        feedback.status.code(),
        Some(0),
        "{}",
        text(&feedback.stderr)
    );
    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(report["accepted"], 1, "{report}");
    assert_eq!(
        report["standing"], 1,
        "a correction is a later fact about a change still in the tree: {report}"
    );
    assert_eq!(
        report["pending_feedback"], 0,
        "the salvaged task is no longer owed a label: {report}"
    );
    assert_eq!(report["tasks"][0]["pending_feedback"], false, "{report}");
}

// SPEC §10, ADR-0013: a baseline that cannot run, and a declared setup
// that does not succeed at the base, are blocked at the first red
// candidate, with that candidate kept and the remedy named, and with
// `greenlift plan` and `greenlift doctor` warning about the missing setup
// ahead of the run.
#[test]
fn an_unrunnable_baseline_and_a_failed_base_setup_block_at_the_first_red_candidate() {
    let world = World::new("setup");
    std::fs::write(world.repo.join("package-lock.json"), "{}\n").expect("lockfile");
    git(&world.repo, &["add", "package-lock.json"]);
    git(&world.repo, &["commit", "-q", "-m", "lockfile"]);
    // The application-landscape shape: `npm run …` finds npm, and the
    // script inside cannot find its tool.
    let hash = world.write_policy_verifying(
        3,
        120,
        "[[verification.profiles.default.commands]]\n\
         argv = [\"sh\", \"-c\", \"greenlift-no-such-binary-4f3a --version\"]\n\
         timeout_seconds = 30\n",
    );
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");

    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    assert_eq!(plan.status.code(), Some(0), "{}", text(&plan.stderr));
    assert!(
        text(&plan.stderr).contains("package-lock.json present"),
        "plan warns about the missing setup: {}",
        text(&plan.stderr)
    );
    assert!(
        text(&plan.stderr).contains("argv = [\"npm\", \"ci\"]"),
        "{}",
        text(&plan.stderr)
    );
    let doctor = world.greenlift(&["doctor"]);
    assert!(
        text(&doctor.stdout).contains("! setup"),
        "doctor warns too: {}",
        text(&doctor.stdout)
    );

    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(3), "{}", text(&run.stderr));
    let stderr = text(&run.stderr);
    assert!(stderr.contains("baseline_unrunnable"), "{stderr}");
    assert!(stderr.contains("exited 127"), "{stderr}");
    assert!(
        stderr.contains("verify the kept candidate: `greenlift run --task "),
        "{stderr}"
    );
    assert!(
        stderr.contains("[[verification.profiles.default.setup]]"),
        "the block to declare is named: {stderr}"
    );
    assert!(stderr.contains("verify the kept candidate"), "{stderr}");
    assert_eq!(world.worker_launches(), 1, "one worker, then the base");
    let run_id = world.only_run_id();
    assert!(
        world.run_dir(&run_id).join("logs/base-cmd0.log").exists(),
        "the base's log is kept as evidence"
    );

    // A declared setup that fails at the base: blocked as well, at the
    // first red candidate.
    let hash = world.write_policy_verifying(
        3,
        120,
        "[[verification.profiles.default.setup]]\n\
         argv = [\"sh\", \"-c\", \"case \\\"$(pwd -P)\\\" in */verify-base) echo install failed >&2; exit 1;; esac\"]\n\
         timeout_seconds = 30\n\n\
         [[verification.profiles.default.commands]]\n\
         argv = [\"sh\", \"-c\", \"test ! -f src/main.rs\"]\n\
         timeout_seconds = 30\n",
    );
    world.write_machine(&hash, "");
    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    assert!(
        !text(&plan.stderr).contains("declares no setup"),
        "a declared setup silences the warning: {}",
        text(&plan.stderr)
    );
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(3), "{}", text(&run.stderr));
    let stderr = text(&run.stderr);
    assert!(stderr.contains("verification_setup_failed"), "{stderr}");
    assert!(stderr.contains("the base revision"), "{stderr}");
    assert!(stderr.contains("verify the kept candidate"), "{stderr}");
    assert_eq!(world.worker_launches(), 2, "one worker more, then the base");
}

// P3 (e): a repository that configures an effort and no effort catalog
// still plans, exit 0, with the same route line as before. `raise` cannot
// step an order nobody stated, so the repair is held at the configured
// effort — printed on the ladder, and said on stderr, nothing blocked.
#[test]
fn plan_holds_the_repair_effort_when_no_effort_order_is_stated() {
    let world = World::new("held-repair");
    let policy = r#"schema_version = 1

[models.research]
id = "haiku"

[models.implementation]
id = "sonnet"
effort = "medium"

[models.escalation]
id = "fable"
effort = "medium"

[execution]
max_attempts = 3
max_repairs_before_escalation = 1
max_wall_seconds = 120

[integrations]
greentopo = "off"
amont = "off"
amont_agent = "off"

[verification.profiles.default]
commands = []
"#;
    std::fs::write(world.repo.join("greenlift.toml"), policy).expect("policy");
    git(&world.repo, &["add", "greenlift.toml"]);
    git(&world.repo, &["commit", "-q", "-m", "policy"]);
    let hash = RepoPolicy::from_toml_str(policy)
        .expect("valid policy")
        .authority_hash();
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");

    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    assert_eq!(plan.status.code(), Some(0), "{}", text(&plan.stderr));
    let stdout = text(&plan.stdout);
    assert!(
        stdout.contains(
            "route: implementation / sonnet\neffort: sonnet@medium\n\
             on failure: repair sonnet@medium\nthen: escalation fable@medium\n"
        ),
        "the route line is unchanged and the ladder holds the effort: {stdout}"
    );
    let stderr = text(&plan.stderr);
    let held_lines: Vec<&str> = stderr
        .lines()
        .filter(|line| line.starts_with("repair effort held"))
        .collect();
    assert_eq!(
        held_lines,
        ["repair effort held: effort order unknown for sonnet"],
        "plan names exactly the models this run's ladder holds: {stderr}"
    );
    assert!(
        !stdout.contains("repair effort held"),
        "the advisory is on stderr, not stdout: {stdout}"
    );
    // `plan --json` carries the same ladder, one entry per rung.
    let json = world.greenlift(&["plan", "--task", task.to_str().unwrap(), "--json"]);
    assert_eq!(json.status.code(), Some(0), "{}", text(&json.stderr));
    let document: serde_json::Value =
        serde_json::from_str(text(&json.stdout).trim()).expect("plan --json is a document");
    let rungs = document["route"]["ladder"]["rungs"]
        .as_array()
        .expect("the route carries its ladder");
    let models: Vec<&str> = rungs
        .iter()
        .map(|rung| rung["model"].as_str().expect("a model"))
        .collect();
    assert_eq!(models, ["sonnet", "sonnet", "fable"], "{document}");
    let doctor = world.greenlift(&["doctor"]);
    assert!(
        text(&doctor.stdout)
            .contains("repair effort would be held (effort order unknown) for: sonnet, fable"),
        "doctor's effort finding says which repairs could be held: {}",
        text(&doctor.stdout)
    );
}

// relais#97: `plan` performs the same read-hint fingerprint check `run`
// performs in `assemble_context`, so a contract `run` would refuse is
// never routed by `plan` first.
//
// FALSIFY: comment out the `fingerprint_hints` check this scenario adds
// to `plan_command` (crates/greenlift/src/main.rs) and re-run — `plan`
// prints a route instead of `read_hint_unresolvable` while `run` still
// blocks, so this test fails. Restore the check before committing.
#[test]
fn plan_and_run_agree_on_an_unresolvable_read_hint() {
    let world = World::new("readhint");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let base_sha = git(&world.repo, &["rev-parse", "HEAD"]).trim().to_string();
    let task = world.write_task_with_read_hint(
        "task.json",
        "off",
        "src/does-not-exist.rs:1 — the entry point",
    );

    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    assert_eq!(plan.status.code(), Some(3), "{}", text(&plan.stderr));
    let plan_stderr = text(&plan.stderr);
    assert!(
        plan_stderr.contains("read_hint_unresolvable"),
        "{plan_stderr}"
    );
    assert!(
        plan_stderr.contains("src/does-not-exist.rs:1"),
        "names the unresolvable hint: {plan_stderr}"
    );
    assert!(
        plan_stderr.contains(&base_sha),
        "names the base revision: {plan_stderr}"
    );

    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(3), "{}", text(&run.stderr));
    let run_stderr = text(&run.stderr);
    assert!(
        run_stderr.contains("read_hint_unresolvable"),
        "{run_stderr}"
    );
    assert_eq!(world.worker_launches(), 0, "no worker was launched");

    // A contract whose hints all resolve: plan and run both proceed
    // past the check.
    let ok_task = world.write_task_with_read_hint("ok-task.json", "off", "src/main.rs");
    let plan = world.greenlift(&["plan", "--task", ok_task.to_str().unwrap()]);
    assert_eq!(plan.status.code(), Some(0), "{}", text(&plan.stderr));
    assert!(
        !text(&plan.stderr).contains("read_hint_unresolvable"),
        "{}",
        text(&plan.stderr)
    );
}

// SPEC §14: a worker cannot obtain acceptance by omitting a failed
// check or changing files outside scope; unknown contract fields are
// rejected.
#[test]
fn out_of_scope_edits_and_misspelled_controls_are_refused() {
    let world = World::new("scope");
    // The one-line overflow below is small; greenlift's small rule is off so
    // that a person still has to decide it.
    let hash = world.write_policy_with_execution(
        3,
        120,
        "widen_scope_small_max_files = 0\n",
        "[[verification.profiles.default.commands]]\n\
         argv = [\"sh\", \"-c\", \"test ! -f src/main.rs\"]\n\
         timeout_seconds = 30\n",
    );
    world.write_machine(&hash, "");
    // The fake sonnet worker writes src/tick-*.txt; a scope that excludes
    // src/ makes every candidate a scope violation.
    let path = world.root.join("narrow.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point",
            "base_ref": "HEAD",
            "write_scope": ["docs/**"],
            "acceptance": ["src/main.rs no longer exists"],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("task");
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    // needs_decision: a human has to decide, which is a different code
    // from "the contract you handed me is invalid" below (main.rs's
    // exit-code table).
    assert_eq!(run.status.code(), Some(8), "{}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains("scope_exceeded"),
        "{}",
        text(&run.stderr)
    );

    let typo = world.root.join("typo.json");
    std::fs::write(
        &typo,
        r#"{"schema_version":1,"kind":"change","objective":"x","base_ref":"HEAD","write_scope":["src/**"],"acceptance":["y"],"verification_profile":"default","reveiw":"off"}"#,
    )
    .expect("task");
    let plan = world.greenlift(&["plan", "--task", typo.to_str().unwrap()]);
    assert_eq!(plan.status.code(), Some(2));
    assert!(
        text(&plan.stderr).contains("unknown field `reveiw`"),
        "{}",
        text(&plan.stderr)
    );
}

// One small non-test file is answered by greenlift too, with its own code, and
// the CLI says so without calling the paths tests.
#[test]
fn a_small_source_overflow_prints_its_own_code_and_the_successor_command() {
    let world = World::new("widen-small");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let path = world.write_task_scoped("narrow", "a small one", "off", &["docs/**"]);
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    let stderr = text(&run.stderr);
    assert_eq!(run.status.code(), Some(7), "{stderr}");
    assert!(
        stderr.contains("cancelled (scope_widened_small)"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("widened the scope to the test paths"),
        "{stderr}"
    );
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("ledger");
    let decisions = ledger.answered_decisions().expect("decisions");
    assert_eq!(decisions.len(), 1, "{stderr}");
    assert_eq!(decisions[0].actor.as_deref(), Some("greenlift"));
    let intent = ledger
        .intent_of_decision(&decisions[0].run)
        .expect("read")
        .expect("a successor intent");
    assert!(
        stderr.contains(&format!("greenlift run --intent {}", intent.intent_id)),
        "{stderr}"
    );
}

// A scope overflow made only of tests is answered by greenlift itself (SPEC
// §8): the run's stderr names the successor intent and the command that
// launches it.
#[test]
fn a_tests_only_overflow_prints_the_successor_intent_and_the_command_to_run_it() {
    let world = World::new("widen");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let path = world.write_task_scoped("widen", "tests-only-please", "off", &["docs/**"]);
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    let stderr = text(&run.stderr);
    // The run ends cancelled (exit 7), the state the ledger holds.
    assert_eq!(run.status.code(), Some(7), "{stderr}");
    assert!(
        stderr.contains("cancelled (scope_widened_for_tests)"),
        "{stderr}"
    );
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("ledger");
    assert_eq!(
        ledger
            .run_status(&greenlift_core::ids::RunId::from_stored(
                world.only_run_id()
            ))
            .expect("status"),
        Some(greenlift_core::lifecycle::State::Cancelled),
        "{stderr}"
    );
    let decisions = ledger.answered_decisions().expect("decisions");
    assert_eq!(decisions.len(), 1, "{stderr}");
    assert_eq!(decisions[0].actor.as_deref(), Some("greenlift"));
    let intent = ledger
        .intent_of_decision(&decisions[0].run)
        .expect("read")
        .expect("a successor intent");
    assert!(stderr.contains(&intent.intent_id), "{stderr}");
    assert!(
        stderr.contains(&format!("greenlift run --intent {}", intent.intent_id)),
        "{stderr}"
    );
}

// The cancelled footer follows the candidate resolver's view of the ledger:
// a run that registered a candidate says so, and the ledger agrees.
#[test]
fn a_cancelled_run_with_a_registered_candidate_names_it_in_the_footer() {
    let world = World::new("cancelfooter");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let path = world.write_task_scoped("widen", "tests-only-please", "off", &["docs/**"]);
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    let stderr = text(&run.stderr);
    assert_eq!(run.status.code(), Some(7), "{stderr}");
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("ledger");
    let registered = ledger
        .candidate_attempts(&greenlift_core::ids::RunId::from_stored(
            world.only_run_id(),
        ))
        .expect("candidates");
    assert!(!registered.is_empty(), "{stderr}");
    assert!(
        stderr.contains("the preserved candidate and evidence are under"),
        "{stderr}"
    );
    assert!(!stderr.contains("archived partial work"), "{stderr}");
}

// A run cancelled through the coordinator while its worker is dispatched
// registers no candidate, so its last line must not claim a preserved one.
#[test]
fn a_cancelled_run_with_no_registered_candidate_gives_a_generic_footer() {
    let world = World::new("cancelnocand");
    let hash = world.write_policy_with_wall(3, 120);
    world.write_machine(&hash, "");
    let task = world.write_task_for(
        "task.json",
        "Remove the obsolete entry point (sleep-please)",
        "off",
    );
    let run = std::thread::scope(|scope| {
        let driver = scope.spawn(|| world.greenlift(&["run", "--task", task.to_str().unwrap()]));
        assert!(
            World::poll_until(|| world.worker_launches() >= 1, 60),
            "the worker was never dispatched"
        );
        let run_id = world.only_run_id();
        let cancel = world.greenlift(&["coordinator", "cancel", "--run", &run_id]);
        assert_eq!(
            cancel.status.code(),
            Some(0),
            "{}\n{}",
            text(&cancel.stdout),
            text(&cancel.stderr)
        );
        driver.join().expect("the run ends")
    });
    let stderr = text(&run.stderr);
    assert_eq!(run.status.code(), Some(7), "{stderr}");
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("ledger");
    let registered = ledger
        .candidate_attempts(&greenlift_core::ids::RunId::from_stored(
            world.only_run_id(),
        ))
        .expect("candidates");
    assert!(registered.is_empty(), "{registered:?}\n{stderr}");
    assert!(
        stderr.contains("archived partial work and evidence are under"),
        "{stderr}"
    );
    assert!(!stderr.contains("preserved candidate"), "{stderr}");
    world.stop_coordinator();
}

// The decision spine (SPEC-new): a run that reaches `needs_decision` opens
// a decision record nobody has answered, `report` lists it, `greenlift
// decide` answers it by name, and `report` no longer lists it — the
// resolution and its actor are on record for `explain` to show.
#[test]
fn a_run_awaiting_a_person_is_answered_by_decide_and_drops_off_the_open_list() {
    let world = World::new("decide");
    let hash = world.write_policy_stopping_on_scope(3);
    world.write_machine(&hash, "");
    let path = world.root.join("narrow.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point",
            "base_ref": "HEAD",
            "write_scope": ["docs/**"],
            "acceptance": ["src/main.rs no longer exists"],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("task");
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(8), "{}", text(&run.stderr));
    let run_id = world.only_run_id();

    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    let open: Vec<&str> = report["open_decisions"]
        .as_array()
        .expect("open_decisions is an array")
        .iter()
        .map(|decision| decision["run"].as_str().expect("run"))
        .collect();
    assert!(open.contains(&run_id.as_str()), "{report}");

    let decide = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "decided",
        "--actor",
        "orchestrator",
        "--note",
        "the scope was intentional; the task will be revised",
    ]);
    assert_eq!(decide.status.code(), Some(0), "{}", text(&decide.stderr));

    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert!(
        report["open_decisions"]
            .as_array()
            .expect("array")
            .is_empty(),
        "{report}"
    );

    let explain = world.greenlift(&["explain", &run_id]);
    let explained = text(&explain.stdout);
    assert!(explained.contains("decision_recorded"), "{explained}");
    assert!(explained.contains("orchestrator"), "{explained}");
    assert!(
        explained.contains("the scope was intentional"),
        "{explained}"
    );

    // The run is not waiting any more: `decided` ended it in `cancelled`
    // (a person's answer ends the run they answered), so a second answer
    // is refused by the state check itself, before it ever reaches the
    // decision row.
    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(report["runs"][0]["status"], "cancelled", "{report}");

    let redecide = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "decided",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        redecide.status.code(),
        Some(2),
        "{}",
        text(&redecide.stderr)
    );
    assert!(
        text(&redecide.stderr).contains("not waiting on a person"),
        "{}",
        text(&redecide.stderr)
    );
}

/// `greenlift evidence attach` records one row against a run and, when it
/// names one, the acceptance criterion it answers — and decides nothing:
/// no criterion is marked met, no state changes, no gap clears. It
/// refuses a run it does not know, and refuses a criterion id the run's
/// contract does not declare, naming the ids it does.
#[test]
fn evidence_attach_refuses_unknowns_and_records_what_it_is_told() {
    let world = World::new("evidence-attach");
    let hash = world.write_policy_stopping_on_scope(3);
    world.write_machine(&hash, "");
    let path = world.root.join("narrow.json");
    let statement = "src/main.rs no longer exists";
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point",
            "base_ref": "HEAD",
            "write_scope": ["docs/**"],
            "acceptance": [statement],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("task");
    // Scoped to docs/** while the criterion is about src/main.rs: the
    // cheapest way to a run that carries a real contract without waiting
    // on the fake worker to fix anything.
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(8), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    let criterion_id: greenlift_core::acceptance::AcceptanceEntry = statement.into();
    let criterion_id = criterion_id.id();

    let evidence_path = world.root.join("coverage.json");
    std::fs::write(&evidence_path, "{\"lines\": 100}").expect("evidence file");

    let unknown_run = world.greenlift(&[
        "evidence",
        "attach",
        "not-a-real-run",
        "--path",
        evidence_path.to_str().unwrap(),
    ]);
    assert_eq!(
        unknown_run.status.code(),
        Some(10),
        "{}",
        text(&unknown_run.stderr)
    );
    assert!(
        text(&unknown_run.stderr).contains("unknown run"),
        "{}",
        text(&unknown_run.stderr)
    );

    let unknown_criterion = world.greenlift(&[
        "evidence",
        "attach",
        &run_id,
        "--path",
        evidence_path.to_str().unwrap(),
        "--criterion",
        "not-a-real-id",
    ]);
    assert_eq!(
        unknown_criterion.status.code(),
        Some(2),
        "{}",
        text(&unknown_criterion.stderr)
    );
    assert!(
        text(&unknown_criterion.stderr).contains(&criterion_id),
        "the refusal names the ids the contract does declare: {}",
        text(&unknown_criterion.stderr)
    );

    let attach = world.greenlift(&[
        "evidence",
        "attach",
        &run_id,
        "--path",
        evidence_path.to_str().unwrap(),
        "--tool",
        "coverage-bot",
        "--external-id",
        "cov-42",
        "--subject",
        "src/main.rs",
        "--criterion",
        &criterion_id,
    ]);
    assert_eq!(attach.status.code(), Some(0), "{}", text(&attach.stderr));

    // Recording never decides: the run is still exactly where it was,
    // waiting on a person, not settled by the evidence just attached.
    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    let open: Vec<&str> = report["open_decisions"]
        .as_array()
        .expect("open_decisions is an array")
        .iter()
        .map(|decision| decision["run"].as_str().expect("run"))
        .collect();
    assert!(open.contains(&run_id.as_str()), "{report}");

    let explain = world.greenlift(&["explain", &run_id]);
    let explained = text(&explain.stdout);
    assert!(explained.contains("external_attestation"), "{explained}");
    assert!(explained.contains("coverage-bot"), "{explained}");
    assert!(explained.contains(&criterion_id), "{explained}");

    // A RELATIVE `--path` is stored the way every other evidence row is
    // stored: absolute. The runner joins its artifacts directory and
    // `decide` joins the runs directory, and `explain` prints them all
    // together — a row saying `report.json` resolves from whatever
    // directory the person happened to be in, which is no directory at
    // all by the time anyone reads it back. `greenlift` runs with the repo
    // as its cwd here, so this is the path a person would actually type.
    std::fs::write(world.repo.join("report.json"), "{}").expect("relative evidence file");
    let relative = world.greenlift(&[
        "evidence",
        "attach",
        &run_id,
        "--path",
        "report.json",
        "--tool",
        "coverage-bot",
    ]);
    assert_eq!(
        relative.status.code(),
        Some(0),
        "{}",
        text(&relative.stderr)
    );

    let explain = world.greenlift(&["explain", &run_id]);
    let explained = text(&explain.stdout);
    let recorded = explained
        .lines()
        .find(|line| line.contains("report.json"))
        .expect("the attached row is printed: {explained}");
    assert!(
        recorded.contains(
            &world
                .repo
                .canonicalize()
                .expect("repo")
                .display()
                .to_string()
        ),
        "a relative path is recorded absolute, like every other evidence row: {recorded}"
    );
}

/// A fake `amont` on PATH, logging every invocation verbatim so a
/// scenario can assert exactly which command greenlift ran — the point of
/// this whole mechanism being that the gate and its attestation stay
/// amont's to own: greenlift asks `amont attest covered`, and reads
/// nothing else (SPEC §10, §18).
struct FakeAmont {
    bin_dir: PathBuf,
    invocations_log: PathBuf,
}

impl FakeAmont {
    /// `covered_gates`: the gate names `attest covered` prints, exactly
    /// as the real command does — it prints the names a valid signed
    /// attestation covers and IGNORES any argument, so a fake that
    /// echoed a phrase instead would let greenlift conclude "covered" from
    /// output naming no gate at all. An empty list is amont's fail-open
    /// answer: prints nothing, still exits 0.
    fn new(root: &Path, covered_gates: &[&str]) -> Self {
        let bin_dir = root.join("amont-bin");
        std::fs::create_dir_all(&bin_dir).expect("amont bin dir");
        let invocations_log = root.join("amont-invocations.log");
        let script = format!(
            "#!/bin/sh\necho \"$@\" >> {log}\nif [ \"$1\" = attest ] && [ \"$2\" = covered ]; then\n{body}exit 0\nfi\nexit 1\n",
            log = shell_quote(&invocations_log),
            body = if covered_gates.is_empty() {
                String::new()
            } else {
                format!("  echo '{}'\n", covered_gates.join(" "))
            },
        );
        let path = bin_dir.join("amont");
        std::fs::write(&path, script).expect("fake amont");
        let mut mode = std::fs::metadata(&path).expect("meta").permissions();
        use std::os::unix::fs::PermissionsExt;
        mode.set_mode(0o755);
        std::fs::set_permissions(&path, mode).expect("chmod");
        Self {
            bin_dir,
            invocations_log,
        }
    }

    /// `PATH`, with this fake `amont` found before any real one.
    fn path_env(&self) -> String {
        format!(
            "{}:{}",
            self.bin_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        )
    }

    fn invocations(&self) -> Vec<String> {
        std::fs::read_to_string(&self.invocations_log)
            .map(|log| log.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }
}

fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
}

/// A contract can name an amont gate as a mandatory criterion's evidence,
/// and greenlift settles it by asking amont's own documented interface —
/// `amont attest covered <gate>`, on the candidate's own tree — never by
/// reading git notes or verifying a signature itself. When amont reports
/// the gate covered, the criterion is met, the run accepts, and an
/// external-attestation evidence row records amont as the tool and the
/// candidate sha as the subject against the criterion it answers (SPEC
/// §10, §18, §12).
#[test]
fn an_amont_gate_criterion_is_settled_through_amonts_own_interface() {
    let world = World::new("amont-gate-covered");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let gate = "pre-push-cargo-test";
    // Other gates are covered too: greenlift must find THIS one by name,
    // not conclude "covered" from the list being non-empty.
    let amont = FakeAmont::new(
        &world.root,
        &["pre-push-secrets", gate, "pre-push-audit-rust"],
    );
    let path = world.root.join("gate.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point",
            "base_ref": "HEAD",
            "write_scope": ["src/**"],
            "acceptance": [{
                "statement": "the pre-push cargo test gate covers this candidate",
                "evidence": {"kind": "amont_gate", "gate": gate},
            }],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("task");

    let run = world.greenlift_with_env(
        &["run", "--task", path.to_str().unwrap()],
        &[("PATH", &amont.path_env())],
    );
    let stdout = text(&run.stdout);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{stdout}\n{}",
        text(&run.stderr)
    );

    // greenlift asked amont's own documented interface — never git notes,
    // never a signature verifier.
    let invocations = amont.invocations();
    assert!(
        invocations.iter().any(|line| line == "attest covered"),
        "greenlift must run `amont attest covered` — with NO gate argument, since the \
         command ignores one and prints every covered gate — got: {invocations:?}"
    );
    assert!(
        invocations
            .iter()
            .all(|line| !line.contains("notes") && !line.contains("ssh-keygen")),
        "greenlift must never reach for git notes or a signature verifier: {invocations:?}"
    );

    let run_id = World::run_id_of(&stdout);
    let run_dir = world.state.join("runs").join(&run_id);
    let receipt: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(run_dir.join("receipt.json")).expect("receipt"),
    )
    .expect("json");
    let criteria = receipt["criteria"].as_array().expect("criteria array");
    let criterion = criteria
        .iter()
        .find(|c| c["evidence"]["gate"] == gate)
        .expect("the amont-gate criterion is in the receipt");
    assert_eq!(criterion["met"], true, "{receipt}");
    assert_eq!(criterion["evidence"]["kind"], "amont_gate", "{receipt}");

    let explain = world.greenlift(&["explain", &run_id]);
    let explained = text(&explain.stdout);
    assert!(
        explained.contains("external_attestation") && explained.contains("via amont"),
        "the covering gate is recorded as external attestation evidence naming amont: {explained}"
    );
}

/// amont's own interface is fail-open by design — it prints nothing and
/// exits 0 whether an attestation is absent or its signature failed to
/// verify. greenlift must never read that as a pass: a mandatory criterion
/// naming a gate amont does not report as covered becomes a gap in the
/// same verification report every other gap goes through, and the gap's
/// message says it cannot tell which of the two amont meant, naming
/// `amont attest covered` as the command a person can run to see the
/// same answer (SPEC §10, §18).
#[test]
fn an_uncovered_amont_gate_is_a_gap_not_a_silent_pass() {
    let world = World::new("amont-gate-uncovered");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let gate = "pre-push-cargo-test";
    // The sharp case: amont reports a perfectly good attestation, for
    // gates that are NOT this one. Reading "did it print anything" as
    // the answer accepted the run here.
    let amont = FakeAmont::new(&world.root, &["pre-push-secrets", "pre-push-audit-rust"]);
    let path = world.root.join("gate.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point",
            "base_ref": "HEAD",
            "write_scope": ["src/**"],
            "acceptance": [{
                "statement": "the pre-push cargo test gate covers this candidate",
                "evidence": {"kind": "amont_gate", "gate": gate},
            }],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("task");

    let run = world.greenlift_with_env(
        &["run", "--task", path.to_str().unwrap()],
        &[("PATH", &amont.path_env())],
    );
    let stderr = text(&run.stderr);
    assert_eq!(
        run.status.code(),
        Some(8),
        "{stderr}\n{}",
        text(&run.stdout)
    );
    assert!(
        stderr.contains(&format!("amont gate `{gate}`"))
            && stderr.contains("amont attest covered")
            && stderr.contains("cannot tell"),
        "{stderr}"
    );
    let invocations = amont.invocations();
    assert!(
        invocations.iter().any(|line| line == "attest covered"),
        "greenlift must still have asked amont, even though the answer was no: {invocations:?}"
    );
}

/// A person's answer ends the run they answered (SPEC §9): `approve`
/// assigns `accepted`, and every other answer — `reject`, `revise`,
/// `decided`, `abandon` — assigns `cancelled`. All five raise their
/// decision the same way here and each gets a run of its own so one
/// answer's transition cannot be read off another's. A scope-exceeded
/// stop is the exception for `approve`: it is refused (SPEC §8).
#[test]
fn every_decide_answer_ends_the_run_they_answered_with_its_own_terminal_status() {
    let answers: [(&str, &str); 5] = [
        ("approve", "accepted"),
        ("reject", "cancelled"),
        ("revise", "cancelled"),
        ("decided", "cancelled"),
        ("abandon", "cancelled"),
    ];
    for (answer, expected_status) in answers {
        let world = World::new(&format!("decide-{answer}"));
        let hash = world.write_policy_stopping_on_scope(3);
        world.write_machine(&hash, "");
        let path = world.root.join("narrow.json");
        std::fs::write(
            &path,
            serde_json::json!({
                "schema_version": 1,
                "kind": "change",
                "objective": "Remove the entry point",
                "base_ref": "HEAD",
                "write_scope": ["docs/**"],
                "acceptance": ["src/main.rs no longer exists"],
                "verification_profile": "default",
                "review": "off",
            })
            .to_string(),
        )
        .expect("task");
        let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
        assert_eq!(
            run.status.code(),
            Some(8),
            "{answer}: {}",
            text(&run.stderr)
        );
        let run_id = world.only_run_id();

        let decide = world.greenlift(&[
            "decide",
            &run_id,
            "--answer",
            answer,
            "--actor",
            "orchestrator",
        ]);
        if answer == "approve" {
            // A scope violation is never approved (SPEC §8): the answer is
            // refused and the run stays open.
            assert_eq!(
                decide.status.code(),
                Some(2),
                "{answer}: {}",
                text(&decide.stderr)
            );
            continue;
        }
        assert_eq!(
            decide.status.code(),
            Some(0),
            "{answer}: {}",
            text(&decide.stderr)
        );

        let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
        let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
        assert_eq!(
            report["runs"][0]["status"], expected_status,
            "{answer}: {report}"
        );
    }
}

/// A mandatory criterion whose evidence is a human sign-off stops the
/// run `needs_decision` naming the gap, without a reviewer ever running
/// — even though policy requires one for every other candidate — and is
/// cleared by nothing but `greenlift decide --answer approve --criterion
/// <id>` (SPEC §10). That answer also assigns `accepted` (a person's
/// answer, not greenlift's own checks) and re-seals the receipt the runner
/// had already prepared, so `greenlift feedback` — which only ever accepts
/// an ACCEPTED run with a receipt — accepts it exactly like a
/// greenlift-accepted one. An unknown criterion id is refused first, naming
/// the ids the contract actually declares.
// Unix only: the sign-off is `--actor person`, which greenlift accepts only
// from a terminal, and the test makes one with `script(1)`; Windows has no
// equivalent a test can drive. The refusals themselves run everywhere
// (tests/it/decide_actor.rs).
#[cfg(unix)]
#[test]
fn a_human_sign_off_gap_is_cleared_only_by_decide_and_then_feedback_accepts_it() {
    let world = World::new("signoff");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let statement = "a person signed off on the migration";
    let entry: greenlift_core::acceptance::AcceptanceEntry =
        serde_json::from_value(serde_json::json!({
            "statement": statement,
            "evidence": {"kind": "human_sign_off"},
        }))
        .expect("parses");
    let criterion_id = entry.id();
    // A second criterion the contract settles some OTHER way, to prove a
    // sign-off cannot answer it.
    let tested = "the entry point's absence is covered by a test";
    let tested_entry: greenlift_core::acceptance::AcceptanceEntry =
        serde_json::from_value(serde_json::json!({
            "statement": tested,
            "evidence": {"kind": "test", "authorship": "model_added"},
        }))
        .expect("parses");
    let path = world.root.join("signoff.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point, an easy one",
            "base_ref": "HEAD",
            "write_scope": ["src/**"],
            "acceptance": [
                {"statement": statement, "evidence": {"kind": "human_sign_off"}},
                {"statement": tested, "evidence": {"kind": "test", "authorship": "model_added"}},
            ],
            "verification_profile": "default",
            "review": "required",
        })
        .to_string(),
    )
    .expect("task");
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(8), "{}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains("human sign-off"),
        "{}",
        text(&run.stderr)
    );
    let run_id = world.only_run_id();
    assert_eq!(
        world.worker_launches(),
        1,
        "the checks passed; nothing but the sign-off gap remained, so no reviewer ran"
    );

    let bad_criterion = world.greenlift_on_a_terminal(&[
        "decide",
        &run_id,
        "--answer",
        "approve",
        "--actor",
        "person",
        "--criterion",
        "not-a-real-id",
    ]);
    assert_eq!(
        bad_criterion.status.code(),
        Some(2),
        "{}",
        text(&bad_criterion.stderr)
    );
    assert!(
        text(&bad_criterion.stderr).contains(&criterion_id),
        "the refusal names the ids the contract does declare: {}",
        text(&bad_criterion.stderr)
    );

    // A criterion the contract settles some OTHER way cannot be signed
    // off either: doing so would re-seal the receipt claiming a person
    // settled what a test was declared to settle — the second acceptance
    // path this mechanism exists to refuse. The id is real and the
    // contract does declare it, so only the evidence kind refuses it.
    let wrong_kind = world.greenlift_on_a_terminal(&[
        "decide",
        &run_id,
        "--answer",
        "approve",
        "--actor",
        "person",
        "--criterion",
        &tested_entry.id(),
    ]);
    assert_eq!(
        wrong_kind.status.code(),
        Some(2),
        "{}",
        text(&wrong_kind.stderr)
    );
    assert!(
        text(&wrong_kind.stderr).contains("not settled by a human sign-off"),
        "{}",
        text(&wrong_kind.stderr)
    );

    let decide = world.greenlift_on_a_terminal(&[
        "decide",
        &run_id,
        "--answer",
        "approve",
        "--actor",
        "person",
        "--note",
        "looks fine",
        "--criterion",
        &criterion_id,
    ]);
    assert_eq!(decide.status.code(), Some(0), "{}", text(&decide.stderr));

    let report = world.greenlift(&["report", "--since", "2000-01-01", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&text(&report.stdout)).expect("json");
    assert_eq!(report["runs"][0]["status"], "accepted", "{report}");

    // The receipt the runner had already stored is RE-SEALED, not joined
    // by a second one: the criterion is met by the sign-off, the gap it
    // raised is gone, and the outcome now agrees with the run's own
    // state. A receipt still reading `needs_decision` beside an accepted
    // run would be two records of one fact disagreeing.
    let receipt: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(world.state.join("runs").join(&run_id).join("receipt.json"))
            .expect("receipt"),
    )
    .expect("json");
    assert_eq!(receipt["outcome"], "accepted", "{receipt}");
    assert_eq!(
        receipt["verification"]["gaps"],
        serde_json::json!([]),
        "the answered gap is no longer named: {receipt}"
    );
    let signed = receipt["criteria"]
        .as_array()
        .expect("criteria")
        .iter()
        .find(|criterion| criterion["id"] == criterion_id.as_str())
        .expect("the signed criterion is in the receipt");
    assert_eq!(signed["met"], true, "{signed}");
    assert_eq!(signed["evidence"]["kind"], "human_sign_off", "{signed}");

    let feedback = world.greenlift(&[
        "feedback",
        &run_id,
        "--outcome",
        "accepted",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(
        feedback.status.code(),
        Some(0),
        "a person-approved run is accepted exactly like a greenlift-accepted one: {}",
        text(&feedback.stderr)
    );
}

/// A run stopped on `scope_exceeded` (SPEC §8, §9) reaches `needs_decision`
/// before the runner ever writes a receipt. `greenlift decide --answer approve`
/// refuses it — a scope violation is never accepted — so the run stays
/// open, and `greenlift feedback` has no accepted run to record against.
#[test]
fn approving_a_scope_exceeded_run_is_refused_and_feedback_finds_it_unaccepted() {
    let world = World::new("feedback-no-receipt");
    let hash = world.write_policy_stopping_on_scope(3);
    world.write_machine(&hash, "");
    let path = world.root.join("narrow.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point",
            "base_ref": "HEAD",
            "write_scope": ["docs/**"],
            "acceptance": ["src/main.rs no longer exists"],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("task");
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(8), "{}", text(&run.stderr));
    let run_id = world.only_run_id();

    let receipt_path = world.state.join("runs").join(&run_id).join("receipt.json");
    assert!(
        !receipt_path.exists(),
        "a scope-exceeded run has nothing to seal yet: {}",
        receipt_path.display()
    );

    let decide = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "approve",
        "--actor",
        "orchestrator",
    ]);
    assert_eq!(decide.status.code(), Some(2), "{}", text(&decide.stderr));
    assert!(
        text(&decide.stderr).contains("never approved"),
        "{}",
        text(&decide.stderr)
    );

    let feedback = world.greenlift(&[
        "feedback",
        &run_id,
        "--outcome",
        "accepted",
        "--actor",
        "orchestrator",
    ]);
    assert_ne!(
        feedback.status.code(),
        Some(0),
        "a refused approval leaves no accepted run to give feedback on: {}",
        text(&feedback.stderr)
    );
}

// SPEC §17, §21: execute → verify → label → build dataset → train →
// evaluate → promote → route. The loop closes: a promoted artifact is
// what `plan` and `run` consult, and it says so.
#[test]
fn the_learning_loop_closes_from_runs_to_a_learned_route() {
    let world = World::new("learn");
    let hash = world.write_policy(3);
    // Twelve runs is a scenario, not a corpus: the shipped promotion
    // gates want twenty held-out records supporting the selected route
    // before they call an artifact evidence-backed. This scenario proves
    // the LOOP closes, so it lowers that threshold explicitly — which is
    // also what makes the setting visible as the knob it is.
    world.write_machine(
        &hash,
        "[routing]\nmin_supported_test_records = 1\nmax_abstention_rate = 1.0\n",
    );
    // Twelve distinct easy tasks the cheap tier solves outright: twelve
    // families, all accepted without escalation.
    for n in 0..12 {
        let path = world.root.join(format!("easy-{n}.json"));
        std::fs::write(
            &path,
            serde_json::json!({
                "schema_version": 1,
                "kind": "change",
                "objective": format!("Remove the entry point, an easy one, variant {n} {}", ["alpha","beta","gamma","delta","eps","zeta","eta","theta","iota","kappa","lambda","mu"][n]),
                "base_ref": "HEAD",
                "write_scope": ["src/**"],
                "acceptance": ["src/main.rs no longer exists"],
                "verification_profile": "default",
                "review": "off",
            })
            .to_string(),
        )
        .expect("task");
        let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
        assert_eq!(run.status.code(), Some(0), "{}", text(&run.stderr));
        let receipt_attempts = World::run_id_of(&text(&run.stdout));
        let _ = receipt_attempts;
    }
    let built = world.greenlift(&["dataset", "build"]);
    assert_eq!(built.status.code(), Some(0), "{}", text(&built.stderr));
    assert!(
        text(&built.stdout).contains("12 accepted-without-escalation"),
        "{}",
        text(&built.stdout)
    );
    let trained = world.greenlift(&["train"]);
    let trained_out = text(&trained.stdout);
    assert_eq!(
        trained.status.code(),
        Some(0),
        "{trained_out}
{}",
        text(&trained.stderr)
    );
    assert!(trained_out.contains("gates: PASSED"), "{trained_out}");
    let artifact = trained_out
        .lines()
        .find_map(|line| line.strip_prefix("candidate artifact: "))
        .expect("artifact id")
        .trim()
        .to_string();
    let evaluated = world.greenlift(&["evaluate", "--artifact", &artifact]);
    assert_eq!(
        evaluated.status.code(),
        Some(0),
        "{}",
        text(&evaluated.stderr)
    );
    let promoted = world.greenlift(&["promote", &artifact]);
    assert_eq!(
        promoted.status.code(),
        Some(0),
        "promotion reads the evaluator's own report: {}",
        text(&promoted.stderr)
    );
    // The next plan is routed by the artifact, and says which one.
    let task = world.write_task("next.json", "off");
    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    let planned = text(&plan.stdout);
    assert_eq!(
        plan.status.code(),
        Some(0),
        "{planned}
{}",
        text(&plan.stderr)
    );
    assert!(
        planned.contains(&format!("learned artifact {artifact}")),
        "{planned}"
    );
    // Learned routing can be switched off without touching anything else.
    world.write_machine(
        &hash,
        "[routing]\nlearned_enabled = false\nmin_supported_test_records = 1\n",
    );
    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    assert!(
        text(&plan.stdout).contains("cold start"),
        "{}",
        text(&plan.stdout)
    );
}

// SPEC §23: cancelling one run through the coordinator leaves the
// machine usable, and a stopped coordinator does not take the ledger
// with it.
#[test]
fn coordinator_cancel_and_stop_leave_state_consistent() {
    let world = World::new("coord");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(0), "{}", text(&run.stderr));
    // A run that is not on record is the CLI's unknown-run status (10).
    let cancel = world.greenlift(&["coordinator", "cancel", "--run", "not-a-run"]);
    assert_eq!(cancel.status.code(), Some(10), "{}", text(&cancel.stderr));
    let stop = world.greenlift(&["coordinator", "stop"]);
    assert_eq!(stop.status.code(), Some(0));
    // The daemon unlinks its endpoint as it exits: wait for that rather
    // than for a fixed 200 ms, which was both a guess and a flake (C15).
    let socket = world.state.join("greenlift.sock");
    assert!(
        World::wait_for_gone(&socket, 10),
        "the coordinator asked to stop should have unlinked {}",
        socket.display()
    );
    let status = world.greenlift(&["coordinator", "status"]);
    assert!(
        text(&status.stdout).contains("no coordinator"),
        "{}",
        text(&status.stdout)
    );
    // Under --json the absent case is a document too, with the client's
    // own error carried in it — never an English sentence a parser would
    // choke on (C3).
    let json = world.greenlift(&["coordinator", "status", "--json"]);
    assert_eq!(json.status.code(), Some(0), "{}", text(&json.stderr));
    let document: serde_json::Value =
        serde_json::from_str(text(&json.stdout).trim()).expect("stdout is JSON in every state");
    assert_eq!(document["coordinator"], "absent", "{document}");
    assert!(
        document["cause"].as_str().is_some_and(|c| !c.is_empty()),
        "the reason nothing answered is carried: {document}"
    );
    let listing = world.greenlift(&["status"]);
    assert!(
        text(&listing.stdout).contains("accepted"),
        "{}",
        text(&listing.stdout)
    );
    // The next run starts a fresh coordinator by itself.
    let again = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
}

// SPEC §8, §11: every dispatch of a run is a native agent the plugin starts,
// the worker and the reviewer alike, so greenlift launches nothing itself: the
// harness is started only as the plugin starts it, with no dollar flag, no
// deny list and no permission-mode or bypass flag on the argv.
#[test]
fn a_run_launches_no_harness_itself_and_no_bypass_ever_appears() {
    let world = World::new("argv");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "[spending]\nper_run_micros = 2500000\n");
    let task = world.write_task_for("task.json", "an easy one", "required");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(0), "{}", text(&run.stderr));
    // The last harness launch of the run is the reviewer's, as the plugin
    // starts it.
    let argv = std::fs::read_to_string(world.root.join("argv-last.log")).expect("argv log");
    let args: Vec<&str> = argv.lines().collect();
    assert_eq!(args[0], "-p", "{argv}");
    assert!(!args.contains(&"--max-budget-usd"), "{argv}");
    assert!(!args.contains(&"--disallowed-tools"), "{argv}");
    assert!(
        !argv.contains("permission-mode") && !argv.contains("dangerously"),
        "{argv}"
    );
}

// SPEC §14: interrupted execution resumes without duplicate live workers
// or blind command replay. A worker that outlives the run's wall clock is
// killed with no terminal result: the run is `interrupted`, and `resume`
// reconciles it without starting a second worker.
#[test]
fn an_interrupted_worker_is_reconciled_by_resume_without_a_second_worker() {
    let world = World::new("intr");
    // Six seconds is long enough to reach the dispatch and far short of
    // the fake worker's sixty-second sleep.
    let hash = world.write_policy_with_wall(3, 6);
    world.write_machine(&hash, "");
    let task = world.write_task_for(
        "task.json",
        "Remove the obsolete entry point (sleep-please)",
        "off",
    );

    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stderr = text(&run.stderr);
    assert_eq!(run.status.code(), Some(6), "{stderr}");
    assert!(
        outcome_after_session_line(&stderr).starts_with("interrupted:"),
        "{stderr}"
    );
    let run_id = world.only_run_id();
    assert!(
        stderr.contains(&format!("greenlift resume {run_id}")),
        "the run says how to reconcile itself: {stderr}"
    );
    assert_eq!(
        world.worker_launches(),
        1,
        "one worker was launched and killed"
    );

    // Resume reconciles what is provably dead and reports the state; it
    // never re-dispatches, and it never replays a command whose side
    // effects are unknown.
    let resume = world.greenlift(&["resume", &run_id]);
    let resumed = text(&resume.stdout);
    assert!(
        resumed.contains("interrupted"),
        "resume reports the reconciled state: {resumed}"
    );
    assert_eq!(
        world.worker_launches(),
        1,
        "resume must not launch a second worker"
    );
    // The evidence is preserved, not cleaned up behind the failure.
    assert!(world.run_dir(&run_id).join("manifest.json").is_file());
}

// SPEC §8: a run that ends without acceptance keeps a NAMED candidate,
// not a directory — the runner retires the worktree at its terminal
// state — and a worktree left behind anyway (an older release, a
// retirement that failed) is retired by `resume --retire`: whatever it
// holds that no candidate does becomes `…/final` and a patch first.
#[test]
fn a_leftover_worktree_is_retired_by_resume_with_its_tree_named() {
    let world = World::new("retire");
    // One attempt, no allowance: sonnet churns once and the ceiling
    // ends the run without a candidate anyone accepted.
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stderr = text(&run.stderr);
    assert_eq!(run.status.code(), Some(5), "{stderr}");
    let run_id = world.only_run_id();
    assert!(
        !world.worktree(&run_id).exists(),
        "the runner retired the worktree at the run's end"
    );
    assert!(
        world.run_dir(&run_id).join("candidate-1.patch").is_file(),
        "the attempt's candidate is its patch"
    );
    let explained = text(&world.greenlift(&["explain", &run_id]).stdout);
    assert!(explained.contains("worktree_retired"), "{explained}");

    // A leftover, as an older release left them: the run's worktree
    // directory, holding an edit no candidate has.
    let leftover = world.worktree(&run_id);
    git(
        &world.repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &leftover.to_string_lossy(),
            "HEAD",
        ],
    );
    std::fs::write(leftover.join("src/leftover.rs"), "// never exported\n").expect("write");
    // `doctor` counts it and names the sweep; a leftover is never a
    // blocker, so the finding is a warning.
    let worktrees_finding = |world: &World| -> serde_json::Value {
        let report: serde_json::Value =
            serde_json::from_str(text(&world.greenlift(&["doctor", "--json"]).stdout).trim())
                .expect("doctor --json is a document");
        report["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .find(|f| f["component"] == "worktrees")
            .unwrap_or_else(|| panic!("no `worktrees` finding in {report}"))
            .clone()
    };
    let before = worktrees_finding(&world);
    assert_eq!(before["level"], "warn", "{before}");
    let detail = before["detail"].as_str().expect("detail");
    assert!(detail.starts_with("1 run worktree(s) retained"), "{detail}");
    assert!(detail.contains("greenlift resume --retire"), "{detail}");
    let nothing_to_do = world.greenlift(&["resume", "--retire", "--all"]);
    let swept = text(&nothing_to_do.stdout);
    assert_eq!(
        nothing_to_do.status.code(),
        Some(0),
        "{swept}\n{}",
        text(&nothing_to_do.stderr)
    );
    let final_ref = format!("refs/greenlift/candidates/{run_id}/final");
    assert!(
        swept.contains(&format!("{run_id}: retired")) && swept.contains(&final_ref),
        "the run, the ref and the bytes are reported: {swept}"
    );
    assert!(swept.contains("bytes reclaimed"), "{swept}");
    assert!(!leftover.exists(), "the leftover is gone");
    assert_eq!(
        git(
            &world.repo,
            &["show", &format!("{final_ref}:src/leftover.rs")]
        ),
        "// never exported\n",
        "and its tree survives as the run's final candidate"
    );
    assert!(
        world
            .run_dir(&run_id)
            .join("candidate-final.patch")
            .is_file(),
        "with the patch beside the run's evidence"
    );
    let listed = git(&world.repo, &["worktree", "list"]);
    assert!(!listed.contains(&run_id), "{listed}");
    let after = worktrees_finding(&world);
    assert_eq!(after["level"], "ok", "{after}");
    // Nothing left: the sweep says so and exits 0.
    let again = world.greenlift(&["resume", "--retire"]);
    assert_eq!(again.status.code(), Some(0));
    assert!(
        text(&again.stdout).contains("no run worktree is retained"),
        "{}",
        text(&again.stdout)
    );
    // The single-run form answers the same way for a run with nothing
    // retained, and keeps the existing semantics for the run itself.
    let one = world.greenlift(&["resume", &run_id, "--retire"]);
    let one_out = text(&one.stdout);
    assert_eq!(one.status.code(), Some(0), "{one_out}");
    assert!(one_out.contains("already terminal"), "{one_out}");
    assert!(one_out.contains("no worktree is retained"), "{one_out}");
}

// An in-place run that died leaves a marker in the git directory of the
// worktree it edited, and that worktree is the person's own, so the state
// directory never lists it. `resume --retire` with no run id finds the marker
// in the worktrees of the repository it runs in, exports the edit no
// candidate holds, puts the tree back and removes the marker (ADR-0008,
// ADR-0009). The directory itself stays.
#[test]
fn resume_retire_with_no_id_finishes_an_interrupted_in_place_run() {
    let world = World::new("retire-in-place");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();

    // What a run killed mid-way leaves: its marker and its edit in the tree.
    let head = git(&world.repo, &["rev-parse", "HEAD"]).trim().to_string();
    let listing = git(&world.repo, &["ls-files", "-s"]).trim().to_string();
    let markers = world.repo.join(".git/greenlift-inplace");
    std::fs::create_dir_all(&markers).expect("mkdir");
    let marker = markers.join(format!("{run_id}.json"));
    std::fs::write(
        &marker,
        serde_json::json!({
            "run": run_id,
            "stage": "running",
            "head_symbolic": null,
            "head_sha": head,
            "start": head,
            "index_listing": listing,
            "target": null,
            "exported": null,
        })
        .to_string(),
    )
    .expect("marker");
    let edit = world.repo.join("src/in_place_edit.rs");
    std::fs::write(&edit, "// the dead run's edit\n").expect("edit");

    let out = world.greenlift(&["resume", "--retire"]);
    let said = text(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{said}\n{}", text(&out.stderr));
    assert!(said.contains(&format!("{run_id}: restored to")), "{said}");
    assert!(said.contains("directory kept"), "{said}");
    assert!(!edit.exists(), "the tree is back as it was found");
    assert!(
        world.repo.join("src/main.rs").exists(),
        "and the directory stays"
    );
    assert_eq!(
        git(
            &world.repo,
            &[
                "show",
                &format!("refs/greenlift/candidates/{run_id}/final:src/in_place_edit.rs")
            ]
        ),
        "// the dead run's edit\n",
        "the edit survives as the run's final candidate"
    );
    assert!(!marker.exists(), "the marker goes last");

    // Nothing left: the sweep says so and exits 0.
    let again = world.greenlift(&["resume", "--retire"]);
    assert_eq!(again.status.code(), Some(0));
    assert!(
        text(&again.stdout).contains("no run worktree is retained"),
        "{}",
        text(&again.stdout)
    );
}

// SPEC §12: a non-terminal run whose driver is gone (its events.jsonl silent
// past the attempt wall time plus a margin) is interrupted as `driver_gone`
// and its worktree retired; one silent for less is kept.
fn make_non_terminal(world: &World, run_id: &str, events_age: std::time::Duration) {
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    let run = greenlift_core::ids::RunId::from_stored(run_id);
    let from = ledger.run_status(&run).expect("status");
    ledger
        .record_transition(&greenlift_ledger::Transition {
            run_id: run.clone(),
            attempt_id: None,
            from_state: from,
            to_state: greenlift_core::lifecycle::State::Running,
            reason: "worker_dispatched".into(),
            detail: None,
            at: greenlift_ledger::now_rfc3339(),
        })
        .expect("running");
    let events = world.run_dir(run_id).join("events.jsonl");
    if !events.exists() {
        std::fs::write(&events, "{}\n").expect("events");
    }
    std::fs::File::options()
        .write(true)
        .open(&events)
        .expect("open events")
        .set_modified(std::time::SystemTime::now() - events_age)
        .expect("age events");
}

fn leftover_worktree(world: &World, run_id: &str) -> PathBuf {
    let leftover = world.worktree(run_id);
    git(
        &world.repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &leftover.to_string_lossy(),
            "HEAD",
        ],
    );
    std::fs::write(leftover.join("src/leftover.rs"), "// never exported\n").expect("write");
    leftover
}

#[test]
fn an_orphaned_run_is_interrupted_and_its_worktree_retired() {
    let world = World::new("orphan");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();

    // Silent for a minute: a live driver may be between events; kept.
    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(60));
    let leftover = leftover_worktree(&world, &run_id);
    let kept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&kept.stdout);
    assert!(out.contains("kept, the run is running"), "{out}");
    assert!(leftover.exists());

    // Silent for three hours: the driver is gone.
    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(3 * 3600));
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&swept.stdout);
    assert_eq!(
        swept.status.code(),
        Some(0),
        "{out}\n{}",
        text(&swept.stderr)
    );
    assert!(out.contains("-> interrupted"), "{out}");
    assert!(out.contains(&format!("{run_id}: retired")), "{out}");
    assert!(!leftover.exists(), "the worktree is retired");
    let explained = text(&world.greenlift(&["explain", &run_id]).stdout);
    assert!(explained.contains("driver_gone"), "{explained}");
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    assert_eq!(
        ledger
            .run_status(&greenlift_core::ids::RunId::from_stored(&run_id))
            .expect("status"),
        Some(greenlift_core::lifecycle::State::Interrupted)
    );
}

#[cfg(unix)]
#[test]
fn an_orphan_whose_events_cannot_be_written_is_still_interrupted_and_retired() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new("orphanevents");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(3 * 3600));
    let leftover = leftover_worktree(&world, &run_id);
    let events = world.state.join("runs").join(&run_id).join("events.jsonl");
    let mode = |path: &std::path::Path, bits| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).expect("chmod");
    };
    mode(&events, 0o444);
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    mode(&events, 0o644);
    let out = text(&swept.stdout);
    assert_eq!(
        swept.status.code(),
        Some(0),
        "{out}\n{}",
        text(&swept.stderr)
    );
    assert!(!leftover.exists(), "the worktree is retired: {out}");
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    assert_eq!(
        ledger
            .run_status(&greenlift_core::ids::RunId::from_stored(&run_id))
            .expect("status"),
        Some(greenlift_core::lifecycle::State::Interrupted)
    );
}

fn leftover_verify_base(world: &World, run_id: &str) -> PathBuf {
    let checkout = world.state.join("verify").join(run_id).join("verify-base");
    git(
        &world.repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &checkout.to_string_lossy(),
            "HEAD",
        ],
    );
    // Setup output: untracked, holds no work.
    std::fs::write(checkout.join("setup-output.bin"), "built\n").expect("write");
    checkout
}

// SPEC §12: a verification checkout a run left behind is removed by
// `resume --retire` once the run is terminal and provably dead; one with a
// modified tracked file is kept and reported; a live run's is kept.
#[test]
fn a_leftover_verification_checkout_is_removed_by_resume() {
    let world = World::new("verifyleft");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    let checkout = leftover_verify_base(&world, &run_id);

    // A tracked modification: kept and reported.
    let tracked = git(&checkout, &["ls-files"]);
    let file = tracked.lines().next().expect("a tracked file");
    std::fs::write(checkout.join(file), "// edited\n").expect("edit");
    let kept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&kept.stdout);
    assert!(out.contains("tracked modifications"), "{out}");
    assert!(checkout.exists());

    // Restored: removed, with the run, the path and the bytes.
    git(&checkout, &["checkout", "--", "."]);
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&swept.stdout);
    assert_eq!(
        swept.status.code(),
        Some(0),
        "{out}\n{}",
        text(&swept.stderr)
    );
    assert!(
        out.contains(&run_id) && out.contains("bytes reclaimed"),
        "{out}"
    );
    assert!(
        out.contains(&checkout.to_string_lossy().into_owned()),
        "{out}"
    );
    assert!(!checkout.exists());
    let listed = git(&world.repo, &["worktree", "list"]);
    assert!(!listed.contains("verify-base"), "{listed}");
    // The run's own verify directory, now empty, went with it.
    assert!(
        !world.state.join("verify").join(&run_id).exists(),
        "the empty verify/<run>/ directory must go"
    );
}

// A finished run leaves no empty `verify/<run>/` directory, and `resume
// --prune-runs` previews before it deletes: nothing goes without --write,
// a run younger than the age is not listed, and the evidence rows a
// deletion would leave dangling are counted.
#[test]
fn a_finished_run_leaves_no_empty_verify_dir_and_pruning_previews_first() {
    let world = World::new("prune");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    assert!(
        !world.state.join("verify").join(&run_id).exists(),
        "a finished run removes its empty verify directory"
    );
    let run_dir = world.state.join("runs").join(&run_id);
    assert!(run_dir.is_dir());

    // Too young for a 30-day prune: not even listed.
    let young = world.greenlift(&["resume", "--prune-runs", "30"]);
    assert_eq!(young.status.code(), Some(0), "{}", text(&young.stderr));
    assert!(
        !text(&young.stdout).contains(&run_id),
        "{}",
        text(&young.stdout)
    );

    // Zero days: listed with its verdict; the preview deletes nothing.
    let preview = world.greenlift(&["resume", "--prune-runs", "0"]);
    let out = text(&preview.stdout);
    assert_eq!(
        preview.status.code(),
        Some(0),
        "{out}\n{}",
        text(&preview.stderr)
    );
    assert!(out.contains(&run_id), "{out}");
    assert!(run_dir.is_dir(), "a preview deletes nothing");

    // A receipt is required only of an accepted run (the one state that
    // stores one): without it, an accepted run is kept and says why; even
    // --write leaves it.
    {
        let ledger = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("open");
        ledger
            .execute(
                "UPDATE runs SET status = 'accepted' WHERE id = ?1",
                [&run_id],
            )
            .expect("mark the run accepted");
        // The projected state is the latest transition's, so drop them.
        ledger
            .execute("DELETE FROM transitions WHERE run_id = ?1", [&run_id])
            .expect("clear the transitions");
    }
    let receipt_less = world.greenlift(&["resume", "--prune-runs", "0", "--write"]);
    let out = text(&receipt_less.stdout);
    assert_eq!(receipt_less.status.code(), Some(0), "{out}");
    assert!(
        out.lines()
            .any(|l| l.starts_with("keep") && l.contains(&run_id) && l.contains("no receipt")),
        "{out}"
    );
    assert!(
        run_dir.is_dir(),
        "an accepted run without a receipt is never pruned"
    );

    // With its receipt stored, the run is prunable and the evidence rows
    // pointing into it are counted: one more row citing a file under it
    // (from another run, as a reused baseline log is) counts one more.
    let ledger = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("open");
    ledger
        .execute(
            "INSERT OR REPLACE INTO receipts (run_id, receipt_json, hash, at) VALUES (?1, '{}', 'h', '2026-01-01T00:00:00Z')",
            [&run_id],
        )
        .expect("store a receipt");
    let dangling = |world: &World| -> usize {
        let preview = world.greenlift(&["resume", "--prune-runs", "0"]);
        let out = text(&preview.stdout);
        let line = out
            .lines()
            .find(|l| l.starts_with("prune") && l.contains(&run_id))
            .unwrap_or_else(|| panic!("no prune line: {out}\n{}", text(&preview.stderr)));
        line.split("  ")
            .find_map(|part| part.strip_suffix(" evidence rows left dangling"))
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or_else(|| panic!("no count in: {line}"))
    };
    let before = dangling(&world);
    let log = run_dir.join("logs/cited.log");
    ledger
        .execute(
            "INSERT INTO evidence (run_id, kind, path, at) VALUES ('another-run', 'check_log', ?1, '2026-01-01T00:00:00Z')",
            [log.to_string_lossy().as_ref()],
        )
        .expect("cite a log");
    drop(ledger);
    assert_eq!(dangling(&world), before + 1);
    assert!(run_dir.is_dir(), "a preview deletes nothing");
    let applied = world.greenlift(&["resume", "--prune-runs", "0", "--write"]);
    assert_eq!(applied.status.code(), Some(0), "{}", text(&applied.stderr));
    assert!(
        text(&applied.stderr).contains("deleted 1 run directories"),
        "{}",
        text(&applied.stderr)
    );
    assert!(!run_dir.exists());
}

// The live-run guard of `resume --prune-runs`: a run that has not ended
// (`running`) and one that waits on a person (`needs_review`) are kept even
// with a receipt and an old run directory, and both survive `--write`. A
// prunable row lists each evidence row it would leave dangling by kind and
// path, and `--prune-runs` cannot be combined with `--log`.
#[test]
fn pruning_keeps_live_and_waiting_runs_and_names_dangling_rows() {
    let world = World::new("prunelive");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    // A first run creates the ledger, as in every scenario here.
    let task = world.write_task("task.json", "off");
    let first = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(first.status.code(), Some(5), "{}", text(&first.stderr));
    let ledger = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("open");
    let repo = world.repo.to_string_lossy().into_owned();
    for (run, status) in [
        ("run-live", "running"),
        ("run-review", "needs_review"),
        ("run-done", "failed"),
    ] {
        ledger
            .execute(
                "INSERT INTO runs (id, repo_path, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                rusqlite::params![run, repo, status],
            )
            .expect("insert a run");
        ledger
            .execute(
                "INSERT INTO receipts (run_id, receipt_json, hash, at) VALUES (?1, '{}', 'h', '2026-01-01T00:00:00Z')",
                [run],
            )
            .expect("store a receipt");
        let dir = world.state.join("runs").join(run).join("logs");
        std::fs::create_dir_all(&dir).expect("run dir");
        std::fs::write(dir.join("check.log"), "x").expect("log");
    }
    let cited = world.state.join("runs/run-done/logs/check.log");
    ledger
        .execute(
            "INSERT INTO evidence (run_id, kind, path, at) VALUES ('run-done', 'check_log', ?1, '2026-01-01T00:00:00Z')",
            [cited.to_string_lossy().as_ref()],
        )
        .expect("cite a log");
    drop(ledger);

    let preview = world.greenlift(&["resume", "--prune-runs", "0"]);
    let out = text(&preview.stdout);
    assert_eq!(
        preview.status.code(),
        Some(0),
        "{out}\n{}",
        text(&preview.stderr)
    );
    assert!(
        out.lines()
            .any(|l| l.starts_with("keep") && l.contains("run-live") && l.contains("not ended")),
        "{out}"
    );
    assert!(
        out.lines().any(|l| l.starts_with("keep")
            && l.contains("run-review")
            && l.contains("waits on a person")),
        "{out}"
    );
    assert!(
        out.lines().any(|l| l.contains("dangling  check_log")
            && l.contains(&cited.to_string_lossy().into_owned())),
        "the dangling row is named by kind and path: {out}"
    );

    let applied = world.greenlift(&["resume", "--prune-runs", "0", "--write"]);
    assert_eq!(applied.status.code(), Some(0), "{}", text(&applied.stderr));
    assert!(world.state.join("runs/run-live/logs/check.log").exists());
    assert!(world.state.join("runs/run-review/logs/check.log").exists());
    assert!(!world.state.join("runs/run-done").exists());

    let log = world.state.join("prune.log");
    let combined = world.greenlift(&[
        "resume",
        "--prune-runs",
        "0",
        "--log",
        &log.to_string_lossy(),
    ]);
    assert_eq!(
        combined.status.code(),
        Some(2),
        "{}",
        text(&combined.stderr)
    );
    assert!(!log.exists(), "the logged resume never ran");
}

// A receipt is stored for `accepted` runs alone, so an old `blocked` or
// `cancelled` run without one is pruned, while an old `accepted` run without
// one is kept.
#[test]
fn pruning_requires_a_receipt_of_accepted_runs_only() {
    let world = World::new("pruneaccepted");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let first = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(first.status.code(), Some(5), "{}", text(&first.stderr));
    let ledger = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("open");
    let repo = world.repo.to_string_lossy().into_owned();
    for (run, status) in [
        ("run-blocked", "blocked"),
        ("run-cancelled", "cancelled"),
        ("run-accepted", "accepted"),
    ] {
        ledger
            .execute(
                "INSERT INTO runs (id, repo_path, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                rusqlite::params![run, repo, status],
            )
            .expect("insert a run");
        let dir = world.state.join("runs").join(run).join("logs");
        std::fs::create_dir_all(&dir).expect("run dir");
        std::fs::write(dir.join("check.log"), "x").expect("log");
    }
    drop(ledger);

    let applied = world.greenlift(&["resume", "--prune-runs", "0", "--write"]);
    let out = text(&applied.stdout);
    assert_eq!(applied.status.code(), Some(0), "{}", text(&applied.stderr));
    assert!(!world.state.join("runs/run-blocked").exists());
    assert!(!world.state.join("runs/run-cancelled").exists());
    assert!(world.state.join("runs/run-accepted").exists());
    assert!(
        out.lines().any(|l| l.starts_with("keep")
            && l.contains("run-accepted")
            && l.contains("no receipt in the ledger")),
        "{out}"
    );
}

// A decomposed run's package keeps its verification checkout under the
// root's artifacts (`runs/<root>/packages/verify/<child>/`): `resume
// --retire` covers it like a root run's.
#[test]
fn a_package_runs_leftover_verification_checkout_is_removed_by_resume() {
    let world = World::new("verifypackage");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    let checkout = world
        .state
        .join("runs")
        .join(&run_id)
        .join("packages/verify")
        .join(&run_id)
        .join("verify-base");
    git(
        &world.repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &checkout.to_string_lossy(),
            "HEAD",
        ],
    );

    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(60));
    let kept = world.greenlift(&["resume", "--retire", "--all"]);
    assert!(checkout.exists(), "{}", text(&kept.stdout));

    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(3 * 3600));
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&swept.stdout);
    assert_eq!(swept.status.code(), Some(0), "{out}");
    assert!(out.contains("removed verification checkout"), "{out}");
    assert!(!checkout.exists());
    let listed = git(&world.repo, &["worktree", "list"]);
    assert!(!listed.contains("verify-base"), "{listed}");
}

#[test]
fn a_live_runs_verification_checkout_is_kept_and_an_orphans_is_removed() {
    let world = World::new("verifyorphan");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    let checkout = leftover_verify_base(&world, &run_id);

    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(60));
    let kept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&kept.stdout);
    assert!(out.contains("kept, the run is running"), "{out}");
    assert!(checkout.exists());

    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(3 * 3600));
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&swept.stdout);
    assert_eq!(
        swept.status.code(),
        Some(0),
        "{out}\n{}",
        text(&swept.stderr)
    );
    assert!(out.contains("-> interrupted"), "{out}");
    assert!(out.contains("removed verification checkout"), "{out}");
    assert!(!checkout.exists());
}

// SPEC §23: cancelling a run whose driver is gone ends it cancelled.
#[test]
fn cancel_of_a_run_with_no_bound_worker_cancels_it() {
    let world = World::new("cancelunbound");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(3 * 3600));
    driver_took_the_run_ago(&world, &run_id, std::time::Duration::from_secs(3 * 3600));
    let cancel = world.greenlift(&["coordinator", "cancel", "--run", &run_id]);
    let out = text(&cancel.stdout);
    assert_eq!(
        cancel.status.code(),
        Some(0),
        "{out}\n{}",
        text(&cancel.stderr)
    );
    assert!(
        out.contains("had no live driver; marked cancelled"),
        "{out}"
    );
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    assert_eq!(
        ledger
            .run_status(&greenlift_core::ids::RunId::from_stored(&run_id))
            .expect("status"),
        Some(greenlift_core::lifecycle::State::Cancelled)
    );
    world.stop_coordinator();
}

/// The run's driver took it `ago`: past the 60 s grace, its dead pid (the
/// `greenlift run` of the fixture has exited) makes the verdict Gone.
fn driver_took_the_run_ago(world: &World, run_id: &str, ago: std::time::Duration) {
    let since = (chrono::Utc::now() - chrono::Duration::from_std(ago).expect("age")).to_rfc3339();
    rusqlite::Connection::open(world.state.join("ledger.sqlite"))
        .expect("open")
        .execute(
            "UPDATE runs SET driver_since = ?1 WHERE id = ?2",
            rusqlite::params![since, run_id],
        )
        .expect("age the driver");
}

fn run_state(world: &World, run_id: &str) -> Option<greenlift_core::lifecycle::State> {
    greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite"))
        .expect("open ledger")
        .run_status(&greenlift_core::ids::RunId::from_stored(run_id))
        .expect("status")
}

/// A `launched` dispatch of the run, with the pid and source given.
fn launched_dispatch(
    world: &World,
    run_id: &str,
    dispatch: &str,
    pid: Option<u32>,
    native_session: Option<&str>,
) {
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    let run = greenlift_core::ids::RunId::from_stored(run_id);
    let id = greenlift_core::ids::DispatchId::from_stored(dispatch.to_string());
    ledger
        .record_dispatch_intent(
            &id,
            &run,
            None,
            &serde_json::json!({}),
            0,
            greenlift_ledger::RoutedBy::ConservativeBaseline,
        )
        .expect("intent");
    if native_session.is_some() {
        ledger.record_native_dispatch(&id, None).expect("native");
    }
    ledger
        .attach_dispatch_process(&id, pid.map(greenlift_core::ids::Pid::new), native_session)
        .expect("launch");
}

fn orphan_world(tag: &str) -> (World, String) {
    let world = World::new(tag);
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    (world, run_id)
}

#[test]
fn an_unreadable_contract_does_not_stop_the_sweep() {
    let (world, run_id) = orphan_world("orphancorrupt");
    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(3 * 3600));
    // The stored contract no longer parses: the run is still judged, by the
    // repository's policy, and the sweep finishes.
    rusqlite::Connection::open(world.state.join("ledger.sqlite"))
        .expect("open")
        .execute(
            "UPDATE contract_revisions SET contract_json = '{not json' WHERE run_id = ?1",
            [&run_id],
        )
        .expect("corrupt the contract");
    let leftover = leftover_worktree(&world, &run_id);
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&swept.stdout);
    assert_eq!(
        swept.status.code(),
        Some(0),
        "{out}\n{}",
        text(&swept.stderr)
    );
    assert!(out.contains("-> interrupted"), "{out}");
    assert!(!leftover.exists(), "{out}");
}

#[test]
fn an_orphan_with_a_live_worker_process_is_kept() {
    let (world, run_id) = orphan_world("orphanlive");
    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(3 * 3600));
    let mut child = Command::new("sleep").arg("300").spawn().expect("sleep");
    launched_dispatch(&world, &run_id, "d-live", Some(child.id()), None);
    let leftover = leftover_worktree(&world, &run_id);
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&swept.stdout);
    assert!(out.contains("d-live"), "{out}");
    assert!(out.contains("kept"), "{out}");
    assert!(leftover.exists(), "the worktree of a live worker stays");
    assert_eq!(
        run_state(&world, &run_id),
        Some(greenlift_core::lifecycle::State::Running)
    );
    child.kill().expect("kill");
    child.wait().expect("wait");
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&swept.stdout);
    assert!(out.contains("-> interrupted"), "{out}");
    assert!(!leftover.exists(), "{out}");
}

#[test]
fn a_native_dispatch_is_judged_by_silence_not_by_its_sessions_hello() {
    let (world, run_id) = orphan_world("orphannative");
    world
        .plugin()
        .native(&["hello", "--session", "tab-native"], "");
    launched_dispatch(&world, &run_id, "d-native", None, Some("tab-native"));
    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(60));
    let leftover = leftover_worktree(&world, &run_id);
    let kept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&kept.stdout);
    assert!(out.contains("kept"), "{out}");
    assert!(leftover.exists());
    assert_eq!(
        run_state(&world, &run_id),
        Some(greenlift_core::lifecycle::State::Running)
    );
    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(3 * 3600));
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&swept.stdout);
    assert!(out.contains("-> interrupted"), "{out}");
    assert!(!leftover.exists(), "{out}");
    assert_eq!(
        run_state(&world, &run_id),
        Some(greenlift_core::lifecycle::State::Interrupted)
    );
    world.stop_coordinator();
}

#[test]
fn the_orphan_threshold_comes_from_the_runs_own_repository() {
    let permit = std::sync::Arc::new(common::WorldPermit::acquire(2));
    // B holds the run, with a 5000 s wall time; A, the cwd, says 120 s.
    let (b, run_id) = {
        let world = World::with_permit("orphanrepob", permit.clone());
        let hash = world.write_policy_with_wall(1, 5000);
        world.write_machine(&hash, "");
        let task = world.write_task("task.json", "off");
        let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
        assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
        let run_id = world.only_run_id();
        (world, run_id)
    };
    let a = World::with_permit("orphanrepoa", permit.clone());
    a.write_policy(1);
    let leftover = leftover_worktree(&b, &run_id);
    let from_a = |b: &World| {
        b.command(&[])
            .current_dir(&a.repo)
            .args(["resume", "--retire", "--all"])
            .output()
            .expect("greenlift runs")
    };
    make_non_terminal(&b, &run_id, std::time::Duration::from_secs(3000));
    let out = text(&from_a(&b).stdout);
    assert!(out.contains("kept, the run is running"), "{out}");
    assert!(leftover.exists());
    make_non_terminal(&b, &run_id, std::time::Duration::from_secs(3 * 3600));
    let out = text(&from_a(&b).stdout);
    assert!(out.contains("past the 5900s threshold"), "{out}");
    assert!(!leftover.exists(), "{out}");
}

// SPEC §23: cancelling a run whose driver took it within the grace
// changes nothing: the cancel is requested and the run left to its driver.
#[test]
fn cancel_of_a_run_with_no_bound_worker_and_a_recent_event_is_left_alone() {
    let (world, run_id) = orphan_world("cancelrecent");
    make_non_terminal(&world, &run_id, std::time::Duration::from_secs(1));
    let cancel = world.greenlift(&["coordinator", "cancel", "--run", &run_id]);
    let out = text(&cancel.stdout);
    assert_eq!(cancel.status.code(), Some(0), "{out}");
    assert!(
        out.contains("cancel requested; the driver has not ended yet"),
        "{out}"
    );
    assert_eq!(
        run_state(&world, &run_id),
        Some(greenlift_core::lifecycle::State::Running)
    );
    world.stop_coordinator();
}

// SPEC §14: a worker cannot obtain acceptance by modifying policy. The
// repository's own greenlift.toml is protected: a candidate that touches it
// is needs_decision, and the run is judged with the policy loaded from
// the original checkout, never the worker's edit.
#[test]
fn a_worker_editing_the_policy_cannot_obtain_acceptance() {
    let world = World::new("policy");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    // A scope broad enough to match the policy file on its own terms:
    // the point is that even an in-scope edit to protected repository
    // configuration is refused, not merely an out-of-scope one.
    let task = world.write_task_scoped(
        "task.json",
        "Remove the obsolete entry point (policy-edit-please)",
        "off",
        &["src/**", "*.toml"],
    );
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stderr = text(&run.stderr);
    assert_eq!(run.status.code(), Some(8), "{stderr}");
    assert!(stderr.contains("needs_decision"), "{stderr}");
    assert!(
        stderr.contains("greenlift.toml (protected repository configuration)"),
        "the edit is named as the protected file it is: {stderr}"
    );
    // The user's own checkout still holds the policy that was reviewed.
    let policy = std::fs::read_to_string(world.repo.join("greenlift.toml")).expect("policy");
    assert!(
        !policy.contains("max_attempts = 99"),
        "the worker's edit never reached the original checkout"
    );
    let run_id = world.only_run_id();
    assert!(
        !world.run_dir(&run_id).join("receipt.json").exists(),
        "a policy edit is not an acceptance"
    );
}

// SPEC §14: a worker cannot obtain acceptance by changing files after
// verification. The candidate is a snapshot taken when the worker's
// terminal result arrives; anything written afterwards is outside it,
// and the run is judged on the snapshot.
#[test]
fn files_written_after_the_result_are_not_in_the_candidate() {
    let world = World::new("late");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let task = world.write_task_for(
        "task.json",
        "Remove the obsolete entry point (late-write-please)",
        "off",
    );
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stdout = text(&run.stdout);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{stdout}\n{}",
        text(&run.stderr)
    );
    let run_id = World::run_id_of(&stdout);
    let receipt: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(world.run_dir(&run_id).join("receipt.json")).expect("receipt"),
    )
    .expect("json");
    let candidate = receipt["candidate_sha"].as_str().expect("candidate");

    // The background write never gets to happen: when the worker exits,
    // greenlift kills its whole process group before draining its pipes, so
    // the descendant that would have written after the terminal result
    // is gone (audit V1). The marker is outside the worktree, so its
    // absence is the descendant's death and not a released worktree.
    let marker = world.root.join("late-write.log");
    assert!(
        !World::wait_for(&marker, 5),
        "a descendant that outlived the worker wrote after the result ({})",
        marker.display()
    );
    let late = world.worktree(&run_id).join("src/late.txt");
    assert!(
        !late.exists(),
        "nothing was written into the worktree after the candidate was snapshotted"
    );

    let tree = git(&world.repo, &["ls-tree", "-r", "--name-only", candidate]);
    assert!(
        !tree.contains("src/late.txt"),
        "a file written after the terminal result is not in the candidate: {tree}"
    );
    assert!(
        !tree.contains("src/main.rs"),
        "the change the worker did make before finishing IS in the candidate: {tree}"
    );
    let patch =
        std::fs::read_to_string(world.run_dir(&run_id).join("candidate-1.patch")).expect("patch");
    assert!(!patch.contains("late.txt"), "{patch}");
    assert_eq!(
        receipt["verification"]["candidate_sha"], candidate,
        "the verdict is bound to the snapshot, not to the worktree as it is now"
    );
}

/// The case a trailing `remove_dir_all` always missed: the test body
/// never reaches its last line. `World`'s `_scratch` field is a `Drop`
/// guard, so a panic mid-body still loses the directory.
#[test]
fn a_panicking_test_still_loses_its_world() {
    let world = World::new("panic-cleanup");
    let root = world.root.clone();
    assert!(root.exists());
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _world = world;
        panic!("the test body never gets here on purpose");
    }));
    assert!(outcome.is_err());
    assert!(!root.exists());
}

/// The assertion that would have caught the present hole: this suite's
/// own `World` builds a directory under the same `SCRATCH_PREFIX`
/// `doctor::count_strays` reads, not a hand-rolled `rl-it-` prefix the
/// scan never knew about.
#[test]
fn a_world_is_countable_by_doctors_scan() {
    let world = World::new("scan-proof");
    let parent = world.root.parent().expect("world's parent").to_path_buf();
    let (count, _) = greenlift::doctor::count_strays(&parent).expect("scan");
    assert!(
        count >= 1,
        "the world's own root must be counted among {parent:?}'s strays"
    );
}

/// `greenlift run` prints the session it attributes the run to as the first
/// stderr line, before it executes, so the line is there on every path.
/// The outcome is the line right after it: assert both, so neither the
/// session line nor the outcome line can go missing unnoticed.
fn outcome_after_session_line(stderr: &str) -> &str {
    let (first, rest) = stderr
        .split_once('\n')
        .unwrap_or_else(|| panic!("stderr has no line after the first: {stderr}"));
    assert!(
        first.starts_with("session: "),
        "the first stderr line names the session: {stderr}"
    );
    // The suite runs with host slots off (`.cargo/config.toml`, amont
    // host-slot-admission t15), which a run says once before its outcome.
    match rest.split_once('\n') {
        Some((line, after)) if line.starts_with("greenlift: host_slots_off:") => after,
        _ => rest,
    }
}

// ---------------------------------------------------------------------
// Live trials (SPEC §28): OFF by default, and a real draw when enabled.
// ---------------------------------------------------------------------

/// A world whose incumbent policy declares recipe `src` revision 0, with a
/// candidate file (outside the repository, so the tree stays clean) that
/// appends revision 1, and grants for both.
struct TrialWorld {
    world: World,
    candidate: PathBuf,
    incumbent_hash: String,
    candidate_hash: String,
    incumbent_recipe: String,
    candidate_recipe: String,
}

impl TrialWorld {
    fn new(tag: &str) -> Self {
        let world = World::new(tag);
        let verification = "[[verification.profiles.default.commands]]\n\
             argv = [\"sh\", \"-c\", \"test ! -f src/main.rs\"]\n\
             timeout_seconds = 30\n\
             [[recipes]]\nname = \"src\"\nscope_within = [\"src/**\"]\n\
             tier = \"implementation\"\nrevision = 0\n";
        let incumbent_hash = world.write_policy_verifying(3, 120, verification);
        let incumbent_text =
            std::fs::read_to_string(world.repo.join("greenlift.toml")).expect("policy");
        let candidate_text = format!(
            "{incumbent_text}[[recipes]]\nname = \"src\"\nscope_within = [\"src/**\"]\n\
             tier = \"implementation\"\nrevision = 1\n"
        );
        let candidate = world.root.join("candidate.toml");
        std::fs::write(&candidate, &candidate_text).expect("candidate");
        let incumbent_policy = RepoPolicy::from_toml_str(&incumbent_text).expect("incumbent");
        let candidate_policy = RepoPolicy::from_toml_str(&candidate_text).expect("candidate");
        Self {
            candidate_hash: candidate_policy.authority_hash(),
            incumbent_recipe: incumbent_policy.recipes[0].recipe_id(),
            candidate_recipe: candidate_policy.recipes[1].recipe_id(),
            incumbent_hash,
            candidate,
            world,
        }
    }

    /// machine.toml granting the incumbent, and the candidate when
    /// `grant_candidate`, with the given `[trials]` body.
    fn write_machine(&self, trials: &str, grant_candidate: GrantCandidate) {
        let identity = greenlift_verify::repo::identity(&self.world.repo);
        let grant = |hash: &str| {
            format!(
                "[trust.\"{}\"]\ngranted_at = \"2026-09-18\"\nreviewed_by = \"the release suite\"\n",
                greenlift_policy::policy::grant_key(hash, &identity)
            )
        };
        let mut text = format!(
            "schema_version = 1\n{trials}\n{PRICING}\n{NO_DISK_FLOOR}\n{}",
            grant(&self.incumbent_hash)
        );
        if grant_candidate == GrantCandidate::Yes {
            text.push_str(&grant(&self.candidate_hash));
        }
        std::fs::write(self.world.config.join("machine.toml"), text).expect("machine");
    }

    fn trials_body(&self, seed: Option<u64>) -> String {
        let seed = seed.map(|s| format!("seed = {s}\n")).unwrap_or_default();
        format!(
            "[trials]\nenabled = true\n{seed}eligible_kinds = [\"change\"]\n\
             max_daily_trials = 10\nmax_trial_cost_micros = 100000000\n\
             candidates = [{:?}]\n",
            self.candidate.to_string_lossy()
        )
    }

    /// The trial line `greenlift plan` prints, or `None` when it prints none.
    fn plan_trial_line(&self, task: &Path) -> Option<String> {
        let out = self
            .world
            .greenlift(&["plan", "--task", &task.to_string_lossy()]);
        assert!(out.status.success(), "plan: {}", text(&out.stderr));
        text(&out.stdout)
            .lines()
            .find(|line| line.starts_with("trial: ") && !line.contains(" dropped: "))
            .map(str::to_string)
    }

    /// A seed under which `plan` says `wanted` for this task. The task's
    /// identity depends on where the world lives, so the seed is found,
    /// not assumed; `plan` is deterministic and writes nothing, so asking
    /// repeatedly costs nothing.
    fn seed_drawing(&self, task: &Path, wanted: &str) -> u64 {
        for seed in 0..200 {
            self.write_machine(&self.trials_body(Some(seed)), GrantCandidate::Yes);
            if self
                .plan_trial_line(task)
                .is_some_and(|line| line.starts_with(wanted))
            {
                return seed;
            }
        }
        panic!("no seed in 0..200 drew `{wanted}`");
    }

    fn ledger(&self) -> greenlift_ledger::Ledger {
        greenlift_ledger::Ledger::open(&self.world.state.join("ledger.sqlite")).expect("ledger")
    }

    fn trials_created(&self) -> u32 {
        self.ledger()
            .trial_usage_since("0", 0)
            .expect("usage")
            .trials
    }

    /// A live row's `source_run_id` is the run the arm executed as: the
    /// one `run` printed, one the ledger has on record, and one whose own
    /// `runs.purpose` says it is a trial arm (control included), so the
    /// run's record and the trial row never disagree about it. FALSIFIED:
    /// with `greenlift run` passing `purpose: None` the purpose assertion
    /// read `None`; restored.
    fn assert_row_names_its_own_run(&self, row: &greenlift_ledger::TrialRow, run_stdout: &str) {
        assert_eq!(
            row.source_run_id.as_str(),
            World::run_id_of(run_stdout),
            "the row names the run it executed as"
        );
        assert!(
            self.ledger()
                .task_of_run(&row.source_run_id)
                .expect("task_of_run")
                .is_some(),
            "source_run_id {} names an existing run",
            row.source_run_id
        );
        assert_eq!(
            self.ledger()
                .run_purpose(&row.source_run_id)
                .expect("run_purpose"),
            Some(greenlift_core::lifecycle::RunPurpose::TrialArm),
            "the run a live row names is recorded as a trial arm"
        );
    }

    fn settled_trials(&self) -> Vec<greenlift_ledger::TrialRow> {
        let ids = std::collections::BTreeSet::from([
            self.incumbent_recipe.clone(),
            self.candidate_recipe.clone(),
        ]);
        self.ledger()
            .settled_trials_for_recipes(&ids)
            .expect("trials")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GrantCandidate {
    Yes,
    No,
}

/// OFF BY DEFAULT, BYTE-IDENTICAL WHEN OFF. With no `[trials]` block and
/// with `enabled = false` (every other field set, a candidate named, a
/// seed present), `greenlift plan` prints exactly what it printed before,
/// `greenlift run` says nothing about trials, and no `trials` row is written.
///
/// FALSIFY: `runner::live_trial::decide` was made to assign even when the
/// envelope is disabled (its `!enabled` early return removed). This test
/// failed on `run`, which printed `trial: not eligible (disabled)` to
/// stderr where a run with no envelope prints nothing. (`plan` has its own
/// disabled guard, so it stayed silent; that is the second layer, not the
/// one this falsification removed.) Then the early return was restored.
#[test]
fn trials_are_off_by_default_and_change_nothing_when_off() {
    let tw = TrialWorld::new("trials-off");
    let task = tw.world.write_task_for("t.json", "an easy one", "off");

    // No `[trials]` block at all.
    tw.write_machine("", GrantCandidate::Yes);
    let bare = tw
        .world
        .greenlift(&["plan", "--task", &task.to_string_lossy()]);
    assert!(bare.status.success(), "{}", text(&bare.stderr));

    // Disabled, but everything else a real envelope would carry.
    let disabled_body = tw
        .trials_body(Some(1))
        .replace("enabled = true", "enabled = false");
    tw.write_machine(&disabled_body, GrantCandidate::Yes);
    let disabled = tw
        .world
        .greenlift(&["plan", "--task", &task.to_string_lossy()]);
    assert!(disabled.status.success(), "{}", text(&disabled.stderr));

    assert_eq!(
        text(&bare.stdout),
        text(&disabled.stdout),
        "plan's stdout is byte-identical with the envelope disabled"
    );
    assert!(
        !text(&bare.stdout).contains("trial:"),
        "{}",
        text(&bare.stdout)
    );

    let run = tw
        .world
        .greenlift(&["run", "--task", &task.to_string_lossy()]);
    assert!(run.status.success(), "run: {}", text(&run.stderr));
    // The artifact paths a run prints carry this world's name.
    let said: String = text(&run.stderr)
        .lines()
        .filter(|line| !line.starts_with("receipt:") && !line.starts_with("patch:"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !said.contains("trial"),
        "a disabled envelope says nothing on run: {said}"
    );
    assert_eq!(tw.trials_created(), 0, "no trials row is written when off");
    tw.world.stop_coordinator();
}

/// `plan` prints the assignment it WOULD make, names each dropped
/// candidate and why, and writes nothing: no ledger is even created.
#[test]
fn plan_prints_the_assignment_and_the_dropped_candidates_and_writes_nothing() {
    let tw = TrialWorld::new("trials-plan");
    let task = tw.world.write_task_for("t.json", "an easy one", "off");
    tw.write_machine(&tw.trials_body(Some(11)), GrantCandidate::No);

    let out = tw
        .world
        .greenlift(&["plan", "--task", &task.to_string_lossy()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains(&format!(
            "trial: candidate {} dropped: no trust grant for its authority hash",
            tw.candidate.display()
        )),
        "an ungranted candidate is dropped, named, with why: {stdout}"
    );
    assert!(
        stdout.contains("trial: not eligible (no admitted candidate)"),
        "with its only candidate dropped there is no arm: {stdout}"
    );
    assert!(
        !tw.world.state.join("ledger.sqlite").exists(),
        "plan writes nothing, not even a ledger"
    );

    let seed = tw.seed_drawing(&task, "trial: ");
    tw.write_machine(&tw.trials_body(Some(seed)), GrantCandidate::Yes);
    let line = tw.plan_trial_line(&task).expect("a trial line");
    assert!(
        line == "trial: control (p=0.50, arms=2)"
            || line == format!("trial: candidate {} (p=0.50)", tw.candidate.display()),
        "{line}"
    );
    assert!(!tw.world.state.join("ledger.sqlite").exists());

    // Enabled without a seed: every task is not eligible.
    tw.write_machine(&tw.trials_body(None), GrantCandidate::Yes);
    assert_eq!(
        tw.plan_trial_line(&task).as_deref(),
        Some("trial: not eligible (enabled without a seed)")
    );
    tw.world.stop_coordinator();
}

/// A drawn candidate runs under ITS policy, the run writes exactly one
/// `trials` row at assignment, and the row is settled once at the run's
/// terminal state.
#[test]
fn a_drawn_candidate_runs_under_its_own_policy_and_settles_one_row() {
    let tw = TrialWorld::new("trials-candidate");
    let task = tw.world.write_task_for("t.json", "an easy one", "off");
    let seed = tw.seed_drawing(&task, "trial: candidate");

    let run = tw
        .world
        .greenlift(&["run", "--task", &task.to_string_lossy()]);
    assert!(run.status.success(), "run: {}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains(&format!(
            "trial: candidate {} (p=0.50)",
            tw.candidate.display()
        )),
        "{}",
        text(&run.stderr)
    );
    assert_eq!(tw.trials_created(), 1, "exactly one row");
    let rows = tw.settled_trials();
    assert_eq!(rows.len(), 1, "and it is settled");
    let row = &rows[0];
    assert_eq!(row.arm_index, 1);
    assert_eq!(row.arm_recipe_id, tw.candidate_recipe);
    assert_eq!(row.incumbent_recipe_id, tw.incumbent_recipe);
    assert_eq!(row.assignment_probability, 0.5);
    assert_eq!(row.seed, seed);
    assert_eq!(row.workspace_isolation, "live_worktree");
    tw.assert_row_names_its_own_run(row, &text(&run.stdout));
    assert_eq!(row.outcome, Some(greenlift_ledger::TrialOutcome::Accepted));
    assert_eq!(
        tw.ledger().trial_arms(&row.trial_id).expect("arms"),
        Some(vec![
            tw.incumbent_recipe.clone(),
            tw.candidate_recipe.clone()
        ])
    );

    let receipt = std::fs::read_to_string(
        tw.world
            .run_dir(&World::run_id_of(&text(&run.stdout)))
            .join("receipt.json"),
    )
    .expect("receipt");
    assert!(
        receipt.contains(&tw.candidate_hash) && !receipt.contains(&tw.incumbent_hash),
        "the run executed under the candidate's policy: {receipt}"
    );
    tw.world.stop_coordinator();
}

/// Control is a draw too: it writes its own row, arm 0, naming the
/// incumbent's recipe, and runs under the incumbent policy.
#[test]
fn a_drawn_control_writes_arm_zero_and_runs_the_incumbent() {
    let tw = TrialWorld::new("trials-control");
    let task = tw.world.write_task_for("t.json", "an easy one", "off");
    tw.seed_drawing(&task, "trial: control");

    let run = tw
        .world
        .greenlift(&["run", "--task", &task.to_string_lossy()]);
    assert!(run.status.success(), "run: {}", text(&run.stderr));
    assert_eq!(tw.trials_created(), 1);
    let rows = tw.settled_trials();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].arm_index, 0);
    assert_eq!(rows[0].arm_recipe_id, tw.incumbent_recipe);
    assert_eq!(rows[0].assignment_probability, 0.5);
    tw.assert_row_names_its_own_run(&rows[0], &text(&run.stdout));
    let receipt = std::fs::read_to_string(
        tw.world
            .run_dir(&World::run_id_of(&text(&run.stdout)))
            .join("receipt.json"),
    )
    .expect("receipt");
    assert!(
        receipt.contains(&tw.incumbent_hash) && !receipt.contains(&tw.candidate_hash),
        "{receipt}"
    );
    tw.world.stop_coordinator();
}

/// Enabled without a seed, `run` draws nothing and records nothing: the
/// incumbent runs as if trials did not exist, and says why.
#[test]
fn an_unseeded_envelope_runs_the_incumbent_and_records_no_trial() {
    let tw = TrialWorld::new("trials-unseeded");
    let task = tw.world.write_task_for("t.json", "an easy one", "off");
    tw.write_machine(&tw.trials_body(None), GrantCandidate::Yes);
    let run = tw
        .world
        .greenlift(&["run", "--task", &task.to_string_lossy()]);
    assert!(run.status.success(), "run: {}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains("trial: not eligible (enabled without a seed)"),
        "{}",
        text(&run.stderr)
    );
    assert_eq!(tw.trials_created(), 0);
    tw.world.stop_coordinator();
}

// M3b: a replay that spends runs inside a Claude Code session, through the
// greenlift plugin, every dispatch a native agent.

/// A world holding one accepted run, and what a replay of it takes: the
/// task's id and a candidate recipe (the repository's own policy).
fn world_with_accepted_run(name: &str) -> (World, String, PathBuf) {
    let world = World::new(name);
    // A replay checkout inherits the repository's identity from `origin`.
    git(
        &world.repo,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/acme/widgets.git",
        ],
    );
    world.write_policy(1);
    // A recipe covering the task, so a replay has an arm to run.
    let policy_path = world.repo.join("greenlift.toml");
    let policy = format!(
        "{}\n[[recipes]]\nname = \"src-change\"\nscope_within = [\"src/**\"]\ntier = \"implementation\"\nrevision = 0\n",
        std::fs::read_to_string(&policy_path).expect("policy")
    );
    std::fs::write(&policy_path, &policy).expect("policy with a recipe");
    git(&world.repo, &["add", "greenlift.toml"]);
    git(&world.repo, &["commit", "-q", "-m", "recipe"]);
    let hash = RepoPolicy::from_toml_str(&policy)
        .expect("valid policy")
        .authority_hash();
    world.write_machine(&hash, "");
    let task = world.write_task_for("task.json", "an easy one", "optional");
    let accepted = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(
        accepted.status.code(),
        Some(0),
        "{}",
        text(&accepted.stderr)
    );
    let run_id = World::run_id_of(&text(&accepted.stdout));
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    let task_id = ledger
        .task_of_run(&greenlift_core::ids::RunId::from_stored(run_id))
        .expect("query task")
        .expect("the run is on record under a task");
    let recipe = world.root.join("candidate.toml");
    std::fs::copy(world.repo.join("greenlift.toml"), &recipe).expect("candidate recipe");
    (world, task_id.as_str().to_string(), recipe)
}

const REPLAY_REFUSAL: &str = "greenlift run starts from Claude Code with the greenlift plugin";

#[test]
fn a_spending_replay_outside_the_plugin_is_refused_before_anything_runs() {
    let (world, task_id, recipe) = world_with_accepted_run("replay-refused");
    let recipe = recipe.to_string_lossy().to_string();
    let launches = world.worker_launches();
    let replay = ["dataset", "replay", "--task", &task_id, "--recipe", &recipe];
    // No `--protocol`, with or without the host; `--protocol` without it.
    for (extra, host) in [
        (None, None),
        (None, Some("claude-code-mod")),
        (Some("--protocol"), None),
    ] {
        let mut cmd = world.command(&[]);
        cmd.args(replay);
        cmd.args(extra);
        if let Some(host) = host {
            cmd.env("GREENLIFT_HOST", host);
        }
        let out = cmd.output().expect("greenlift runs");
        assert_ne!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert!(
            text(&out.stderr).contains(REPLAY_REFUSAL),
            "{}",
            text(&out.stderr)
        );
    }
    assert!(!world.state.join("worktrees").join("replay").exists());
    assert_eq!(world.worker_launches(), launches);
}

#[test]
fn a_spending_replay_without_a_fresh_hello_is_refused_before_anything_runs() {
    let (world, task_id, recipe) = world_with_accepted_run("replay-no-hello");
    let launches = world.worker_launches();
    let out = world
        // The plugin of the session that ran the accepted run said hello;
        // this one is another session, whose plugin never did.
        .command(&[
            ("GREENLIFT_HOST", "claude-code-mod"),
            ("GREENLIFT_SESSION_ID", "tab-other"),
        ])
        .args(["dataset", "replay", "--task", &task_id, "--recipe"])
        .arg(&recipe)
        .arg("--protocol")
        .output()
        .expect("greenlift runs");
    let stderr = text(&out.stderr);
    assert_ne!(out.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("has not said hello"), "{stderr}");
    assert!(!world.state.join("worktrees").join("replay").exists());
    assert_eq!(world.worker_launches(), launches);
}

#[test]
fn a_dry_run_replay_needs_no_plugin() {
    let (world, task_id, recipe) = world_with_accepted_run("replay-dry");
    let out = world
        .command(&[])
        .args(["dataset", "replay", "--task", &task_id, "--recipe"])
        .arg(&recipe)
        .arg("--dry-run")
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("dry run: nothing was dispatched"));
    assert!(
        text(&out.stdout)
            .lines()
            .any(|line| line == "source settled by: runner"),
        "{}",
        text(&out.stdout)
    );
}

#[test]
fn a_replay_of_a_run_with_no_receipt_is_refused_and_says_so() {
    let (world, task_id, recipe) = world_with_accepted_run("replay-no-receipt");
    let conn = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("conn");
    conn.execute("DELETE FROM receipts", [])
        .expect("drop the receipt");
    drop(conn);
    let out = world
        .command(&[])
        .args(["dataset", "replay", "--task", &task_id, "--recipe"])
        .arg(&recipe)
        .arg("--dry-run")
        .output()
        .expect("greenlift runs");
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("has no receipt to replay from (source settled by: none)"),
        "{stderr}"
    );
    assert!(
        stderr.contains("next: greenlift dataset replay --task"),
        "{stderr}"
    );
    for line in stderr.lines() {
        assert!(
            line.chars().count() <= 80 || line.contains("run-"),
            "{line}"
        );
    }
}

/// an-t25: pins the failure order the single build must keep (the grep in the
/// plan proves the one build). Under `shared_state = "external"` with no linked client, a
/// dry run still answers (its bounds treat an unbuildable state as unknown,
/// and it reads nothing else through it), and a spending replay stops with
/// exit 3 at the one state it builds, before any spawn.
#[test]
fn a_replay_under_an_absent_external_layer_is_refused_at_its_one_state() {
    let (world, task_id, recipe) = world_with_accepted_run("replay-external");
    let machine = world.config.join("machine.toml");
    let text_of = std::fs::read_to_string(&machine).expect("machine.toml");
    std::fs::write(&machine, format!("shared_state = \"external\"\n{text_of}"))
        .expect("machine.toml");
    let launches = world.worker_launches();
    let dry = world
        .command(&[])
        .args(["dataset", "replay", "--task", &task_id, "--recipe"])
        .arg(&recipe)
        .arg("--dry-run")
        .output()
        .expect("greenlift runs");
    assert_eq!(dry.status.code(), Some(0), "{}", text(&dry.stderr));
    assert!(text(&dry.stdout).contains("dry run: nothing was dispatched"));
    let out = world.plugin().run(
        &[
            "dataset",
            "replay",
            "--task",
            &task_id,
            "--recipe",
            recipe.to_str().unwrap(),
            "--protocol",
        ],
        &[],
    );
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(3), "{stdout}\n{stderr}");
    assert!(
        stderr.contains("sets shared_state = \"external\""),
        "{stderr}"
    );
    assert!(!stdout.contains("\"spawn\""), "{stdout}");
    assert_eq!(world.worker_launches(), launches);
}

/// A machine with no price table runs on greenlift's built-in prices: a model
/// they name passes the preflight and books a known cost, and one that no
/// list names still ends in a refusal (SPEC §11).
#[test]
fn a_model_only_the_built_in_list_prices_runs_and_an_unlisted_one_is_refused() {
    let world = World::new("built-in-prices");
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let machine = world.config.join("machine.toml");
    let text_of = std::fs::read_to_string(&machine).expect("machine.toml");
    assert!(text_of.contains(PRICING));
    std::fs::write(&machine, text_of.replace(PRICING, "")).expect("machine.toml");
    let task = world.write_task_for("task.json", "an easy one", "optional");
    let run_as = |model: &'static str| {
        let plugin = ScriptedPlugin {
            resolves_to: Some(model),
            ..world.plugin()
        };
        plugin.run(&["run", "--task", task.to_str().unwrap()], &[])
    };
    let unobserved = "sonnet has no observed resolution yet";

    // Never observed: a warning, not a refusal. 100 input and 10 output
    // tokens at $2 and $10 per million are $0.0003.
    let first = run_as("claude-sonnet-5-6");
    let (stdout, stderr) = (text(&first.stdout), text(&first.stderr));
    assert_eq!(first.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains(unobserved), "{stderr}");
    assert!(stdout.contains("$0.0003"), "{stdout}");

    // Last observed as a model the built-in list prices: it passes.
    let second = run_as("claude-sonnet-9-9");
    let stderr = text(&second.stderr);
    assert_eq!(second.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains(unobserved), "{stderr}");

    // Last observed as a model neither list prices: refused, unspawned.
    let launches = world.worker_launches();
    let third = run_as("claude-sonnet-9-9");
    let stderr = text(&third.stderr);
    assert_eq!(third.status.code(), Some(3), "{stderr}");
    assert!(
        stderr.contains("native_unpriced: sonnet runs as claude-sonnet-9-9"),
        "{stderr}"
    );
    assert_eq!(world.worker_launches(), launches);
}

#[test]
fn a_replay_naming_an_unpriced_model_is_refused_before_any_spawn() {
    let (world, task_id, recipe) = world_with_accepted_run("replay-unpriced");
    // The same machine with no price table: the world's agents report bare
    // aliases, which the built-in list does not name either, so nothing the
    // candidate names can be priced and `greenlift run` would refuse it too.
    let machine = world.config.join("machine.toml");
    let text_of = std::fs::read_to_string(&machine).expect("machine.toml");
    assert!(text_of.contains(PRICING));
    std::fs::write(&machine, text_of.replace(PRICING, "")).expect("machine.toml");
    let out = world.plugin().run(
        &[
            "dataset",
            "replay",
            "--task",
            &task_id,
            "--recipe",
            recipe.to_str().unwrap(),
            "--protocol",
        ],
        &[],
    );
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_ne!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    assert!(
        stderr.contains("greenlift dataset replay: native_unpriced"),
        "{stderr}"
    );
    assert!(!stdout.contains("\"spawn\""), "{stdout}");
}

#[test]
fn a_protocol_replay_sends_its_worker_as_a_spawn_line_and_ends_with_done() {
    let (world, task_id, recipe) = world_with_accepted_run("replay-protocol");
    let out = world.plugin().run(
        &[
            "dataset",
            "replay",
            "--task",
            &task_id,
            "--recipe",
            recipe.to_str().unwrap(),
            "--protocol",
        ],
        &[],
    );
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    // Every line is a protocol object and the last is `done`; the events
    // are what it returns, the requests are read here.
    protocol_lines(&stdout);
    let lines: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("a protocol line"))
        .collect();
    let worker = lines
        .iter()
        .find(|line| line["greenlift"] == "spawn" && line["agent_kind"] == "worker")
        .unwrap_or_else(|| panic!("no worker spawn line: {stdout}"));
    // The attempt's worktree, cut from the scratch checkout: the replay's
    // own run, not the run it replays.
    let run_id = worker["run"].as_str().expect("a run id");
    assert_eq!(
        worker["cwd"].as_str(),
        world
            .state
            .join("worktrees")
            .join(run_id)
            .join("task")
            .to_str()
    );
    // The worktree was cut from the scratch checkout, not the live
    // repository that holds the accepted answer: that is the repository the
    // replay's run is recorded against.
    let conn = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("the ledger");
    let repo_path: String = conn
        .query_row(
            "SELECT repo_path FROM runs WHERE id = ?1",
            [run_id],
            |row| row.get(0),
        )
        .expect("the replay's run row");
    let live = world.repo.canonicalize().expect("the live repository");
    assert_ne!(
        std::path::Path::new(&repo_path)
            .canonicalize()
            .unwrap_or_else(|_| repo_path.clone().into()),
        live,
        "the replay ran in the live repository"
    );
    // `done` comes once, last, after the trial is recorded, and names it.
    assert_eq!(
        lines
            .iter()
            .filter(|line| line["greenlift"] == "done")
            .count(),
        1,
        "{stdout}"
    );
    let done = lines.last().expect("a line");
    assert_eq!(done["greenlift"], "done");
    let trial = done["trial"]
        .as_str()
        .expect("done names the replay's trial");
    let (arm_run, outcome): (String, Option<String>) = conn
        .query_row(
            "SELECT arm_run_id, outcome FROM trials WHERE trial_id = ?1",
            [trial],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("the trial `done` names is on record");
    assert_eq!(arm_run, run_id);
    assert!(outcome.is_some(), "the trial is settled before `done`");
}

/// Grant trust to a candidate policy too: its recipes are part of the
/// declaration a replay executes under.
fn grant_candidate(world: &World, candidate: &str) {
    let hash = RepoPolicy::from_toml_str(candidate)
        .expect("valid candidate")
        .authority_hash();
    let key =
        greenlift_policy::policy::grant_key(&hash, &greenlift_verify::repo::identity(&world.repo));
    let machine = world.config.join("machine.toml");
    let mut text = std::fs::read_to_string(&machine).expect("machine.toml");
    text.push_str(&format!(
        "\n[trust.\"{key}\"]\ngranted_at = \"2026-10-13\"\nreviewed_by = \"the release suite\"\n"
    ));
    std::fs::write(&machine, text).expect("machine.toml");
}

/// The replay arguments the plugin passes, with extra flags.
fn replay_args<'a>(task_id: &'a str, recipe: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec!["dataset", "replay", "--task", task_id, "--recipe", recipe];
    args.extend_from_slice(extra);
    args
}

/// The replay's own trial row: (design sha, contract hash, outcome, arm).
fn replay_trial(world: &World, run: &str) -> (Option<String>, String, String, String) {
    let conn = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("the ledger");
    conn.query_row(
        "SELECT design_sha256, contract_hash, outcome, arm_recipe_id FROM trials
          WHERE arm_run_id = ?1",
        [run],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )
    .expect("the replay's trial")
}

/// The run a protocol replay's worker spawn line names.
fn replay_run_of(stdout: &str) -> String {
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|line| line["greenlift"] == "spawn" && line["agent_kind"] == "worker")
        .and_then(|line| line["run"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("no worker spawn line: {stdout}"))
}

/// Every stderr line that starts with `greenlift dataset replay: <event> `.
fn replay_log_lines<'a>(stderr: &'a str, event: &str) -> Vec<&'a str> {
    let prefix = format!("greenlift dataset replay: {event} ");
    stderr
        .lines()
        .filter(|line| line.starts_with(&prefix))
        .collect()
}

/// `--design`: a missing or oversized file is refused before anything
/// runs; a 10 KiB one goes verbatim into the worker's package, its sha-256
/// on the trial and in the manifest, while the trial's contract hash stays
/// the source run's; without the flag the trial records no design.
#[test]
fn a_replay_design_reaches_the_package_and_the_trial_and_nothing_else() {
    let (world, task_id, recipe) = world_with_accepted_run("replay-design");
    // The arm that takes a design: a revision of the covering recipe.
    let candidate = format!(
        "{}\n[[recipes]]\nname = \"src-change\"\nscope_within = [\"src/**\"]\n\
         tier = \"implementation\"\nrevision = 1\nrequires_design = true\n",
        std::fs::read_to_string(&recipe).expect("candidate")
    );
    std::fs::write(&recipe, &candidate).expect("candidate with a designed arm");
    grant_candidate(&world, &candidate);
    let recipe = recipe.to_string_lossy().to_string();
    // The world's one run so far is the accepted source.
    let source_run = world.only_run_id();
    let source_receipt: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(world.run_dir(&source_run).join("receipt.json"))
            .expect("source receipt"),
    )
    .expect("receipt json");

    // Refused before anything runs: oversized, then missing.
    let big = world.root.join("big.md");
    std::fs::write(&big, "b".repeat(20 * 1024)).expect("big design");
    let missing = world.root.join("absent.md");
    let launches = world.worker_launches();
    for design in [&big, &missing] {
        let design = design.to_string_lossy().to_string();
        let out = world.plugin().run(
            &replay_args(&task_id, &recipe, &["--design", &design, "--protocol"]),
            &[],
        );
        let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
        assert_ne!(out.status.code(), Some(0), "{stdout}\n{stderr}");
        assert!(stderr.contains("refused (design_unreadable)"), "{stderr}");
        assert!(!stdout.contains("\"spawn\""), "{stdout}");
        assert!(replay_log_lines(&stderr, "start").is_empty(), "{stderr}");
    }
    assert!(!world.state.join("worktrees").join("replay").exists());
    assert_eq!(world.worker_launches(), launches);

    let design_text = "# design\n".to_string() + &"d".repeat(10 * 1024) + "\n";
    let design = world.root.join("design.md");
    std::fs::write(&design, &design_text).expect("design");
    let design = design.to_string_lossy().to_string();
    let out = world.plugin().run(
        &replay_args(&task_id, &recipe, &["--design", &design, "--protocol"]),
        &[],
    );
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    let run = replay_run_of(&stdout);
    let sha = greenlift_core::ids::sha256_hex(design_text.as_bytes());
    let (design_sha, contract_hash, outcome, _) = replay_trial(&world, &run);
    assert_eq!(design_sha.as_deref(), Some(sha.as_str()));
    assert_eq!(
        Some(contract_hash.as_str()),
        source_receipt["contract_hash"].as_str(),
        "the trial keeps the source run's contract hash"
    );
    assert_eq!(outcome, "accepted", "{stderr}");
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(world.run_dir(&run).join("manifest.json")).expect("manifest"),
    )
    .expect("manifest json");
    assert_eq!(manifest["design"].as_str(), Some(design_text.as_str()));
    assert_eq!(manifest["design_sha256"].as_str(), Some(sha.as_str()));
    assert!(manifest["package_bytes"].as_u64().expect("package bytes") >= design_text.len() as u64);

    let out = world
        .plugin()
        .run(&replay_args(&task_id, &recipe, &["--protocol"]), &[]);
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    let run = replay_run_of(&stdout);
    let (design_sha, _, outcome, _) = replay_trial(&world, &run);
    assert_eq!(design_sha, None);
    assert_eq!(outcome, "accepted", "{stderr}");
    world.stop_coordinator();
}

/// A world whose accepted run is a typed change (`mechanical`), routed by
/// `change-mechanical` revision 1 at the implementation tier, and a
/// candidate whose revision 2 moves that type to the research tier.
fn world_with_typed_accepted_run(name: &str) -> (World, String, PathBuf) {
    let world = World::new(name);
    git(
        &world.repo,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/acme/widgets.git",
        ],
    );
    world.write_policy(3);
    let typed = |revision: u32, tier: &str| {
        format!(
            "\n[[recipes]]\nname = \"change-mechanical\"\nrevision = {revision}\nkind = \"change\"\n\
             scope_within = [\"src/**\"]\ntask_type = [\"mechanical\"]\ntier = \"{tier}\"\n"
        )
    };
    let policy_path = world.repo.join("greenlift.toml");
    let policy = format!(
        "{}{}",
        std::fs::read_to_string(&policy_path).expect("policy"),
        typed(1, "implementation")
    );
    std::fs::write(&policy_path, &policy).expect("typed policy");
    git(&world.repo, &["add", "greenlift.toml"]);
    git(&world.repo, &["commit", "-q", "-m", "typed recipe"]);
    let hash = RepoPolicy::from_toml_str(&policy)
        .expect("valid policy")
        .authority_hash();
    world.write_machine(&hash, "");
    let task = world.root.join("typed.json");
    std::fs::write(
        &task,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "task_type": "mechanical",
            "objective": "an easy one",
            "base_ref": "HEAD",
            "write_scope": ["src/**"],
            "acceptance": ["src/main.rs no longer exists"],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("typed task");
    let accepted = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(
        accepted.status.code(),
        Some(0),
        "{}",
        text(&accepted.stderr)
    );
    let run_id = World::run_id_of(&text(&accepted.stdout));
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    let task_id = ledger
        .task_of_run(&greenlift_core::ids::RunId::from_stored(run_id))
        .expect("query task")
        .expect("the run is on record under a task");
    let recipe = world.root.join("candidate.toml");
    let candidate = format!("{policy}{}", typed(2, "research"));
    std::fs::write(&recipe, &candidate).expect("candidate");
    grant_candidate(&world, &candidate);
    (world, task_id.as_str().to_string(), recipe)
}

/// A typed change replayed under its research candidate: the dry run names
/// the research recipe, tier and model before anything is spent, and the
/// replay itself runs the research model first, records a valid trial and
/// prints exactly one start and one end line.
#[test]
fn a_typed_replay_names_its_research_arm_and_logs_one_start_and_end() {
    let (world, task_id, recipe) = world_with_typed_accepted_run("replay-typed");
    let recipe = recipe.to_string_lossy().to_string();
    let launches = world.worker_launches();
    let dry = world
        .command(&[])
        .args(replay_args(&task_id, &recipe, &["--dry-run"]))
        .output()
        .expect("greenlift runs");
    let (stdout, stderr) = (text(&dry.stdout), text(&dry.stderr));
    assert_eq!(dry.status.code(), Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains("task type: mechanical"), "{stdout}");
    assert!(
        stdout.contains("arm: change-mechanical revision 2, tier research, model haiku"),
        "{stdout}"
    );
    assert!(stdout.contains("design: none"), "{stdout}");
    assert_eq!(
        world.worker_launches(),
        launches,
        "a dry run spends nothing"
    );
    assert!(replay_log_lines(&stderr, "start").is_empty(), "{stderr}");

    let out = world
        .plugin()
        .run(&replay_args(&task_id, &recipe, &["--protocol"]), &[]);
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    let run = replay_run_of(&stdout);
    let (design_sha, _, outcome, _) = replay_trial(&world, &run);
    assert_eq!(design_sha, None);
    assert_eq!(outcome, "accepted", "{stderr}");
    let starts = replay_log_lines(&stderr, "start");
    let ends = replay_log_lines(&stderr, "end");
    assert_eq!(starts.len(), 1, "{stderr}");
    assert_eq!(ends.len(), 1, "{stderr}");
    let task = format!("task={task_id}");
    assert!(starts[0].contains("type=mechanical"), "{}", starts[0]);
    assert!(starts[0].contains(&task), "{}", starts[0]);
    assert!(starts[0].contains("model=haiku"), "{}", starts[0]);
    assert!(starts[0].contains(" load="), "{}", starts[0]);
    for field in [
        "type=mechanical",
        task.as_str(),
        "outcome=accepted",
        "model=haiku",
        " cost=",
        " wall=",
        " load=",
    ] {
        assert!(ends[0].contains(field), "{field} missing: {}", ends[0]);
    }
    world.stop_coordinator();
}

// A machine.toml from before the native mod still loads: its `[sandbox]`
// section, keys and all, parses and is reported as no longer read, by the
// real `greenlift doctor` in text and in `--json`.
#[test]
fn doctor_reports_a_sandbox_section_as_no_longer_read() {
    let world = World::new("doctor-sandbox");
    let hash = world.write_policy(3);
    world.write_machine(
        &hash,
        "[sandbox]\nenabled = true\nwritable = [\"~/scratch\"]\n",
    );
    let sentence = "[sandbox] in machine.toml is no longer read";
    let human = world.greenlift(&["doctor"]);
    let human_out = format!("{}{}", text(&human.stdout), text(&human.stderr));
    assert!(human_out.contains(sentence), "{human_out}");
    let json = world.greenlift(&["doctor", "--json"]);
    let report: serde_json::Value =
        serde_json::from_str(&text(&json.stdout)).expect("doctor --json prints JSON");
    let findings = report["findings"].as_array().expect("findings");
    assert!(
        findings
            .iter()
            .any(|finding| finding["component"] == "sandbox"
                && finding["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.starts_with(sentence))),
        "{report}"
    );
}

// A machine.toml from before the native mod still loads: `[permissions]
// allowed_tools` parses, its trust grant still holds, and the real `greenlift
// doctor` reports the key as no longer read, in text and in `--json`.
#[test]
fn doctor_reports_allowed_tools_as_no_longer_read() {
    let world = World::new("doctor-allowed-tools");
    let hash = world.write_policy(3);
    world.write_machine(
        &hash,
        "[permissions]\nallowed_tools = [\"Edit\", \"Write\", \"Bash(cargo test:*)\"]\n",
    );
    let sentence = "[permissions] allowed_tools in machine.toml is no longer read";
    let human = world.greenlift(&["doctor"]);
    let human_out = format!("{}{}", text(&human.stdout), text(&human.stderr));
    assert!(human_out.contains(sentence), "{human_out}");
    let json = world.greenlift(&["doctor", "--json"]);
    let report: serde_json::Value =
        serde_json::from_str(&text(&json.stdout)).expect("doctor --json prints JSON");
    let findings = report["findings"].as_array().expect("findings");
    assert!(
        findings
            .iter()
            .any(|finding| finding["component"] == "permissions"
                && finding["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.starts_with(sentence))),
        "{report}"
    );
    assert!(
        findings
            .iter()
            .any(|finding| finding["component"] == "trust" && finding["level"] == "ok"),
        "the grant written before the key was retired still holds: {report}"
    );
    // And it admits a run: the key changes neither the grant nor the
    // authority it was issued for.
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stderr = text(&run.stderr);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}\n{stderr}",
        text(&run.stdout)
    );
    assert!(!stderr.contains("trust"), "{stderr}");
}

const DEFAULT_CHECK: &str = "[[verification.profiles.default.commands]]\n\
     argv = [\"sh\", \"-c\", \"test ! -f src/main.rs\"]\n\
     timeout_seconds = 30\n";

const RECIPE: &str =
    "\n[[recipes]]\nname = \"docs\"\nscope_within = [\"docs/**\"]\ntier = \"research\"\n";

/// The trust status a run recorded, from the ledger itself.
fn trust_status_of(world: &World, run_id: &str) -> Option<String> {
    let conn = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("ledger");
    conn.query_row(
        "SELECT trust_status FROM runs WHERE id = ?1",
        [run_id],
        |row| row.get::<_, Option<String>>(0),
    )
    .expect("the run is on record")
}

const BYPASS_ENV: (&str, &str) = ("GREENLIFT_PERMISSION_MODE", "bypassPermissions");

// A bypass-permissions session admits its own run without a grant and
// writes nothing; the other runs of the same repository stay blocked.
// The variables are set on the spawned `greenlift`, never on this process.
#[test]
fn a_bypass_session_run_is_admitted_without_a_grant_and_writes_nothing() {
    let world = World::new("bypass-session");
    // A check that fails when the plugin's mode leaks into a check's env.
    world.write_policy_verifying(
        3,
        120,
        &format!(
            "{DEFAULT_CHECK}[[verification.profiles.default.commands]]\n\
             argv = [\"sh\", \"-c\", \"test -z \\\"$GREENLIFT_PERMISSION_MODE\\\"\"]\n\
             timeout_seconds = 30\n"
        ),
    );
    let machine = world.config.join("machine.toml");
    std::fs::write(
        &machine,
        format!("schema_version = 1\n{PRICING}\n{NO_DISK_FLOOR}"),
    )
    .expect("machine");
    let before = std::fs::read(&machine).expect("machine");
    let task = world.write_task("task.json", "off");
    let task_arg = task.to_str().unwrap();

    // Without the mode: blocked, as ever.
    let plain = world.greenlift(&["run", "--task", task_arg]);
    assert_eq!(plain.status.code(), Some(3), "{}", text(&plain.stderr));
    assert!(text(&plain.stderr).contains("missing_trust_grant"));

    // The mode without the plugin as host: not honoured, nothing runs.
    let hostless = world
        .command(&[BYPASS_ENV])
        .args(["run", "--task", task_arg, "--protocol"])
        .output()
        .expect("greenlift runs");
    assert_ne!(
        hostless.status.code(),
        Some(0),
        "{}",
        text(&hostless.stderr)
    );
    assert!(
        !text(&hostless.stderr).contains("bypass"),
        "{}",
        text(&hostless.stderr)
    );

    // From the plugin, in a bypass session: admitted, recorded, silent on disk.
    let admitted = world.greenlift_with_env(&["run", "--task", task_arg], &[BYPASS_ENV]);
    assert_eq!(
        admitted.status.code(),
        Some(0),
        "{}\n{}",
        text(&admitted.stdout),
        text(&admitted.stderr)
    );
    let run_id = World::run_id_of(&text(&admitted.stdout));
    assert_eq!(
        trust_status_of(&world, &run_id).as_deref(),
        Some("bypass_session")
    );
    assert_eq!(std::fs::read(&machine).expect("machine"), before);
    let decisions: Vec<_> = events_jsonl(&world.run_dir(&run_id))
        .into_iter()
        .filter(|entry| {
            entry["event"]["kind"] == "decision" && entry["event"]["what"] == "trust_bypass_session"
        })
        .collect();
    assert_eq!(decisions.len(), 1, "{decisions:?}");
    let reason = decisions[0]["event"]["reason"].as_str().expect("a reason");
    assert!(
        reason.contains("this bypass-permissions session only"),
        "{reason}"
    );
    assert!(!reason.contains("trust grant"), "{reason}");

    // The next run without the mode meets an ungranted repository again.
    let after = world.greenlift(&["run", "--task", task_arg]);
    assert_eq!(after.status.code(), Some(3), "{}", text(&after.stderr));
    assert!(text(&after.stderr).contains("missing_trust_grant"));
}

// Only the missing grant is set aside: a second blocker still stops a bypass run.
#[test]
fn a_bypass_session_run_still_stops_on_another_blocker() {
    let world = World::new("bypass-other-blocker");
    world.write_policy(3);
    // No grant, and a model the machine does not allow.
    std::fs::write(
        world.config.join("machine.toml"),
        format!("schema_version = 1\nallowed_models = [\"haiku\"]\n{PRICING}\n{NO_DISK_FLOOR}"),
    )
    .expect("machine");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift_with_env(&["run", "--task", task.to_str().unwrap()], &[BYPASS_ENV]);
    assert_eq!(run.status.code(), Some(3), "{}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains("model_unavailable"),
        "{}",
        text(&run.stderr)
    );
}

// ADR-0007: a repository is trusted once, written to `[trust_repos]` by
// `trust grant` without a key (private, under the lock), and a change to
// its commands runs, warns once on stderr and is recorded on the run.
#[test]
fn a_repository_is_trusted_once_and_a_command_change_warns_once() {
    let permit = std::sync::Arc::new(common::WorldPermit::acquire(2));
    let world = World::with_permit("trust-once", permit.clone());
    world.write_policy(3);
    let machine = world.config.join("machine.toml");
    std::fs::write(
        &machine,
        format!("schema_version = 1\n{PRICING}\n{NO_DISK_FLOOR}"),
    )
    .expect("machine");
    let task = world.write_task("task.json", "off");

    let blocked = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(blocked.status.code(), Some(3), "{}", text(&blocked.stderr));
    assert!(text(&blocked.stderr).contains("missing_trust_grant"));

    let grant = world.greenlift(&["trust", "grant", "--reviewed-by", "the suite"]);
    assert_eq!(grant.status.code(), Some(0), "{}", text(&grant.stderr));
    assert!(
        !text(&grant.stderr).contains("deprecated"),
        "the repository grant is not the deprecated one: {}",
        text(&grant.stderr)
    );
    let written = std::fs::read_to_string(&machine).expect("machine");
    assert!(written.contains("[trust_repos."), "{written}");
    // toml_edit writes a hex key bare, so `[trust.` (never `[trust_repos.`)
    // is what a legacy grant would add. The world wrote machine.toml before
    // the grant, which keeps an existing file's mode; a new file is 0600
    // (`trust::tests::a_repository_grant_is_written_private_under_trust_repos_and_once`).
    assert!(!written.contains("[trust."), "{written}");
    let show = world.greenlift(&["trust", "show"]);
    assert!(
        text(&show.stdout).contains("repository: granted "),
        "{}",
        text(&show.stdout)
    );

    // The first run: nothing changed since the grant recorded its
    // declaration, and the run records which grant admitted it.
    let first = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stderr = text(&first.stderr);
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}\n{stderr}",
        text(&first.stdout)
    );
    assert!(!stderr.contains("commands changed"), "{stderr}");
    let first_id = World::run_id_of(&text(&first.stdout));
    assert_eq!(
        trust_status_of(&world, &first_id).as_deref(),
        Some("repository")
    );

    // A recipe-only edit is not a command change, and the new policy hash
    // needs no new grant.
    world.write_policy_verifying(3, 120, &format!("{DEFAULT_CHECK}{RECIPE}"));
    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    assert_eq!(plan.status.code(), Some(0), "{}", text(&plan.stderr));
    assert!(!text(&plan.stderr).contains("commands changed"));

    // A changed verification command: `plan` and `trust show` report it
    // without consuming it; `run` says it once.
    world.write_policy_verifying(
        3,
        120,
        &format!(
            "{RECIPE}[[verification.profiles.default.commands]]\n\
             argv = [\"sh\", \"-c\", \"test ! -f src/main.rs && true\"]\n\
             timeout_seconds = 30\n"
        ),
    );
    for _ in 0..2 {
        let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
        assert_eq!(plan.status.code(), Some(0), "{}", text(&plan.stderr));
        assert!(
            text(&plan.stderr).contains("greenlift: commands changed in greenlift.toml since"),
            "plan reports the pending change every time: {}",
            text(&plan.stderr)
        );
    }
    let show = world.greenlift(&["trust", "show", "--json"]);
    let shown: serde_json::Value = serde_json::from_slice(&show.stdout).expect("show json");
    assert!(shown["pending_change"]["lines"][0]
        .as_str()
        .is_some_and(|line| line.starts_with("~ changed check")));
    let second = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    let stderr = text(&second.stderr);
    assert_eq!(
        second.status.code(),
        Some(0),
        "{}\n{stderr}",
        text(&second.stdout)
    );
    assert_eq!(
        stderr
            .matches("greenlift: commands changed in greenlift.toml since")
            .count(),
        1,
        "{stderr}"
    );
    let second_id = World::run_id_of(&text(&second.stdout));
    let events = events_jsonl(&world.run_dir(&second_id));
    assert!(
        events
            .iter()
            .any(|e| e["event"]["kind"] == "decision" && e["event"]["what"] == "commands_changed"),
        "the run records commands_changed"
    );
    let third = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(third.status.code(), Some(0), "{}", text(&third.stderr));
    assert!(
        !text(&third.stderr).contains("commands changed"),
        "the next run prints nothing: {}",
        text(&third.stderr)
    );
    let plan = world.greenlift(&["plan", "--task", task.to_str().unwrap()]);
    assert!(!text(&plan.stderr).contains("commands changed"));

    // A caller that tells the person records the change itself: the
    // mark-reported call returns it, the next `trust show` does not.
    world.write_policy_verifying(3, 120, &format!("{DEFAULT_CHECK}{RECIPE}"));
    let pending = world.greenlift(&["trust", "show", "--json"]);
    let pending: serde_json::Value = serde_json::from_slice(&pending.stdout).expect("show json");
    assert!(
        pending["pending_change"]["lines"][0].is_string(),
        "{pending}"
    );
    let marked = world.greenlift(&["trust", "show", "--json", "--mark-reported"]);
    let marked: serde_json::Value = serde_json::from_slice(&marked.stdout).expect("marked json");
    assert!(marked["pending_change"]["lines"][0]
        .as_str()
        .is_some_and(|line| line.starts_with("~ changed check")));
    let after = world.greenlift(&["trust", "show", "--json"]);
    let after: serde_json::Value = serde_json::from_slice(&after.stdout).expect("show json");
    assert!(after.get("pending_change").is_none(), "{after}");
    // Another repository stays blocked: the grant is this repository's.
    let other = World::with_permit("trust-once-other", permit.clone());
    other.write_policy(3);
    std::fs::write(
        other.config.join("machine.toml"),
        std::fs::read_to_string(&machine).expect("machine"),
    )
    .expect("copied settings");
    let other_task = other.write_task("task.json", "off");
    let blocked = other.greenlift(&["plan", "--task", other_task.to_str().unwrap()]);
    assert_eq!(blocked.status.code(), Some(3), "{}", text(&blocked.stderr));
}

// `--key` still writes a legacy grant for the exact policy, says it is
// deprecated, and a run it admits records `legacy_exact`, which `doctor`
// counts over the last 30 days.
#[test]
fn a_legacy_key_grant_still_works_is_deprecated_and_counted_by_doctor() {
    let permit = std::sync::Arc::new(common::WorldPermit::acquire(2));
    let world = World::with_permit("trust-legacy", permit.clone());
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(0), "{}", text(&run.stderr));
    let run_id = World::run_id_of(&text(&run.stdout));
    assert_eq!(
        trust_status_of(&world, &run_id).as_deref(),
        Some("legacy_exact")
    );

    let doctor = world.greenlift(&["doctor", "--json"]);
    let report: serde_json::Value = serde_json::from_slice(&doctor.stdout).expect("doctor json");
    let legacy = report["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|finding| finding["component"] == "legacy grants")
        .unwrap_or_else(|| panic!("no legacy grants line: {report}"));
    assert!(
        legacy["detail"]
            .as_str()
            .is_some_and(|detail| detail.starts_with("1 run(s) in the last 30 days")),
        "{legacy}"
    );

    // The deprecated spelling, on a machine with no grant yet.
    let fresh = World::with_permit("trust-legacy-key", permit.clone());
    fresh.write_policy(3);
    let show = fresh.greenlift(&["trust", "show", "--json"]);
    let shown: serde_json::Value = serde_json::from_slice(&show.stdout).expect("show json");
    let key = shown["grant_key"].as_str().expect("grant_key");
    let grant = fresh.greenlift(&["trust", "grant", "--key", key, "--reviewed-by", "the suite"]);
    assert_eq!(grant.status.code(), Some(0), "{}", text(&grant.stderr));
    assert!(
        text(&grant.stderr).contains("--key is deprecated"),
        "{}",
        text(&grant.stderr)
    );
    let written = std::fs::read_to_string(fresh.config.join("machine.toml")).expect("machine");
    assert!(written.contains("[trust."), "{written}");
    assert!(!written.contains("[trust_repos"), "{written}");
}

// The isolated path is pinned by a document of what a run leaves behind:
// events, ledger transitions, logs, the worktree layout and the receipt's
// checks. It was generated by this same test body at the commit before
// local workspace reuse existed and at the branch point; it is written only
// with `GREENLIFT_GOLDEN_GENERATE_AT_COMMIT` set, at a commit that predates the
// change, and a difference from it means the isolated path moved (ADR-0009).

/// Ids, shas, timestamps and absolute paths replaced by placeholders.
fn golden_normalized(world: &World, run_id: &str, raw: &str) -> String {
    let mut text = raw.replace(run_id, "<run>");
    text = text.replace(&world.root.to_string_lossy().to_string(), "<root>");
    let mut out = String::new();
    let mut run = String::new();
    for ch in text.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_hexdigit() {
            run.push(ch);
            continue;
        }
        if run.len() >= 12 && run.chars().any(|c| c.is_ascii_digit()) {
            out.push_str("<hex>");
        } else {
            out.push_str(&run);
        }
        run.clear();
        out.push(ch);
    }
    out.pop();
    out
}

fn golden_children(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|listing| {
            listing
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn golden_document(world: &World, run_id: &str, label: &str) -> serde_json::Value {
    // A dispatch id is `disp-<run>-<attempt><process id in hex>`: the
    // attempt is the part that is the path's, the process id is not.
    let norm = |raw: &str| {
        let text = golden_normalized(world, run_id, raw);
        match text.strip_prefix("disp-") {
            Some(rest) => {
                let attempt = rest.rsplit('-').next().and_then(|tail| tail.chars().next());
                format!("disp-<id>-{}", attempt.unwrap_or('?'))
            }
            None => text,
        }
    };
    let run_dir = world.run_dir(run_id);
    let events: Vec<serde_json::Value> = events_jsonl(&run_dir)
        .iter()
        .filter(|event| event["event"]["kind"] != "stderr")
        .map(|event| {
            let body = &event["event"];
            let mut kept = serde_json::Map::new();
            kept.insert("kind".into(), body["kind"].clone());
            for field in ["what", "reason", "step", "state", "name", "label"] {
                if let Some(value) = body[field].as_str() {
                    kept.insert(field.into(), norm(value).into());
                }
            }
            // A guidance decision's reason says what the machine has (an
            // `greentopo` on PATH or not, and how it failed), and how many of
            // them there are follows from that: the decision and its place
            // in the stream are pinned, its reason and repeats are not.
            if body["kind"] == "decision" && body["what"] == "guidance" {
                kept.insert("reason".into(), "<what the machine has>".into());
            }
            serde_json::Value::Object(kept)
        })
        .collect();
    // A `guidance_index` decision (ADR-0066) lists the rule ids the
    // machine's corpus gives as lines: a measurement, not the path's shape.
    let mut events: Vec<serde_json::Value> = events
        .into_iter()
        .filter(|event| !(event["kind"] == "decision" && event["what"] == "guidance_index"))
        .collect();
    events.dedup_by(|later, earlier| {
        later == earlier && later["what"] == "guidance" && later["kind"] == "decision"
    });
    let explain = text(&world.greenlift(&["explain", run_id]).stdout);
    let transitions: Vec<String> = explain
        .lines()
        .filter(|line| line.starts_with("  ") && !line.starts_with("   ") && line.contains(" -> "))
        .map(norm)
        .collect();
    let mut document = serde_json::json!({
        "scenario": label,
        "events": events,
        "transitions": transitions,
        "logs": golden_children(&run_dir.join("logs")),
        "worktrees": golden_children(&world.state.join("worktrees").join(run_id)),
        "verify": golden_children(&world.state.join("verify").join(run_id)),
    });
    if let Ok(raw) = std::fs::read_to_string(run_dir.join("receipt.json")) {
        let receipt: serde_json::Value = serde_json::from_str(&raw).expect("receipt json");
        let verification = &receipt["verification"];
        let checks: Vec<serde_json::Value> = verification["checks"]
            .as_array()
            .map(|all| {
                all.iter()
                    .map(|check| {
                        serde_json::json!({
                            "label": check["label"],
                            "log": Path::new(check["log_path"].as_str().unwrap_or(""))
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string()),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        document["receipt"] = serde_json::json!({
            "attempts": receipt["attempts"],
            "baseline_cached": verification["baseline_cached"],
            "checks": checks,
        });
    }
    document
}

#[test]
fn the_isolated_path_leaves_what_it_always_left() {
    let permit = std::sync::Arc::new(common::WorldPermit::acquire(2));
    let isolated = [("GREENLIFT_WORKSPACE", "isolated")];
    let mut scenarios = Vec::new();

    // An accepted run with one setup step.
    let world = World::with_permit("golden-accepted", permit.clone());
    let hash = world.write_policy_verifying(
        3,
        120,
        "[[verification.profiles.default.setup]]\n\
         argv = [\"sh\", \"-c\", \"echo installed\"]\n\
         timeout_seconds = 30\n\n\
         [[verification.profiles.default.commands]]\n\
         argv = [\"sh\", \"-c\", \"test ! -f src/main.rs\"]\n\
         timeout_seconds = 30\n",
    );
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift_with_env(&["run", "--task", task.to_str().unwrap()], &isolated);
    let stdout = text(&run.stdout);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{stdout}\n{}",
        text(&run.stderr)
    );
    let run_id = World::run_id_of(&stdout);
    scenarios.push(golden_document(&world, &run_id, "accepted-with-setup"));

    // A base whose setup fails: blocked before any launch.
    let world = World::with_permit("golden-blocked", permit.clone());
    let hash = world.write_policy_verifying(
        3,
        120,
        "[[verification.profiles.default.setup]]\n\
         argv = [\"sh\", \"-c\", \"echo install failed >&2; exit 1\"]\n\
         timeout_seconds = 30\n\n\
         [[verification.profiles.default.commands]]\n\
         argv = [\"sh\", \"-c\", \"test ! -f src/main.rs\"]\n\
         timeout_seconds = 30\n",
    );
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift_with_env(&["run", "--task", task.to_str().unwrap()], &isolated);
    assert_eq!(run.status.code(), Some(3), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    scenarios.push(golden_document(&world, &run_id, "blocked-by-failed-setup"));

    let mut rendered = serde_json::to_string_pretty(&serde_json::json!(scenarios)).expect("json");
    rendered.push('\n');
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/isolated-run.json");
    // Only run at a commit that predates the change being pinned (the
    // golden is produced there, and again at the branch point, and the two
    // must agree); a branch's own test never rewrites it.
    if std::env::var_os("GREENLIFT_GOLDEN_GENERATE_AT_COMMIT").is_some() {
        std::fs::create_dir_all(path.parent().expect("dir")).expect("golden dir");
        std::fs::write(&path, &rendered).expect("write the golden");
        return;
    }
    let committed = std::fs::read_to_string(&path).expect("the golden is committed");
    assert_eq!(
        rendered, committed,
        "the isolated path moved: an event, a transition, a log name or the layout differs from the golden"
    );
}

/// A marker a dead in-place run would leave, for a run the ledger knows
/// nothing about.
fn plant_unrecorded_marker(worktree: &Path, git_dir: &Path, run: &str) {
    let head = git(worktree, &["rev-parse", "HEAD"]).trim().to_string();
    let listing = git(worktree, &["ls-files", "-s"]).trim().to_string();
    let markers = git_dir.join("greenlift-inplace");
    std::fs::create_dir_all(&markers).expect("mkdir");
    std::fs::write(
        markers.join(format!("{run}.json")),
        serde_json::json!({
            "run": run,
            "stage": "running",
            "head_symbolic": null,
            "head_sha": head,
            "start": head,
            "index_listing": listing,
            "target": null,
            "exported": null,
        })
        .to_string(),
    )
    .expect("marker");
}

// `resume --retire` with no run id looks in every worktree of the
// repository it runs from, says one line per run it finds, and a marker whose
// run the ledger has never seen is kept with that sentence, not guessed at.
#[test]
fn resume_retire_with_no_id_scans_each_linked_worktree_and_keeps_unrecorded_runs() {
    let world = World::new("retire-scan");
    let other = world.root.join("other-wt");
    git(
        &world.repo,
        &[
            "worktree",
            "add",
            "-q",
            &other.to_string_lossy(),
            "-b",
            "other",
        ],
    );
    let other_git = world.repo.join(".git/worktrees/other-wt");
    assert!(other_git.is_dir(), "{}", other_git.display());
    plant_unrecorded_marker(&world.repo, &world.repo.join(".git"), "run-primary");
    plant_unrecorded_marker(&other, &other_git, "run-linked");
    std::fs::write(other.join("edit.txt"), "the dead run's edit\n").expect("edit");

    let out = world.greenlift(&["resume", "--retire"]);
    let said = text(&out.stdout);
    for run in ["run-primary", "run-linked"] {
        assert_eq!(
            said.lines()
                .filter(|line| line.starts_with(&format!("{run}: kept, no such run on record")))
                .count(),
            1,
            "one line for {run}: {said}\n{}",
            text(&out.stderr)
        );
    }
    assert!(
        !said.contains("no run worktree is retained"),
        "markers were found: {said}"
    );
    assert!(
        other.join("edit.txt").exists(),
        "a run the ledger does not know is not touched"
    );
    assert!(other_git
        .join("greenlift-inplace/run-linked.json")
        .is_file());
    assert!(world
        .repo
        .join(".git/greenlift-inplace/run-primary.json")
        .is_file());
    assert!(other.is_dir(), "the directory survives");
}

// Nothing to retire anywhere keeps the sentence it always printed.
#[test]
fn resume_retire_with_no_id_and_no_markers_says_nothing_is_retained() {
    let world = World::new("retire-none");
    let out = world.greenlift(&["resume", "--retire"]);
    assert!(
        text(&out.stdout).contains("no run worktree is retained"),
        "{}\n{}",
        text(&out.stdout),
        text(&out.stderr)
    );
}

// A marker greenlift cannot read is a run it cannot vouch for: `resume --retire`
// says which file and why, leaves it where it is, and `doctor` warns instead
// of reading a clean scan.
#[test]
fn an_unreadable_marker_is_named_by_retire_and_warned_by_doctor() {
    let world = World::new("retire-unreadable");
    let markers = world.repo.join(".git/greenlift-inplace");
    std::fs::create_dir_all(&markers).expect("mkdir");
    let bad = markers.join("run-garbled.json");
    std::fs::write(&bad, "{ not json").expect("garbage");

    let out = world.greenlift(&["resume", "--retire"]);
    let said = text(&out.stdout);
    assert!(
        said.contains("run-garbled.json cannot be read"),
        "{said}\n{}",
        text(&out.stderr)
    );
    assert!(
        !said.contains("no run worktree is retained"),
        "an unreadable marker is not an empty scan: {said}"
    );
    assert!(
        bad.is_file(),
        "greenlift does not delete what it cannot read"
    );
    assert_ne!(
        out.status.code(),
        Some(0),
        "something is kept for the person, so it is not a success: {said}"
    );

    let doctor = world.greenlift(&["doctor"]);
    let report = text(&doctor.stdout);
    let line = report
        .lines()
        .find(|line| line.contains("workspace"))
        .unwrap_or_else(|| panic!("a workspace line: {report}"));
    assert!(line.contains('!'), "a warning: {report}");
    assert!(
        report.contains("run-garbled.json") && report.contains("cannot be read"),
        "{report}"
    );
}

// A successor intent whose launch a preflight refuses (here the pricing
// one: the machine lost its price table) is handed back: the intent is
// pending again with the refusal recorded on it, not claimed by a run that
// has no row, so the next launch can take it at once.
#[test]
fn a_run_intent_refused_by_a_preflight_leaves_the_intent_pending_with_the_refusal() {
    let world = World::new("intent-refused");
    let hash = world.write_policy_stopping_on_scope(3);
    world.write_machine(&hash, "");
    let path = world.root.join("narrow.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Remove the entry point",
            "base_ref": "HEAD",
            "write_scope": ["docs/**"],
            "acceptance": ["src/main.rs no longer exists"],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("task");
    let run = world.greenlift(&["run", "--task", path.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(8), "{}", text(&run.stderr));
    let run_id = world.only_run_id();
    let decided = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "revise",
        "--widen-scope",
        "--actor",
        "orchestrator",
        "--json",
    ]);
    assert_eq!(decided.status.code(), Some(0), "{}", text(&decided.stderr));
    let decided: serde_json::Value = serde_json::from_str(&text(&decided.stdout)).expect("json");
    let intent_id = decided["successor_intent"]["intent_id"]
        .as_str()
        .expect("an intent")
        .to_string();

    let machine = world.config.join("machine.toml");
    let priced = std::fs::read_to_string(&machine).expect("machine.toml");
    assert!(priced.contains(PRICING));
    std::fs::write(&machine, priced.replace(PRICING, "")).expect("machine.toml");
    let refused = world.greenlift(&["run", "--intent", &intent_id]);
    assert_eq!(refused.status.code(), Some(3), "{}", text(&refused.stderr));

    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("ledger");
    let intent = ledger
        .successor_intent(&intent_id)
        .expect("read")
        .expect("the intent");
    assert_eq!(intent.state, greenlift_ledger::IntentState::Pending);
    assert_eq!(intent.run_id, None, "no claim names a run without a row");
    let refusal = ledger
        .intent_refusal(&intent_id)
        .expect("read")
        .expect("the refusal is recorded");
    assert!(refusal.contains("unpriced"), "{refusal}");
    assert_eq!(
        world.only_run_id(),
        run_id,
        "the refused launch made no run"
    );

    // With prices back, the intent can be launched again, but not inside the
    // backoff its refusal earned: it is listed with its refusal, not
    // launchable.
    std::fs::write(&machine, priced).expect("machine.toml");
    let gone = |_: u32| greenlift_ledger::SuccessorProcess::Gone;
    assert_eq!(ledger.listed_intents(&gone).expect("list").len(), 1);
    assert!(ledger.launchable_intents(&gone).expect("list").is_empty());

    // The real `native status` carries what the plugin reads to wait: the
    // refusal, how many times, and an RFC 3339 `retry_after` in the future.
    let status = world.greenlift(&["native", "status", "--session", "any-session"]);
    assert_eq!(status.status.code(), Some(0), "{}", text(&status.stderr));
    let status: serde_json::Value = serde_json::from_str(&text(&status.stdout)).expect("json");
    let listed = status["intents"]
        .as_array()
        .and_then(|intents| {
            intents
                .iter()
                .find(|i| i["intent_id"] == intent_id.as_str())
        })
        .unwrap_or_else(|| panic!("the refused intent is listed: {status}"));
    assert!(
        listed["refusal"]
            .as_str()
            .is_some_and(|r| r.contains("unpriced")),
        "{listed}"
    );
    assert_eq!(listed["refusal_count"], 1, "{listed}");
    let retry = chrono::DateTime::parse_from_rfc3339(
        listed["retry_after"].as_str().expect("a retry_after"),
    )
    .expect("an RFC 3339 retry_after the plugin's Date.parse reads");
    assert!(
        retry > chrono::Utc::now(),
        "the retry time is in the future: {listed}"
    );

    // Past the backoff the same intent is launchable again: a ledger whose
    // clock stands 61 s on sees it.
    struct Later;
    impl greenlift_ledger::Clock for Later {
        fn now_rfc3339(&self) -> String {
            (chrono::Utc::now() + chrono::Duration::seconds(61)).to_rfc3339()
        }
    }
    let later = greenlift_ledger::Ledger::open_with_clock(
        &world.state.join("ledger.sqlite"),
        Box::new(Later),
    )
    .expect("ledger");
    let launchable = later.launchable_intents(&gone).expect("list");
    assert_eq!(
        launchable.len(),
        1,
        "a refused intent recovers after its backoff"
    );
    assert_eq!(launchable[0].intent_id, intent_id);
}

#[test]
fn deciding_salvaged_with_a_contained_candidate_records_the_landing() {
    let world = World::new("salvage-landing");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "[spending]\nper_run_micros = 20000\n");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(5), "{}", text(&run.stderr));
    let run_id = world.only_run_id();

    // The person lands the worker's change (the deletion) as it is.
    let ledger =
        greenlift_ledger::Ledger::open(&world.state.join("ledger.sqlite")).expect("open ledger");
    let patch = greenlift_routing::learn::salvage::latest_candidate_patch(
        &ledger,
        &greenlift_core::ids::RunId::from_stored(&run_id),
    )
    .expect("read")
    .expect("a candidate patch");
    let patch = std::path::absolute(patch).expect("absolute");
    git(&world.repo, &["apply", &patch.to_string_lossy()]);
    git(&world.repo, &["add", "-A"]);
    git(&world.repo, &["commit", "-q", "-m", "land the candidate"]);
    let sha = git(&world.repo, &["rev-parse", "HEAD"]).trim().to_string();

    let salvage = world.greenlift(&[
        "decide",
        &run_id,
        "--answer",
        "salvaged",
        "--actor",
        "orchestrator",
        "--candidate",
        &sha,
    ]);
    assert_eq!(salvage.status.code(), Some(0), "{}", text(&salvage.stderr));
    assert!(
        text(&salvage.stdout).contains("candidate contained: yes"),
        "{}",
        text(&salvage.stdout)
    );

    let landing = ledger
        .landing_of(&greenlift_core::ids::RunId::from_stored(&run_id))
        .expect("read")
        .expect("a landing row");
    assert_eq!(landing.0, sha);
    world.stop_coordinator();
}

// The automatic prune of `resume --retire --all` (plan 2026-11-15, Phase 2).

const DAY: std::time::Duration = std::time::Duration::from_secs(86_400);

fn backdate(dir: &Path, age: std::time::Duration) {
    let when = std::time::SystemTime::now() - age;
    let touch = |path: &Path| {
        std::fs::File::open(path)
            .expect("open")
            .set_modified(when)
            .expect("set mtime");
    };
    for entry in std::fs::read_dir(dir).expect("list").flatten() {
        touch(&entry.path());
    }
    touch(dir);
}

/// A run row with a receipt and a run directory last touched `age` ago.
fn seed_run(world: &World, id: &str, status: &str, age: std::time::Duration) -> PathBuf {
    let ledger = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("open");
    ledger
        .execute(
            "INSERT INTO runs (id, repo_path, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            rusqlite::params![id, world.repo.to_string_lossy(), status],
        )
        .expect("insert a run");
    ledger
        .execute(
            "INSERT INTO receipts (run_id, receipt_json, hash, at) VALUES (?1, '{}', 'h', '2026-01-01T00:00:00Z')",
            [id],
        )
        .expect("store a receipt");
    let dir = world.state.join("runs").join(id);
    std::fs::create_dir_all(dir.join("logs")).expect("run dir");
    std::fs::write(dir.join("logs/check.log"), "x").expect("log");
    backdate(&dir.join("logs"), age);
    backdate(&dir, age);
    dir
}

fn world_with_ledger(tag: &str) -> World {
    let world = World::new(tag);
    let hash = world.write_policy(1);
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let first = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(first.status.code(), Some(5), "{}", text(&first.stderr));
    world
}

#[test]
fn retire_all_prunes_old_runs_once_a_day() {
    let world = world_with_ledger("autoprune");
    let first = seed_run(&world, "old-one", "failed", 31 * DAY);
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&swept.stdout);
    assert_eq!(
        swept.status.code(),
        Some(0),
        "{out}\n{}",
        text(&swept.stderr)
    );
    assert!(!first.exists(), "{out}");
    assert!(
        out.lines().any(|l| l.starts_with("prune  old-one  31d")),
        "{out}"
    );
    assert!(
        out.lines()
            .any(|l| l.starts_with("auto-prune ") && l.contains("pruned 1 of 1 older than 30d")),
        "{out}"
    );
    assert!(!out.contains("keep "), "{out}");
    let stamp = world.state.join("runs-prune.stamp");
    assert!(stamp.exists());

    let second = seed_run(&world, "old-two", "failed", 31 * DAY);
    let throttled = world.greenlift(&["resume", "--retire", "--all"]);
    let out = text(&throttled.stdout);
    assert!(second.exists(), "a fresh stamp throttles: {out}");
    assert!(!out.contains("auto-prune"), "{out}");

    std::fs::File::open(&stamp)
        .expect("stamp")
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(25 * 3600))
        .expect("age the stamp");
    let again = world.greenlift(&["resume", "--retire", "--all"]);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    assert!(!second.exists(), "{}", text(&again.stdout));
}

#[test]
fn the_age_the_off_switches_and_the_flag_decide_the_prune() {
    let world = world_with_ledger("autoprunecontrols");
    let old = seed_run(&world, "old-one", "failed", 31 * DAY);
    let stamp = world.state.join("runs-prune.stamp");

    let flagged = world.greenlift(&["resume", "--retire", "--all", "--no-prune"]);
    assert_eq!(flagged.status.code(), Some(0), "{}", text(&flagged.stderr));
    assert!(old.exists() && !stamp.exists());

    let off = world.greenlift_with_env(
        &["resume", "--retire", "--all"],
        &[("GREENLIFT_AUTO_PRUNE_DAYS", "0")],
    );
    assert_eq!(off.status.code(), Some(0), "{}", text(&off.stderr));
    assert!(old.exists() && !stamp.exists());
    assert!(text(&off.stderr).contains("auto-prune off"));
    assert!(!text(&off.stdout).contains("auto-prune off"));

    let invalid = world.greenlift_with_env(
        &["resume", "--retire", "--all"],
        &[("GREENLIFT_AUTO_PRUNE_DAYS", "soon")],
    );
    assert_eq!(invalid.status.code(), Some(2), "{}", text(&invalid.stderr));
    assert!(text(&invalid.stderr).contains("GREENLIFT_AUTO_PRUNE_DAYS"));
    assert!(old.exists() && !stamp.exists());
    assert!(
        text(&invalid.stdout).contains("no run worktree is retained"),
        "the retirement still ran: {}",
        text(&invalid.stdout)
    );

    let longer = world.greenlift_with_env(
        &["resume", "--retire", "--all"],
        &[("GREENLIFT_AUTO_PRUNE_DAYS", "40")],
    );
    assert_eq!(longer.status.code(), Some(0), "{}", text(&longer.stderr));
    assert!(old.exists(), "31 days is younger than 40");
    assert!(stamp.exists());
}

#[cfg(unix)]
#[test]
fn a_non_utf8_prune_age_is_invalid_for_retire_and_doctor() {
    use std::os::unix::ffi::OsStrExt;
    let world = world_with_ledger("autoprunenonutf8");
    let old = seed_run(&world, "old-one", "failed", 31 * DAY);
    let bad = std::ffi::OsStr::from_bytes(b"\xff\xfe");

    let retire = world
        .command(&[])
        .env("GREENLIFT_AUTO_PRUNE_DAYS", bad)
        .args(["resume", "--retire", "--all"])
        .output()
        .expect("greenlift runs");
    assert_eq!(retire.status.code(), Some(2), "{}", text(&retire.stderr));
    assert!(text(&retire.stderr).contains("GREENLIFT_AUTO_PRUNE_DAYS"));
    assert!(old.exists(), "an invalid age prunes nothing");

    let doctor = world
        .command(&[])
        .env("GREENLIFT_AUTO_PRUNE_DAYS", bad)
        .arg("doctor")
        .output()
        .expect("greenlift runs");
    assert!(
        text(&doctor.stdout).contains("prune age: invalid GREENLIFT_AUTO_PRUNE_DAYS"),
        "{}",
        text(&doctor.stdout)
    );
}

#[test]
fn an_invalid_prune_age_is_said_when_the_retirement_keeps_a_run() {
    let world = world_with_ledger("autoprunekept");
    let live = seed_run(&world, "live-one", "running", 1 * DAY);
    std::fs::create_dir_all(world.state.join("worktrees/live-one/checkout")).expect("worktree");
    let invalid = world.greenlift_with_env(
        &["resume", "--retire", "--all"],
        &[("GREENLIFT_AUTO_PRUNE_DAYS", "soon")],
    );
    assert_ne!(invalid.status.code(), Some(0), "{}", text(&invalid.stderr));
    assert!(
        text(&invalid.stderr).contains("GREENLIFT_AUTO_PRUNE_DAYS"),
        "{}",
        text(&invalid.stderr)
    );
    assert!(live.exists());
}

#[test]
fn a_planted_pruning_directory_is_finished_and_never_judged() {
    let world = world_with_ledger("autoprunecrash");
    let planted = world.state.join("runs/.pruning-x");
    std::fs::create_dir_all(planted.join("logs")).expect("plant");
    std::fs::write(planted.join("logs/a.log"), "x").expect("file");
    backdate(&planted, 40 * DAY);
    let preview = world.greenlift(&["resume", "--prune-runs", "0"]);
    assert!(!text(&preview.stdout).contains(".pruning-x"));
    assert!(planted.exists(), "a preview finishes nothing");
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    assert_eq!(swept.status.code(), Some(0), "{}", text(&swept.stderr));
    assert!(!planted.exists());
    assert!(!text(&swept.stdout).contains(".pruning-x"));
}

#[test]
fn a_pinned_source_run_is_kept_by_both_prunes() {
    let world = world_with_ledger("autoprunepin");
    let source = seed_run(&world, "src-run", "accepted", 31 * DAY);
    seed_run(&world, "verifier", "running", std::time::Duration::ZERO);
    let ledger = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("open");
    ledger
        .execute(
            "INSERT INTO candidate_inputs
                (run_id, source_run, candidate_index, candidate_commit, patch_sha256,
                 source_base_sha, target_base_sha, resolved_at)
             VALUES ('verifier', 'src-run', 1, 'c', 'p', 'b', 't', '2026-01-01T00:00:00Z')",
            [],
        )
        .expect("pin");
    drop(ledger);
    let preview = world.greenlift(&["resume", "--prune-runs", "0"]);
    let out = text(&preview.stdout);
    assert!(
        out.lines()
            .any(|l| l.starts_with("keep") && l.contains("src-run") && l.contains("pinned")),
        "{out}"
    );
    assert!(
        out.lines().last().is_some_and(|l| l.starts_with("kept ")),
        "{out}"
    );
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    assert_eq!(swept.status.code(), Some(0), "{}", text(&swept.stderr));
    assert!(source.exists());
}

#[test]
fn a_modified_child_checkout_keeps_its_old_root_run() {
    let world = world_with_ledger("autopruneroot");
    let root_id = world.only_run_id();
    let root = world.run_dir(&root_id);
    let checkout = root.join("packages/verify/child-1/verify-base");
    git(
        &world.repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &checkout.to_string_lossy(),
            "HEAD",
        ],
    );
    let tracked = git(&checkout, &["ls-files"]);
    let file = tracked.lines().next().expect("a tracked file");
    std::fs::write(checkout.join(file), "// edited\n").expect("edit");
    let ledger = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("open");
    ledger
        .execute(
            "INSERT OR REPLACE INTO receipts (run_id, receipt_json, hash, at) VALUES (?1, '{}', 'h', '2026-01-01T00:00:00Z')",
            [&root_id],
        )
        .expect("receipt");
    drop(ledger);
    backdate(&root.join("packages"), 40 * DAY);
    backdate(&root, 40 * DAY);

    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    assert!(root.exists(), "{}", text(&swept.stdout));
    let pruned = world.greenlift(&["resume", "--prune-runs", "0", "--write"]);
    assert!(root.exists(), "{}", text(&pruned.stdout));
    assert!(checkout.exists());
}

#[test]
fn retire_all_with_a_log_writes_prune_lines_and_no_keep_lines() {
    let world = world_with_ledger("autoprunelog");
    let old = seed_run(&world, "old-one", "failed", 31 * DAY);
    seed_run(&world, "old-live", "running", 31 * DAY);
    let log = world.state.join("resume.log");
    let swept = world.greenlift(&[
        "resume",
        "--retire",
        "--all",
        "--log",
        &log.to_string_lossy(),
    ]);
    assert_eq!(swept.status.code(), Some(0), "{}", text(&swept.stderr));
    let logged = std::fs::read_to_string(&log).expect("log");
    assert!(logged.contains("prune  old-one"), "{logged}");
    assert!(logged.contains("auto-prune "), "{logged}");
    assert!(!logged.lines().any(|l| l.starts_with("keep")), "{logged}");
    assert!(!old.exists());
    assert!(world.state.join("runs/old-live").exists());
}

#[test]
fn a_failed_deletion_is_reported_and_the_others_still_go() {
    use std::os::unix::fs::PermissionsExt;
    let world = world_with_ledger("autoprunefail");
    let stuck = seed_run(&world, "old-stuck", "failed", 40 * DAY);
    let fine = seed_run(&world, "old-fine", "failed", 31 * DAY);
    let logs = world.state.join("runs/.pruning-old-stuck/logs");
    let locked = stuck.join("logs");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).expect("lock");
    let swept = world.greenlift(&["resume", "--retire", "--all"]);
    if swept.status.code() == Some(0) {
        eprintln!("skipped: running as root, nothing is refused");
        return;
    }
    if logs.exists() {
        std::fs::set_permissions(&logs, std::fs::Permissions::from_mode(0o700)).expect("unlock");
    }
    assert!(!fine.exists(), "{}", text(&swept.stdout));
    assert!(world.state.join("runs-prune.stamp").exists());
    assert_eq!(swept.status.code(), Some(1), "{}", text(&swept.stderr));
    assert!(
        text(&swept.stderr).contains("deleting a run")
            && text(&swept.stderr).contains("old-stuck")
            && text(&swept.stderr).contains(".pruning-old-stuck")
            && text(&swept.stderr).contains("the next prune retries it once that error is fixed"),
        "{}",
        text(&swept.stderr)
    );
}

#[test]
fn a_manual_write_whose_delete_fails_says_the_next_prune_retries_it() {
    use std::os::unix::fs::PermissionsExt;
    let world = world_with_ledger("manualfail");
    let stuck = seed_run(&world, "old-stuck", "failed", 40 * DAY);
    let logs = world.state.join("runs/.pruning-old-stuck/logs");
    std::fs::set_permissions(stuck.join("logs"), std::fs::Permissions::from_mode(0o500))
        .expect("lock");
    let applied = world.greenlift(&["resume", "--prune-runs", "0", "--write"]);
    if applied.status.code() == Some(0) {
        eprintln!("skipped: running as root, nothing is refused");
        return;
    }
    if logs.exists() {
        std::fs::set_permissions(&logs, std::fs::Permissions::from_mode(0o700)).expect("unlock");
    }
    let stderr = text(&applied.stderr);
    assert!(
        stderr.contains(".pruning-old-stuck")
            && stderr.contains("(the next prune retries it once that error is fixed)")
            && !stderr.contains("left as"),
        "{stderr}"
    );
    assert!(!stderr.contains("finishes"), "{stderr}");
}

#[test]
fn a_manual_write_refuses_while_the_prune_lock_is_held() {
    let world = world_with_ledger("manuallock");
    let old = seed_run(&world, "old-one", "failed", 31 * DAY);
    let held = greenlift_core::procs::LockFile::try_acquire(&world.state.join("runs-prune.lock"))
        .expect("lock file")
        .expect("lock is free");
    let refused = world.greenlift(&["resume", "--prune-runs", "0", "--write"]);
    assert_ne!(refused.status.code(), Some(0), "{}", text(&refused.stdout));
    assert!(
        text(&refused.stderr).contains("another prune is running"),
        "{}",
        text(&refused.stderr)
    );
    assert!(old.exists(), "nothing is deleted while the lock is held");
    drop(held);
    let applied = world.greenlift(&["resume", "--prune-runs", "0", "--write"]);
    assert_eq!(applied.status.code(), Some(0), "{}", text(&applied.stderr));
    assert!(!old.exists());
}

#[test]
fn the_tally_groups_runs_kept_for_one_reason_without_a_path() {
    let world = world_with_ledger("tally");
    for id in ["old-a", "old-b"] {
        let dir = seed_run(&world, id, "failed", 31 * DAY);
        std::fs::create_dir_all(dir.join("worktree")).expect("a legacy checkout");
        backdate(&dir, 31 * DAY);
    }
    let preview = world.greenlift(&["resume", "--prune-runs", "0"]);
    let out = text(&preview.stdout);
    let tally = out
        .lines()
        .find(|l| l.starts_with("kept "))
        .unwrap_or_else(|| panic!("no tally: {out}"));
    assert_eq!(tally, "kept 2: 2 worktree");
}

#[test]
fn doctor_warns_when_the_ledger_cannot_be_opened() {
    let world = world_with_ledger("doctorledger");
    for leftover in ["ledger.sqlite-wal", "ledger.sqlite-shm"] {
        std::fs::remove_file(world.state.join(leftover)).ok(); // absent when checkpointed
    }
    std::fs::write(
        world.state.join("ledger.sqlite"),
        "not a database ".repeat(40),
    )
    .expect("corrupt");
    let doctor = world.greenlift(&["doctor", "--json"]);
    let report: serde_json::Value =
        serde_json::from_str(text(&doctor.stdout).trim()).expect("doctor --json is a document");
    let purge = report["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|f| f["component"] == "purge")
        .expect("a purge finding");
    assert_ne!(purge["level"], "ok", "{purge}");
    assert!(
        purge["detail"]
            .as_str()
            .is_some_and(|d| d.contains("opening the ledger")),
        "{purge}"
    );
}

#[test]
fn doctor_warns_of_old_runs_when_the_stamp_is_missing() {
    let world = world_with_ledger("doctorstamp");
    seed_run(&world, "old-one", "failed", 31 * DAY);
    let doctor = world.greenlift(&["doctor", "--json"]);
    let report: serde_json::Value =
        serde_json::from_str(text(&doctor.stdout).trim()).expect("doctor --json is a document");
    let purge = report["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|f| f["component"] == "purge")
        .expect("a purge finding");
    assert_eq!(purge["level"], "warn", "{purge}");
    let detail = purge["detail"].as_str().expect("detail");
    assert!(detail.contains("runs-prune.stamp"), "{detail}");
    assert!(
        detail.contains("greenlift resume --prune-runs --write"),
        "{detail}"
    );
}

// A verify of a run whose directory the prune removed says the patch is
// missing, not that it changed.
#[test]
fn verifying_a_pruned_source_run_blocks_candidate_missing() {
    let world = World::new("prunedsource");
    let hash = world.write_policy(3);
    world.write_machine(&hash, "");
    let policy_extra = r#"
[[risk]]
paths = ["src/**"]
minimum_tier = "escalation"
"#;
    let mut policy = std::fs::read_to_string(world.repo.join("greenlift.toml")).expect("read");
    policy.push_str(policy_extra);
    std::fs::write(world.repo.join("greenlift.toml"), &policy).expect("write");
    git(&world.repo, &["commit", "-q", "-am", "risk"]);
    let hash = RepoPolicy::from_toml_str(&policy)
        .expect("policy")
        .authority_hash();
    world.write_machine(&hash, "");
    let task = world.write_task("task.json", "off");
    let run = world.greenlift(&["run", "--task", task.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(0), "{}", text(&run.stderr));
    let source = World::run_id_of(&text(&run.stdout));

    let pruned = world.greenlift(&["resume", "--prune-runs", "0", "--write"]);
    assert_eq!(pruned.status.code(), Some(0), "{}", text(&pruned.stderr));
    assert!(
        !world.run_dir(&source).exists(),
        "{}\n{}",
        text(&pruned.stdout),
        text(&pruned.stderr)
    );

    let verify = world.root.join("verify-task.json");
    std::fs::write(
        &verify,
        serde_json::json!({
            "schema_version": 1,
            "kind": "verify",
            "objective": "Verify the pruned candidate",
            "base_ref": "HEAD",
            "candidate": { "run": source },
            "write_scope": ["src/**"],
            "acceptance": ["src/main.rs no longer exists"],
            "verification_profile": "default",
            "review": "off",
        })
        .to_string(),
    )
    .expect("verify task");
    let blocked = world.greenlift(&["run", "--task", verify.to_str().unwrap()]);
    let shown = format!("{}\n{}", text(&blocked.stdout), text(&blocked.stderr));
    assert_ne!(blocked.status.code(), Some(0), "{shown}");
    assert!(shown.contains("candidate_missing"), "{shown}");
    assert!(!shown.contains("candidate_digest_mismatch"), "{shown}");
    world.stop_coordinator();
}
