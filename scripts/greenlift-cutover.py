#!/usr/bin/python3
"""The one-shot job that switches this Mac from relais to greenlift.

`arm` is the person's command: it says what will happen, asks, stages the
release under `~/.local/state/greenlift-cutover/` and loads a launchd agent.
`run` is what that agent starts, and `cancel` stops it before it has changed
anything. The phases, and what a failure does, are
fleet-orchestrator's mild-goat Resolution ("The one-shot job"). The record of
each phase is `receipt.json` there, written before the phase acts. A job that
launchd starts again goes on while nothing has changed, and reverts otherwise.

It runs under macOS's /usr/bin/python3 (3.9). Exit 0 done, 1 not switched,
2 usage, 3 refused, or the revert failed and the stop is kept.

This script never opens `machine.toml` and grants no trust.
"""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
import plistlib
import pwd
import re
import shlex
import shutil
import signal
import sqlite3
import subprocess
import sys
import tarfile
import time
import traceback
from pathlib import Path

LABEL = "greenlift.cutover"
PYTHON = "/usr/bin/python3"
# What would point the job, or its tools, somewhere else than the defaults.
OVERRIDES = ("RELAIS_CONFIG_DIR", "RELAIS_STATE_DIR", "GREENLIFT_CONFIG_DIR",
             "GREENLIFT_STATE_DIR", "CLAUDE_CONFIG_DIR", "GIT_CONFIG_GLOBAL",
             "XDG_CONFIG_HOME")
DEFAULT_VERSION = "0.129.0"
RELEASE_REPO = "greenharness/greenlift"
REASON = "greenlift cutover"
DRAIN_WALL_SECS = 12 * 3600
POLL_SECS = 60
STEP_TIMEOUT_SECS = 900
# How long a SIGKILLed process has to be gone, and its lock free.
KILLED_WAIT_SECS = 30
# The install starts only once the job has recorded its session and says go: a
# job that dies first leaves EOF, and nothing installs.
INSTALL_GATE = 'read -r go || exit 1; exec "$@" </dev/null'
REVERT_WINDOW_SECS = 12 * 3600
TICK_TIMEOUT_SECS = 600
# What a directory left of a removed worktree may hold and still be moved aside.
LEFTOVER_ENTRIES = {".vite", "node_modules", "target", "dist", ".DS_Store"}
# Refusals of `migrate` that go away when the fleet drains.
WORK = ("run(s) are not over", "hold a ticket claim", "another greenlift migrate holds")
TRANSIENT = WORK + ("a process answers on",)
# Refusals that hide whether anything is still at work.
BLIND = re.compile(r"^(the ledger|the claims under) .* cannot be read")
# The phases that leave nothing to undo.
UNTOUCHED = ("stop", "drain", "freeze")
# What a logout or a reboot sends to the commands the job is running.
LOGOUT_SIGNALS = (signal.SIGTERM, signal.SIGHUP, signal.SIGINT, signal.SIGKILL)


class Failed(Exception):
    """A phase could not be done; the message says why."""


class Signalled(Failed):
    """A command died of one of `LOGOUT_SIGNALS`."""

    def __init__(self, argv, signum):
        command = " ".join(str(a) for a in argv)
        super().__init__(f"`{command}` was killed by {signal.Signals(signum).name}")


class Cancelled(Exception):
    """The person ran `cancel` before the job changed anything."""


class Interrupted(Exception):
    """A signal asked the job to stop; the next login picks it up."""


class DrainTimeout(Exception):
    def __init__(self, holders):
        super().__init__("the drain wall passed")
        self.holders = holders




def refusals(stderr):
    """The causes of a refused `migrate`, one per `refused:` line."""
    mark = "greenlift migrate: refused: "
    return [line[len(mark):] for line in stderr.splitlines() if line.startswith(mark)]


def drain_holders(causes):
    """The refusals that name work still going on; the socket is the
    coordinator, which the job stops itself after the drain."""
    return [c for c in causes if any(mark in c for mark in WORK)]


def only_transient(causes):
    return bool(causes) and all(any(mark in c for mark in TRANSIENT) for c in causes)


def slot_holders(frame):
    """What `slots --once` does not show as idle. Only `0 of N running` is:
    "not counted", "over the cap", an unreadable map and a missing row hold."""
    found = []
    for row in ("ticket sessions", "event runs"):
        lines = [line.strip() for line in frame.splitlines()
                 if line.strip().startswith(row + ":")]
        if not lines:
            found.append(f"`slots` shows no {row} line")
        found += [line for line in lines
                  if not re.fullmatch(row + r": 0 of \d+ running", line)]
    return found


def is_our_stop(text):
    try:
        return json.loads(text).get("reason") == REASON
    except (ValueError, AttributeError):
        return False


def parse_version(text):
    """`relais 0.125.0+fabric.1` -> `0.125.0+fabric.1`."""
    words = text.split()
    return words[1] if len(words) > 1 else ""


def doctor_findings(stdout):
    try:
        report = json.loads(stdout)
        findings = report.get("findings", report.get("checks"))
    except (ValueError, AttributeError):
        findings = None
    if not isinstance(findings, list) or not all(isinstance(f, dict) for f in findings):
        raise Failed("doctor --json printed no report")
    return findings


def enabled_plugins(stdout):
    """`claude plugin list --json`, as {id: version} of the enabled ones."""
    try:
        entries = json.loads(stdout)
    except ValueError:
        entries = None
    if not isinstance(entries, list) or not all(isinstance(e, dict) for e in entries):
        raise Failed("`claude plugin list --json` printed no list")
    return {e.get("id"): e.get("version") for e in entries if e.get("enabled")}


def finding_text(findings, component):
    return "\n".join(f.get("detail", "") for f in findings if f.get("component") == component)


def grant_count(findings):
    match = re.search(r"(\d+) repository grant", finding_text(findings, "machine.toml"))
    return int(match.group(1)) if match else None


def schema_version(findings):
    match = re.search(r"schema v(\d+)", finding_text(findings, "ledger"))
    return int(match.group(1)) if match else None


def render_plist(python, script, home, path, extra_env):
    env = {"HOME": str(home), "PATH": path, "LANG": "en_US.UTF-8", **extra_env}
    log = str(Path(script).parent / "job.log")
    return plistlib.dumps({
        "Label": LABEL,
        "ProgramArguments": [str(python), "-I", str(script), "run"],
        "EnvironmentVariables": env,
        "RunAtLoad": True,
        # The thawed tick loop and its sessions must outlive the job.
        "AbandonProcessGroup": True,
        # A `migrate` or an install running when launchd stops the job finishes.
        "ExitTimeOut": STEP_TIMEOUT_SECS,
        "StandardOutPath": log,
        "StandardErrorPath": log,
    })




def now_stamp():
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def say(line):
    """One line of progress, on stderr: stdout is for what was asked."""
    try:
        print(line, file=sys.stderr, flush=True)
    except OSError:  # a reader that went away must not stop a revert
        pass


def in_session(pid, session):
    try:
        return os.getsid(pid) == session
    except (ProcessLookupError, PermissionError):  # ended, or another user's now
        return False


def kill_each(pids):
    for pid in pids:
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:  # it ended since the listing
            pass


def private_file(path):
    """`path`, emptied, open for writing and readable by this user alone."""
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    os.fchmod(descriptor, 0o600)
    return open(descriptor, "wb")


def write_atomic(path, content, mode=0o600):
    temporary = path.with_name(path.name + ".tmp")
    with open(temporary, "wb") as handle:
        handle.write(content)
        handle.flush()
        os.fsync(handle.fileno())
    os.chmod(temporary, mode)
    os.replace(temporary, path)


def free_name(path):
    candidate, suffix = path, 1
    while candidate.exists() or candidate.is_symlink():
        suffix += 1
        candidate = path.with_name(f"{path.name}-{suffix}")
    return candidate


class Mac:
    """The paths of one home, and the commands the phases run in it."""

    def __init__(self, home, bin_dir):
        self.home = Path(home)
        self.bin = Path(bin_dir)
        state = self.home / ".local" / "state"
        self.old_state = state / "relais"
        self.new_state = state / "greenlift"
        self.old_config = self.home / ".config" / "relais"
        self.journal = state / "greenlift-migrate.json"
        self.dir = state / "greenlift-cutover"
        self.staged = self.dir / "staged"
        self.new_bin = self.staged / "greenlift"
        self.saved_bin = self.staged / "relais.old"
        self.saved_greenlift = self.staged / "greenlift.old"
        self.saved_settings = self.staged / "settings.json.before"
        self.aside = self.dir / "aside"
        self.receipt = self.dir / "receipt.json"
        # Held by the install, and by all it starts, for as long as it runs.
        self.install_lock = self.dir / "install.lock"
        self.claude = self.home / ".claude"
        self.plist = self.home / "Library" / "LaunchAgents" / f"{LABEL}.plist"

    def state(self):
        """Where the orchestrator's files are now."""
        real = self.old_state.is_dir() and not self.old_state.is_symlink()
        return self.old_state if real else self.new_state

    def migrated(self):
        return self.old_state.is_symlink()

    def stop_file(self):
        return self.state() / "orchestrator" / "stop.json"

    def attempt(self, argv, timeout=STEP_TIMEOUT_SECS, env=None, cwd=None):
        """Run a command whose exit status the caller reads."""
        try:
            done = subprocess.run(
                [str(a) for a in argv], cwd=cwd or self.home, stdin=subprocess.DEVNULL,
                capture_output=True, text=True, timeout=timeout,
                env={**os.environ, **(env or {})},
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            raise Failed(f"{argv[0]} did not run: {error}")
        return done

    @staticmethod
    def check_signal(argv, done):
        if -done.returncode in LOGOUT_SIGNALS:
            raise Signalled(argv, -done.returncode)

    def run(self, argv, **options):
        """Run a command that must exit 0."""
        done = self.attempt(argv, **options)
        self.check_signal(argv, done)
        if done.returncode != 0:
            tail = (done.stderr or done.stdout).strip()[-600:]
            raise Failed(f"`{' '.join(str(a) for a in argv)}` exited {done.returncode}: {tail}")
        return done

    def install(self, argv, record_session):
        """Run `argv` in a session of its own, holding install.lock, and give its
        session to `record_session` before it starts. Its output goes to files:
        it may outlive this job, and a pipe with no reader would break it."""
        errors = self.dir / "install.err"
        with open(self.install_lock, "ab") as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                raise Failed(f"another install holds {self.install_lock}")
            with private_file(self.dir / "install.out") as out, private_file(errors) as err:
                gate = subprocess.Popen(
                    ["/bin/sh", "-c", INSTALL_GATE, "sh", *(str(a) for a in argv)],
                    cwd=self.staged, stdin=subprocess.PIPE, stdout=out, stderr=err,
                    bufsize=0, start_new_session=True, pass_fds=(lock.fileno(),))
        # The lock is the gate's alone from here: this descriptor is closed.
        try:
            record_session(gate.pid)
            gate.stdin.write(b"go\n")
            gate.stdin.close()
            try:
                code = gate.wait(timeout=STEP_TIMEOUT_SECS)
            except subprocess.TimeoutExpired:
                self.end_session(gate.pid)
                raise Failed(f"the install did not end within {STEP_TIMEOUT_SECS}s; "
                             "its session was ended")
            if code not in (0, 13):
                self.end_session(gate.pid)
        finally:
            # However this ends, the gate is gone before anything reverts.
            gate.stdin.close()
            try:
                gate.wait(timeout=KILLED_WAIT_SECS)
            except subprocess.TimeoutExpired:
                self.end_session(gate.pid)
                gate.wait(timeout=KILLED_WAIT_SECS)
        return subprocess.CompletedProcess(argv, code, "", errors.read_text(errors="replace"))

    def install_running(self):
        """Whether an install, or anything it started, still holds its lock."""
        try:
            handle = open(self.install_lock, "rb")
        except FileNotFoundError:  # no install was ever started
            return False
        with handle:
            try:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return True
        return False

    def end_session(self, session):
        """SIGKILL every process of `session`, those it forks meanwhile too."""
        deadline = time.monotonic() + KILLED_WAIT_SECS
        while True:
            members = [pid for pid, _, state, _ in self.processes()
                       if pid != os.getpid() and not state.startswith("Z")
                       and in_session(pid, session)]
            if not members:
                return
            if time.monotonic() >= deadline:
                raise Failed(f"processes of session {session} survived SIGKILL: {members}")
            kill_each(members)
            time.sleep(0.05)

    def open_by(self, *what):
        """The other processes `lsof` shows with `what` open."""
        lsof = shutil.which("lsof") or "/usr/sbin/lsof"
        done = self.attempt([lsof, "-t", *what])
        # lsof exits 1 both for "nothing open" and for an error: an error says so.
        errors = [line for line in done.stderr.splitlines()
                  if line.strip() and "WARNING" not in line
                  and "Output information may be incomplete" not in line]
        if done.returncode not in (0, 1) or (errors and not done.stdout.strip()):
            raise Failed(f"lsof: {done.stderr.strip()[-600:]}")
        return sorted({int(p) for p in done.stdout.split()} - {os.getpid()})

    def old(self):
        """The binary that reads relais's state: the installed one."""
        return self.bin / "relais"

    def doctor(self, binary, env=None):
        argv = [binary, "doctor", "--json"]
        done = self.attempt(argv, env=env)
        self.check_signal(argv, done)  # before its output, which may be cut short
        return doctor_findings(done.stdout)

    def version(self, binary):
        return parse_version(self.run([binary, "--version"]).stdout)

    def run_count(self):
        ledger = self.state() / "ledger.sqlite"
        if not ledger.is_file():
            return 0
        # `rw`, not `ro`: a WAL ledger with no -shm cannot be opened read-only.
        with contextlib.closing(sqlite3.connect(f"{ledger.as_uri()}?mode=rw", uri=True)) as db:
            return db.execute("select count(*) from runs").fetchone()[0]

    def processes(self):
        """(pid, ppid, state, command) of every process of this user."""
        out = self.run(["ps", "-x", "-ww", "-o", "pid=,ppid=,state=,command="]).stdout
        rows = []
        for line in out.splitlines():
            parts = line.split(None, 3)
            if len(parts) == 4:
                rows.append((int(parts[0]), int(parts[1]), parts[2], parts[3]))
        return rows

    def loop_pids(self):
        """This home's tick loop: the supervisor and its child."""
        scripts = {str(self.home / ".local" / "bin" / name)
                   for name in ("relais-tick-loop", "greenlift-tick-loop")}
        return [pid for pid, _, _, command in self.processes()
                if pid != os.getpid() and scripts & set(command.split())]

    def detached_passes(self):
        found = []
        orchestrator = self.state() / "orchestrator"
        for name in ("stranded", "sweep"):
            try:
                pid = int((orchestrator / f"{name}.pid").read_text().split()[0])
            except FileNotFoundError:  # no pass was ever started
                continue
            except (OSError, ValueError, IndexError) as error:
                found.append(f"{name}.pid cannot be read ({error})")
                continue
            try:
                os.kill(pid, 0)
            except (ProcessLookupError, PermissionError):  # ended; the pid may be another user's now
                continue
            command = [text for row_pid, _, state, text in self.processes()
                       if row_pid == pid and not state.startswith("Z")]
            if command and name in command[0]:
                found.append(f"{name} pass (pid {pid})")
        lock = orchestrator / "reap.lock"
        if lock.exists():
            with open(lock, "rb") as handle:
                try:
                    fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    fcntl.flock(handle, fcntl.LOCK_UN)
                except BlockingIOError:
                    found.append("reap pass")
        return found

    def dry_run(self):
        argv = [self.new_bin, "migrate", "--dry-run"]
        done = self.attempt(argv)
        self.check_signal(argv, done)
        causes = refusals(done.stderr)
        # Fail closed: an answer this cannot read never counts as drained.
        if done.returncode not in (0, 3) or (done.returncode == 3 and not causes):
            raise Failed(f"`migrate --dry-run` exited {done.returncode}: {done.stderr.strip()[-600:]}")
        blind = [c for c in causes if BLIND.match(c)]
        if blind:
            raise Failed("; ".join(blind))
        return done.returncode, causes


class Job:
    def __init__(self, mac):
        self.mac = mac
        self.config = json.loads((mac.dir / "job.json").read_text())
        try:
            self.record = json.loads(mac.receipt.read_text())
        except FileNotFoundError:
            self.record = {"version": self.config["version"], "phase": "stop",
                           "outcome": None, "log": []}
        self.poll = float(os.environ.get("GREENLIFT_CUTOVER_POLL_SECS", POLL_SECS))
        self.fault = os.environ.get("GREENLIFT_CUTOVER_FAULT", "")
        self.stopping = False
        self.thaw_owed = False

    def save(self):
        self.record["updated_at"] = now_stamp()
        write_atomic(self.mac.receipt, (json.dumps(self.record, indent=2) + "\n").encode())

    def note(self, detail):
        say(f"{now_stamp()} {self.record['phase']}: {detail}")
        self.record["log"].append({"phase": self.record["phase"], "at": now_stamp(),
                                   "detail": detail})
        self.save()

    def checkpoint(self):
        """Where a signal is acted on: never in the middle of a command."""
        if self.stopping:
            raise Interrupted()

    def enter(self, phase):
        self.checkpoint()
        self.record["phase"] = phase
        self.note("started")

    def injected(self, point):
        """A scratch run's failure, after the step acted."""
        if self.fault == point:
            raise Failed(f"injected failure after {point}")


    def stop(self):
        self.enter("stop")
        stop = self.mac.stop_file()
        if stop.exists():
            self.record["own_stop"] = is_our_stop(stop.read_text())
            self.note("a stop is already in force")
            return
        # Recorded before the command: a reboot between the two keeps it ours.
        self.record["own_stop"] = True
        self.save()
        self.mac.run([self.mac.old(), "orchestrator", "stop", "--reason", REASON])
        self.note("orchestrator stopped")

    def heed_cancel(self):
        if (self.mac.dir / "cancel").exists():
            raise Cancelled()

    def lift(self, binary):
        stop = self.mac.stop_file()
        if not (self.record.get("own_stop") and stop.exists() and is_our_stop(stop.read_text())):
            self.note("the stop in force is not the job's: left alone")
            return
        self.mac.run([binary, "orchestrator", "start"])
        self.note("orchestrator started")

    def holders(self):
        _, causes = self.mac.dry_run()
        held = drain_holders(causes)
        held += slot_holders(self.mac.run([self.mac.old(), "slots", "--once"]).stdout)
        return held + self.mac.detached_passes()

    def drain(self):
        self.enter("drain")
        deadline = self.record["drain_deadline"]
        last = None
        while True:
            self.checkpoint()
            self.heed_cancel()
            if self.thaw_owed:
                self.guarded_thaw()
            held = self.holders()
            if not held:
                self.note("drained")
                return
            if held != last:
                self.record["holders"] = held
                self.note(f"waiting on {len(held)}: {'; '.join(held)}"[:900])
                last = held
            if time.time() >= deadline:
                raise DrainTimeout(held)
            self.pause(self.poll)

    def check_wall(self, holders):
        """`drain` judges the wall only while something holds it: a refusal it
        does not count, such as a socket, must not loop past the wall."""
        if time.time() >= self.record["drain_deadline"]:
            raise DrainTimeout(holders)

    def signal_loop(self, signum):
        pids = self.mac.loop_pids()
        for pid in pids:
            try:
                os.kill(pid, signum)
            except ProcessLookupError:  # it ended since the listing
                pass
        return pids

    def freeze(self, binary):
        """Stop the tick loop, let its running tick end, stop the coordinator."""
        self.quiesce(binary, self.refuse_overdue)

    def freeze_for_revert(self, binary):
        """As `freeze`, with the stop in force: a hung tick is ended."""
        self.quiesce(binary, self.end_ticks)

    def refuse_overdue(self, _ticks):
        raise Failed("the running tick did not end")

    def end_ticks(self, ticks):
        for pid in ticks:
            self.end_group(pid)
        self.note(f"ended the hung tick {ticks}")

    def quiesce(self, binary, on_overdue):
        self.watch_over()
        pids = set(self.signal_loop(signal.SIGSTOP))
        deadline = time.time() + float(
            os.environ.get("GREENLIFT_CUTOVER_TICK_SECS", TICK_TIMEOUT_SECS))
        while True:
            ticks = [pid for pid, ppid, state, _ in self.mac.processes()
                     if ppid in pids and pid not in pids and not state.startswith("Z")]
            if not ticks:
                break
            self.checkpoint()
            if time.time() >= deadline:
                on_overdue(ticks)
                break
            time.sleep(min(self.poll, 2))
        socket = self.mac.state() / ("relais.sock" if not self.mac.migrated() else "greenlift.sock")
        if socket.exists():
            self.mac.attempt([binary, "coordinator", "stop"])
        self.note(f"tick loop frozen ({len(pids)} process(es)), coordinator stopped")

    @staticmethod
    def end_group(pid):
        try:
            if os.getpgid(pid) == pid:  # the tick leads its own group
                os.killpg(pid, signal.SIGKILL)
            else:
                os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:  # it ended on its own
            pass

    def watch_over(self):
        """A child that thaws the loop when this process is gone, however it
        went: it reads a pipe only this process holds the other end of."""
        if getattr(self, "watchdog", None):
            return
        read_end, write_end = os.pipe()
        if os.fork() == 0:
            try:
                os.setsid()
                os.close(write_end)
                os.read(read_end, 1)
                self.signal_loop(signal.SIGCONT)
            finally:
                os._exit(0)
        os.close(read_end)
        self.watchdog = write_end

    def thaw(self):
        self.signal_loop(signal.SIGCONT)
        self.thaw_owed = False

    def guarded_thaw(self):
        """A thaw that cannot end the job. Once `freeze` has started the
        watchdog, that one thaws on exit too."""
        try:
            self.thaw()
        except Failed as failure:
            self.thaw_owed = True
            self.note(f"the thaw failed: {failure}")

    def pause(self, seconds):
        """Sleep, acting on a signal within a second: `time.sleep` resumes
        after a handler returns."""
        deadline = time.monotonic() + seconds
        while True:
            self.checkpoint()
            left = deadline - time.monotonic()
            if left <= 0:
                return
            time.sleep(min(left, 1))

    def move_aside(self, path, name):
        self.mac.aside.mkdir(parents=True, exist_ok=True)
        target = free_name(self.mac.aside / name)
        self.record.setdefault("moved", []).append([str(path), str(target)])
        self.save()
        shutil.move(str(path), str(target))
        self.note(f"moved {path} to {target}")

    def holders_of(self, directory):
        if not directory.is_dir():
            return []
        return self.mac.open_by("+D", directory)

    def clear(self):
        """What would make `migrate` refuse, and a drain would not fix."""
        self.enter("clear")
        mac = self.mac
        if not mac.migrated() and not mac.journal.exists() and mac.new_state.is_dir():
            pids = self.holders_of(mac.new_state)
            if pids:
                raise Failed(f"processes still hold files under {mac.new_state}: {pids}")
            target = free_name(mac.new_state.with_name("greenlift.rolled-back"))
            self.record.setdefault("moved", []).append([str(mac.new_state), str(target)])
            self.save()
            os.rename(mac.new_state, target)
            self.note(f"moved the rolled-back state to {target}")
        _, causes = mac.dry_run()
        for cause in causes:
            leftover = re.match(r"(.+?) cannot be read as a checkout \(", cause)
            marker = re.match(r"an in-place run's marker is left at (.+?\.json) — ", cause)
            if leftover:
                path = Path(leftover.group(1))
                if ("-wt-" in path.name and path.is_dir() and not (path / ".git").exists()
                        and set(os.listdir(path)) <= LEFTOVER_ENTRIES):
                    self.move_aside(path, path.name)
            elif marker:
                self.clear_marker(Path(marker.group(1)))
        self.injected("clear")

    def clear_marker(self, marker):
        git_dir = marker.parent.parent
        if git_dir.parent.name == "worktrees":
            tree = Path((git_dir / "gitdir").read_text().strip()).parent
        else:
            tree = git_dir.parent
        status = self.mac.run(["git", "-C", tree, "status", "--porcelain"])
        if status.stdout.strip():
            raise Failed(f"an in-place marker is left and its tree {tree} is dirty: {marker}")
        self.move_aside(marker, f"{git_dir.name}-{marker.name}")

    def migrate(self):
        """True when migrated; False when a drain is owed first."""
        self.enter("migrate")
        code, causes = self.mac.dry_run()
        if code == 3:
            if only_transient(causes):
                self.note(f"refused, draining again: {'; '.join(causes)}"[:900])
                return False
            raise Failed(f"`migrate --dry-run` refused: {'; '.join(causes)}")
        done = self.mac.attempt([self.mac.new_bin, "migrate"])
        if done.returncode == 3 and only_transient(refusals(done.stderr)):
            return False
        if done.returncode != 0:
            raise Failed(f"`migrate` exited {done.returncode}: {done.stderr.strip()[-600:]}")
        self.note("migrated")
        self.injected("migrate")
        return True

    def place(self, source, target):
        """Rename a copy of `source` over `target`."""
        copy = target.with_name(f".{target.name}.cutover")
        shutil.copyfile(source, copy)
        os.chmod(copy, 0o755)
        os.replace(copy, target)

    def settings_digest(self):
        try:
            return hashlib.sha256((self.mac.claude / "settings.json").read_bytes()).hexdigest()
        except FileNotFoundError:
            return None

    def plugins(self):
        return enabled_plugins(self.mac.run(["claude", "plugin", "list", "--json"]).stdout)

    def swap(self):
        self.enter("swap")
        mac = self.mac
        settings = mac.claude / "settings.json"
        if settings.exists():
            shutil.copyfile(settings, mac.saved_settings)
        self.record["link"] = os.readlink(mac.old()) if mac.old().is_symlink() else None
        self.record.setdefault("had_plugin", "relais@relais-local" in self.plugins())
        self.record["swapped"] = True
        self.save()
        for name in ("relais", "greenlift"):
            self.place(mac.new_bin, mac.bin / name)
        self.note(f"binaries in {mac.bin}")
        # A job killed inside the install leaves this mark with no hash after it.
        self.record["settings_write"] = "started"
        self.note(f"installing: a signal waits for it, up to {STEP_TIMEOUT_SECS}s")
        done = mac.install([mac.bin / "greenlift", "install", "--claude", "--hooks", "--user",
                            "--write"], self.record_install_session)
        self.record["settings_after"] = self.settings_digest()
        self.save()
        if done.returncode not in (0, 13):
            raise Failed(f"install exited {done.returncode}: {done.stderr.strip()[-600:]}")
        # 13 also answers a failed plugin step, which would leave no workers.
        installed = self.plugins()
        if "relais@relais-local" in installed:
            raise Failed("the relais plugin is still enabled beside greenlift's")
        found = installed.get("greenlift@greenlift-local")
        if found != self.record["version"]:
            raise Failed(f"the greenlift plugin reads {found}, not {self.record['version']}: "
                         f"{done.stderr.strip()[-600:]}")
        self.note(f"plugin installed (install exit {done.returncode})")
        self.injected("swap")

    def record_install_session(self, session):
        self.record["install_session"] = session
        self.save()

    def heartbeat(self):
        try:
            return (self.mac.new_state / "watch" / "last-tick").stat().st_mtime
        except FileNotFoundError:
            return 0.0

    def verify(self):
        self.enter("verify")
        mac, before = self.mac, self.record["before"]
        for name in ("relais", "greenlift"):
            if mac.version(mac.bin / name) != self.record["version"]:
                raise Failed(f"{name} --version is not {self.record['version']}")
        findings = mac.doctor(mac.bin / "greenlift")
        directories = finding_text(findings, "directories")
        for wanted in (mac.new_state, mac.old_config.with_name("greenlift")):
            if str(wanted) not in directories:
                raise Failed(f"doctor does not name {wanted}")
        if grant_count(findings) != before["grants"]:
            raise Failed(f"doctor names {grant_count(findings)} repository grants, "
                         f"not {before['grants']}")
        if mac.run_count() < before["runs"]:
            raise Failed(f"the ledger holds {mac.run_count()} runs, not {before['runs']}")
        hooks = [f for f in findings if f.get("component") == "hook-live"]
        if not hooks or any(f.get("level") != "ok" for f in hooks):
            raise Failed(f"doctor hook-live is not ok: {finding_text(findings, 'hook-live')}")
        # A failing pass touches the heartbeat too: one must also exit 0.
        mac.run([mac.bin / "greenlift", "programme", "tick", "--quiet"],
                timeout=TICK_TIMEOUT_SECS)
        since = time.time()
        first = None
        looping = self.signal_loop(signal.SIGCONT)
        deadline = time.time() + float(
            os.environ.get("GREENLIFT_CUTOVER_TICK_SECS", TICK_TIMEOUT_SECS))
        # The tick touches the heartbeat when a pass starts and when it ends.
        while looping:
            beat = self.heartbeat()
            if beat >= since and first is None:
                first = beat
            elif first is not None and beat > first:
                break
            if time.time() >= deadline:
                raise Failed("the thawed tick loop finished no pass")
            time.sleep(min(self.poll, 0.2))
        self.note("verified")
        self.injected("verify")

    def start(self):
        self.enter("start")
        self.injected("start")
        self.lift(self.mac.bin / "greenlift")


    def await_revertible(self):
        """`migrate --revert` refuses while a claim or a run is live: wait for
        it, with the loop thawed so that it frees dead claims."""
        mac = self.mac
        deadline = time.time() + REVERT_WINDOW_SECS
        while True:
            done = mac.attempt([mac.new_bin, "migrate", "--revert", "--dry-run"])
            if done.returncode == 0:
                return
            causes = refusals(done.stderr)
            if done.returncode != 3 or not only_transient(causes) or time.time() >= deadline:
                raise Failed(f"`migrate --revert` cannot run: {done.stderr.strip()[-600:]}")
            self.note(f"the revert waits: {'; '.join(causes)}"[:900])
            self.checkpoint()
            self.thaw()
            time.sleep(self.poll)
            self.freeze_for_revert(mac.new_bin)

    def await_install(self):
        """A job killed inside the install leaves it running: wait while its lock
        is held, and end what holds it once a step's time has passed."""
        mac = self.mac
        if not mac.install_running():
            return
        self.note(f"the revert waits for the install: {mac.install_lock} is held")
        deadline = time.monotonic() + STEP_TIMEOUT_SECS
        killed = False
        while mac.install_running():
            self.checkpoint()
            if time.monotonic() >= deadline:
                if killed:
                    raise Failed(f"{mac.install_lock} is still held after SIGKILL")
                self.end_install()
                killed = True
                deadline = time.monotonic() + KILLED_WAIT_SECS
            time.sleep(min(self.poll, 2))
        self.note("the install has ended")

    def end_install(self):
        """SIGKILL what holds the lock. The recorded session's number may have
        been reused, so it is ended only when a holder is in it."""
        holders = self.mac.open_by(self.mac.install_lock)
        session = self.record.get("install_session")
        ours = session is not None and any(in_session(pid, session) for pid in holders)
        self.note(f"the install did not end in time: SIGKILL of {holders}"
                  + (f" and of session {session}" if ours else ""))
        kill_each(holders)
        if ours:
            self.mac.end_session(session)

    def old_binary_back(self):
        mac, link = self.mac, self.record.get("link")
        if link:
            temporary = mac.bin / ".relais.cutover"
            temporary.unlink(missing_ok=True)
            os.symlink(link, temporary)
            os.replace(temporary, mac.old())
        else:
            self.place(mac.saved_bin, mac.old())
        if self.config["had_greenlift"]:
            self.place(mac.saved_greenlift, mac.bin / "greenlift")
        else:
            (mac.bin / "greenlift").unlink(missing_ok=True)
        self.note("old binary back")

    def revert(self):
        self.enter("revert")
        mac = self.mac
        # An install that returned can leave a `claude` step behind, so this does
        # not ask whether the install was seen to end.
        if self.record.get("settings_write") == "started":
            self.await_install()
        self.freeze_for_revert(mac.new_bin if mac.migrated() else mac.old())
        settings = mac.claude / "settings.json"
        saved_settings = mac.saved_settings
        swapped = self.record.get("swapped")
        # Restored only when nothing but the install wrote it since the swap.
        # Judged once: the revert's own plugin commands write it too.
        if "restore_settings" not in self.record:
            current = self.settings_digest()
            restore = bool(swapped and saved_settings.exists())
            if restore and self.record.get("settings_write") == "started" \
                    and "settings_after" not in self.record:
                # Killed inside the install: restore, and keep what is replaced.
                if settings.exists():
                    shutil.copyfile(settings, mac.staged / "settings.json.replaced")
            elif restore:
                before = hashlib.sha256(saved_settings.read_bytes()).hexdigest()
                restore = current in (self.record.get("settings_after"), before)
            self.record["restore_settings"] = restore
            self.save()
        if mac.journal.exists():
            self.await_revertible()
        # Before the state moves back: under the new binary a hook call would
        # write a fresh greenlift state.
        if swapped:
            self.old_binary_back()
        if mac.journal.exists():
            mac.run([mac.new_bin, "migrate", "--revert"])
            # A skipped checkout exits 0 and stays in the journal.
            if mac.journal.exists():
                raise Failed(f"`migrate --revert` left steps in {mac.journal}")
            self.note("migrate reverted")
        if swapped:
            # `claude`, not greenlift, which would write its state again.
            mac.attempt(["claude", "plugin", "uninstall", "greenlift@greenlift-local"])
            mac.attempt(["claude", "plugin", "marketplace", "remove", "greenlift-local"])
            for agent in (mac.claude / "agents").glob("greenlift-*.md"):
                agent.unlink()
            done = mac.attempt([mac.old(), "install", "--claude", "--user", "--write"],
                               cwd=mac.staged)
            if done.returncode not in (0, 13):
                raise Failed(f"the old plugin's install exited {done.returncode}: "
                             f"{done.stderr.strip()[-600:]}")
            installed = self.plugins()
            if "greenlift@greenlift-local" in installed:
                raise Failed("greenlift's plugin is still enabled")
            if self.record.get("had_plugin") and "relais@relais-local" not in installed:
                raise Failed("the relais plugin is not back: "
                             f"{done.stderr.strip()[-600:]}")
            if self.record["restore_settings"]:
                real = settings.resolve()
                mode = real.stat().st_mode & 0o777 if real.exists() else 0o600
                write_atomic(real, saved_settings.read_bytes(), mode)
                self.note("settings.json and the old plugin back")
            else:
                self.note("old plugin back; settings.json changed since the swap, not restored "
                          f"(the copy from before is {saved_settings})")
        if swapped and not self.config["had_greenlift"] and settings.exists() \
                and str(mac.bin / "greenlift") in settings.read_text():
            raise Failed(f"{settings} still names {mac.bin / 'greenlift'}")
        self.restore_moved()
        if self.record.get("not_put_back"):  # the old fleet must not start without it
            raise Failed(f"could not put back: {self.record['not_put_back']}")
        mac.run([mac.old(), "--version"])
        self.thaw()
        self.lift(mac.old())


    def restore_moved(self):
        """Put back what `clear` moved, never over an existing path. Each path is
        tried; one that fails is recorded."""
        self.record.pop("not_put_back", None)  # judged afresh on every attempt
        failures = []
        for source, target in reversed(self.record.get("moved", [])):
            path = Path(source)
            try:
                if not Path(target).exists():
                    continue
                if path.exists() or path.is_symlink():
                    failures.append(f"{target}: {source} exists again")
                    continue
                path.parent.mkdir(parents=True, exist_ok=True)
                shutil.move(target, source)
            except OSError as failure:
                failures.append(f"{target} -> {source}: {failure}")
        if failures:
            self.record["not_put_back"] = "; ".join(failures)

    def baseline(self):
        if "before" not in self.record:
            grants = grant_count(self.mac.doctor(self.mac.old()))
            if grants is None:
                raise Failed("doctor names no repository grant count: nothing to compare with")
            self.record["before"] = {"grants": grants, "runs": self.mac.run_count()}
            self.save()

    def switch(self):
        # Set before the first `stop`: the wall bounds the retries too.
        wall = float(os.environ.get("GREENLIFT_CUTOVER_WALL_SECS", DRAIN_WALL_SECS))
        self.record.setdefault("drain_deadline", time.time() + wall)
        while True:
            try:
                self.stop()
                self.drain_and_migrate()
                break
            except Failed as error:
                if self.record["phase"] not in UNTOUCHED:
                    raise
                if self.stopping:  # the logout took the command too
                    self.note(f"interrupted: {error}")
                    raise Interrupted() from error
                if not isinstance(error, Signalled):
                    raise
                self.note(f"{error}; draining again in {self.poll:g} s")
                self.guarded_thaw()
                self.pause(self.poll)
                self.heed_cancel()
                self.check_wall([str(error)])
        self.swap()
        self.verify()

    def drain_and_migrate(self):
        while True:
            self.drain()
            self.enter("freeze")
            self.freeze(self.mac.old())
            # A tick that was running may have started a detached pass.
            late = self.mac.detached_passes()
            if late:
                self.thaw()
                self.check_wall(late)
                continue
            self.heed_cancel()
            self.baseline()
            self.clear()
            if self.migrate():
                return
            self.thaw()
            self.check_wall(["`migrate` still refuses; see the log"])
            self.record["phase"] = "drain"
            self.save()  # `cancel` and a restart read the phase from the receipt
            self.pause(self.poll)

    def old_binary_is_new(self):
        try:
            return self.mac.old().read_bytes() == self.mac.new_bin.read_bytes()
        except OSError:
            return False

    def finish(self, outcome, error=None, holders=None):
        mac = self.mac
        arm_again = f"{PYTHON} {mac.dir / 'greenlift-cutover.py'} arm"
        summary, after = {
            "switched": (f"this Mac runs greenlift {self.record['version']}. The hooks still "
                         "say `relais hook`, which greenlift serves, until `chezmoi apply`. "
                         f"Remove {mac.bin}/relais and {mac.bin}/greenlift before "
                         "`brew install`", None),
            "drain_timeout": ("the fleet did not drain within the wall; nothing changed",
                              arm_again),
            "cancelled": ("cancelled before anything changed", None),
            "failed": ("failed before anything changed", arm_again),
            "reverted": ("failed and reverted to relais", arm_again),
            "start_failed": ("switched, but the orchestrator did not start",
                             f"{mac.bin}/greenlift orchestrator start"),
            "revert_failed": ("the revert failed: the orchestrator stays stopped",
                              f"{mac.new_bin} migrate --revert --dry-run"),
        }[outcome]
        if outcome == "revert_failed" and not mac.journal.exists():
            after = (f"fix what `error` names, put back anything still set aside, then "
                     f"`{mac.old()} orchestrator start`")
        if outcome == "revert_failed":
            moved = ", ".join(target for _, target in self.record.get("moved", [])) or "nothing"
            state = "greenlift's" if mac.migrated() else "relais's"
            summary += (f". The state directory is {state}; {mac.old()} "
                        f"{'is still the new binary' if self.old_binary_is_new() else 'is the old binary'}; "
                        f"set aside: {moved}")
        if self.record.get("not_put_back"):
            summary += f"; still set aside: {self.record['not_put_back']}"
        if self.record.get("stop_not_lifted"):
            summary += "; the orchestrator's stop could not be lifted"
            after = f"{mac.old()} orchestrator start"
        if outcome == "revert_failed" and mac.install_running():
            lock = shlex.quote(str(mac.install_lock))
            after = f"first `kill -9 $(/usr/sbin/lsof -t {lock})`, then: {after}"
        if self.thaw_owed:  # no later login thaws it: the plist goes below
            summary += "; the tick loop may still be stopped"
            thaw = "`/usr/bin/pkill -CONT -f tick-loop`"
            after = f"first {thaw}, then: {after}" if after else thaw
        self.record.update(outcome=outcome, summary=summary, next=after, error=error,
                           holders=holders or [])
        self.note(f"ended: {outcome}" + (f": {error}" if error else ""))
        mac.plist.unlink(missing_ok=True)

    def end_failed(self, error):
        if self.record["phase"] == "start":
            # Past the point of no return: no revert.
            return self.finish("start_failed", error)
        if self.record["phase"] in UNTOUCHED:
            return self.give_up("failed", error)
        self.record.setdefault("failed_in", self.record["phase"])
        self.record.setdefault("failure", error)
        try:
            self.revert()
        except Interrupted:
            raise
        except Exception as again:  # whatever broke, the receipt must say so
            say(traceback.format_exc().rstrip())
            # A stopped fleet is safer than one split over two states.
            self.guarded_thaw()
            return self.finish("revert_failed", f"{self.record['failure']}; revert: {type(again).__name__}: {again}")
        self.finish("reverted", self.record["failure"])

    def give_up(self, outcome, error=None, holders=None):
        """An end with nothing migrated or swapped."""
        self.restore_moved()
        self.guarded_thaw()  # `ps` may still fail: the receipt must get its outcome
        try:
            self.lift(self.mac.old())
        except Failed as failure:
            # The job ends anyway: a plist left behind would switch again at login.
            self.record["stop_not_lifted"] = str(failure)
        self.finish(outcome, error, holders)

    def go(self):
        phase = self.record["phase"]
        if phase == "revert":
            return self.end_failed(self.record.get("failure"))
        if phase != "start":
            if phase not in UNTOUCHED:
                # Stopped in the middle of a change: back, never a second swap.
                return self.end_failed(f"the job was interrupted in {phase}")
            self.switch()
        self.start()
        self.finish("switched")

    def run(self):
        self.guarded_thaw()  # a job killed while the loop was frozen
        try:
            return self.attempt()
        except Interrupted:
            # Raised between phases, a revert's included: thawed, plist kept.
            self.note("stopped by a signal; the next login picks the job up")
            return 1
        finally:
            self.guarded_thaw()

    def attempt(self):
        if self.record["outcome"]:
            self.mac.plist.unlink(missing_ok=True)
            return self.exit_code()
        try:
            self.go()
        except Cancelled:
            self.give_up("cancelled")
        except DrainTimeout as wall:
            self.give_up("drain_timeout", holders=wall.holders)
        except Interrupted:
            raise
        except Exception as error:  # whatever broke, no switch is left half done
            say(traceback.format_exc().rstrip())
            self.end_failed(f"{type(error).__name__}: {error}")
        return self.exit_code()

    def exit_code(self):
        return {"switched": 0, "revert_failed": 3}.get(self.record["outcome"], 1)




PLAN = """This job switches this Mac from relais to greenlift {version}. It:
 1. stages the release under {dir}
 2. stops the orchestrator
 3. waits, at most 12 hours, until no claim, run or detached pass is left
 4. freezes the tick loop ({home}/.local/bin/relais-tick-loop) and stops the coordinator
 5. sets the rolled-back {new_state} and leftovers aside
 6. runs `greenlift migrate`
 7. replaces {bin}/relais, adds {bin}/greenlift, and installs the greenlift plugin
    and hooks for your user. That install records the SESSION-ROUTING and the
    AUTOMATIC-PROMOTION (learning) envelopes in machine.toml.
 8. checks the result, with the orchestrator still stopped
 9. starts the orchestrator again
A failure in 5 to 8 reverts to relais. The record is {receipt}.
"""


def real_home():
    return Path(pwd.getpwuid(os.getuid()).pw_dir)


def mac_from_env():
    home = Path(os.environ["HOME"])
    bin_dir = Path(os.environ.get("GREENLIFT_CUTOVER_BIN_DIR", "/usr/local/bin"))
    # A scratch run must never reach the installed binaries.
    if home.resolve() != real_home().resolve() and bin_dir == Path("/usr/local/bin"):
        raise Failed("HOME is not this user's: set GREENLIFT_CUTOVER_BIN_DIR")
    return Mac(home, bin_dir)


def stage(mac, version, source):
    """Fetch the release, check it against SHA256SUMS and unpack the binary."""
    machine = {"x86_64": "x86_64", "arm64": "aarch64"}[os.uname().machine]
    name = f"greenlift-{version}-{machine}-apple-darwin"
    archive = f"{name}.tar.gz"
    download = mac.staged / "download"
    shutil.rmtree(download, ignore_errors=True)
    download.mkdir(parents=True)
    if source:
        for file in (archive, "SHA256SUMS"):
            shutil.copyfile(Path(source) / file, download / file)
    else:
        mac.run(["gh", "release", "download", f"v{version}", "-R", RELEASE_REPO,
                 "-p", archive, "-p", "SHA256SUMS", "-D", download])
    rows = (line.split() for line in (download / "SHA256SUMS").read_text(errors="replace").splitlines())
    sums = {row[1].lstrip("*"): row[0] for row in rows if len(row) == 2}
    digest = hashlib.sha256((download / archive).read_bytes()).hexdigest()
    if sums.get(archive) != digest:
        raise Failed(f"{archive} does not match SHA256SUMS")
    with tarfile.open(download / archive) as tar:
        member = tar.extractfile(f"{name}/greenlift")
        if member is None:
            raise Failed(f"{archive} holds no greenlift binary")
        write_atomic(mac.new_bin, member.read(), 0o755)
    if mac.version(mac.new_bin) != version:
        raise Failed(f"the staged binary does not read version {version}")


def check_compatible(mac):
    """Refuse a release on another ledger schema, and external coordination,
    both read through `doctor` so this script never opens machine.toml."""
    probe = mac.dir / "probe"
    shutil.rmtree(probe, ignore_errors=True)
    probe.mkdir(parents=True)
    findings = mac.doctor(mac.new_bin, env={"GREENLIFT_STATE_DIR": str(probe),
                                            "GREENLIFT_CONFIG_DIR": str(mac.old_config)})
    installed = schema_version(mac.doctor(mac.old()))
    staged = schema_version(findings)
    if installed is None or staged != installed:
        raise Failed(f"the release is on ledger schema {staged}, this Mac on {installed}")
    if finding_text(findings, "shared_state"):
        raise Failed("this Mac's coordination is external: the stock build has no client for it")


def refuse_overrides():
    found = [name for name in OVERRIDES if os.environ.get(name) is not None]
    if found:
        raise Failed(f"unset {', '.join(found)}: the job runs on the default locations")


def load_agent(mac, plist):
    """Write and bootstrap the launchd agent, or leave nothing armed."""
    launchctl = os.environ.get("GREENLIFT_LAUNCHCTL", "launchctl")
    unload = [launchctl, "bootout", f"gui/{os.getuid()}/{LABEL}"]
    try:
        mac.plist.parent.mkdir(parents=True, exist_ok=True)
        write_atomic(mac.plist, plist, 0o644)
        mac.attempt(unload)
        mac.run([launchctl, "bootstrap", f"gui/{os.getuid()}", mac.plist])
    except BaseException:  # Ctrl-C too: a loaded or login-loaded job would switch
        # The files first: `bootout` can itself fail, and works by label.
        mac.plist.unlink(missing_ok=True)
        (mac.dir / "job.json").unlink(missing_ok=True)
        unload_abandoned(mac, launchctl, unload)
        lift_abandoned_stop(mac)
        raise


def unload_abandoned(mac, launchctl, unload):
    """Boot the abandoned job out, and say so when launchd may still hold it."""
    try:
        mac.attempt(unload)  # exits non-zero when nothing was loaded
        loaded = mac.attempt([launchctl, "print", unload[-1]]).returncode == 0
    except Failed as failure:
        say(str(failure))
        loaded = True
    if loaded:
        say(f"the job may still be running; stop it: {' '.join(unload)}")


def lift_abandoned_stop(mac):
    """A job unloaded just after it started may have stopped the orchestrator."""
    try:
        record = json.loads(mac.receipt.read_text())
        ours = record.get("own_stop") and is_our_stop(mac.stop_file().read_text())
    except FileNotFoundError:  # the job never started, or stopped nothing
        return
    except (OSError, ValueError) as error:
        say(f"cannot tell whether the job stopped the orchestrator: {error}")
        return
    if ours:
        try:
            mac.run([mac.old(), "orchestrator", "start"])
        except Failed as failure:
            say(f"the orchestrator is still stopped; run `{mac.old()} orchestrator start`: {failure}")


def arm(mac, version, source):
    if os.environ.get("CLAUDECODE") or not sys.stdin.isatty():
        raise Failed("arming is the person's: run it from a terminal outside any Claude session")
    refuse_overrides()
    script = mac.dir / "greenlift-cutover.py"
    if mac.plist.exists():
        raise Failed(f"already armed: {mac.plist}. Follow {mac.receipt}, or run:\n"
                     f"  {PYTHON} {script} cancel")
    if mac.migrated() or not mac.old_state.is_dir():
        raise Failed(f"nothing to switch: {mac.old_state} is not a relais state directory")
    if not os.access(mac.bin, os.W_OK):
        raise Failed(f"{mac.bin} is not writable: the swap would fail")
    print(PLAN.format(version=version, dir=mac.dir, home=mac.home, new_state=mac.new_state,
                      bin=mac.bin, receipt=mac.receipt), file=sys.stderr)
    try:
        print("Arm it? Type yes: ", end="", file=sys.stderr, flush=True)
        answer = input().strip()
    except (EOFError, KeyboardInterrupt):
        answer = ""
    if answer != "yes":
        say("not armed")
        return 3
    if mac.receipt.exists():
        os.replace(mac.receipt, free_name(mac.dir / "receipt.previous.json"))
    mac.staged.mkdir(parents=True, exist_ok=True)
    os.chmod(mac.dir, 0o700)
    (mac.dir / "cancel").unlink(missing_ok=True)
    mac.saved_settings.unlink(missing_ok=True)
    say(f"staging greenlift {version}…")
    stage(mac, version, source)
    say("checking the ledger schema and the coordination…")
    check_compatible(mac)
    had_greenlift = (mac.bin / "greenlift").exists()
    shutil.copyfile(mac.old(), mac.saved_bin)
    os.chmod(mac.saved_bin, 0o755)
    if had_greenlift:
        shutil.copyfile(mac.bin / "greenlift", mac.saved_greenlift)
    shutil.copyfile(Path(__file__).resolve(), script)
    write_atomic(mac.dir / "job.json", json.dumps(
        {"version": version, "had_greenlift": had_greenlift}).encode())
    extra = {}
    if mac.bin != Path("/usr/local/bin"):
        extra["GREENLIFT_CUTOVER_BIN_DIR"] = str(mac.bin)
    load_agent(mac, render_plist(PYTHON, script, mac.home, os.environ["PATH"], extra))
    say(f"armed: the job is running and drains for at most 12 hours.\n"
          f"  record: {mac.receipt}\n"
          f"  log:    tail -f {mac.dir / 'job.log'}\n"
          f"  cancel: {PYTHON} {script} cancel")
    return 0


def lock_job(mac):
    """The job's lock, or None while another process runs the job."""
    lock = open(mac.dir / "job.lock", "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        lock.close()
        return None
    return lock


def run(mac):
    lock = lock_job(mac)
    if not lock:
        raise Failed("another run of the job holds job.lock")

    job = Job(mac)

    def interrupted(signum, _frame):
        # A logout or a reboot: only a mark, so a running command finishes.
        job.stopping = True
        # `print` is not reentrant: a signal can land inside one.
        try:
            os.write(2, f"signal {signum}: stopping after the running step\n".encode())
        except OSError:  # nobody reads stderr any more
            pass

    for signum in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(signum, interrupted)
    return job.run()


def cancel(mac):
    try:
        record = json.loads(mac.receipt.read_text())
    except FileNotFoundError:
        record = {"phase": "stop", "outcome": None}
    if not (mac.plist.exists() and (mac.dir / "job.json").exists()) or record["outcome"]:
        raise Failed("no job is armed")
    if record["phase"] not in UNTOUCHED:
        raise Failed(f"too late: the job is in {record['phase']}; it ends switched or reverted "
                     f"(see {mac.receipt})")
    (mac.dir / "cancel").touch()
    say("cancel requested; waiting for the job…")
    deadline = time.time() + TICK_TIMEOUT_SECS
    while time.time() < deadline:
        lock = lock_job(mac)
        if lock:
            # No job runs (armed, then killed or not yet started): end it here.
            Job(mac).run()
            lock.close()
        if mac.receipt.exists():
            record = json.loads(mac.receipt.read_text())
            if record["outcome"]:
                print(f"{record['outcome']}: {record['summary']} ({mac.receipt})")
                return 0 if record["outcome"] == "cancelled" else 3
            if record["phase"] not in UNTOUCHED:
                raise Failed(f"too late: the job went on to {record['phase']} (see {mac.receipt})")
        time.sleep(0.5)
    raise Failed(f"the job did not answer; see {mac.dir / 'job.log'}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    arming = commands.add_parser("arm", help="stage the release and start the job (asks first)")
    arming.add_argument("--version", default=DEFAULT_VERSION,
                        help=f"release to switch to (default {DEFAULT_VERSION})")
    arming.add_argument("--from", dest="source", metavar="DIR",
                        help="take the archive and SHA256SUMS from DIR instead of GitHub")
    commands.add_parser("run", help="the job itself; launchd starts it")
    commands.add_parser("cancel", help="end an armed job that has changed nothing yet")
    args = parser.parse_args(argv)
    mac = None
    try:
        mac = mac_from_env()
        if args.command == "arm":
            return arm(mac, args.version, args.source)
        return cancel(mac) if args.command == "cancel" else run(mac)
    except (Failed, OSError, KeyError, tarfile.TarError) as error:
        say(f"greenlift-cutover: {type(error).__name__}: {error}")
        return 3
    except KeyboardInterrupt:
        armed = args.command == "arm" and mac is not None and mac.plist.exists()
        said = {"arm": "armed: run `cancel` to stop it" if armed else "nothing armed",
                "cancel": "the job may still be armed or cancelling: read receipt.json"}
        say(f"greenlift-cutover: interrupted; {said.get(args.command, 'see receipt.json')}")
        return 130


if __name__ == "__main__":
    sys.exit(main())
