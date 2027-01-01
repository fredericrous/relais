#!/usr/bin/env python3
"""Run greenlift-cutover.py end to end on scratch homes. macOS, by hand:

    python3 -I scripts/greenlift_cutover_scratch.py --release DIR [case ...]

DIR holds the release archive and SHA256SUMS. The old binary is the installed
relais, the new one the release; `claude`, `git`, the ledger, the claims and
the plugin installs are real. Only `launchctl` and the tick loop are stand-ins.
Every case gets its own HOME under /tmp, and nothing reaches this user's.
"""
import argparse
import fcntl
import hashlib
import json
import os
import pty
import pwd
import shlex
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
JOB = HERE / "greenlift-cutover.py"
VERSION = "0.129.0"
OLD_VERSION = "0.125.0"
# The signals of a logout that a command could trap.
PROBED_SIGNALS = (signal.SIGTERM, signal.SIGHUP, signal.SIGINT)
# The longest `overlap`'s install is held after its plugin step.
OVERLAP_SECS = 45

LOOP = """#!/usr/bin/env python3
import os, subprocess, sys, time
from pathlib import Path
if os.fork() == 0:
    os.setsid()
    while True:
        if Path(os.environ["HOME"], "hang").exists():
            subprocess.run(["sleep", "900"], start_new_session=True)
        if not Path(os.environ["HOME"], "wedge").exists():
            subprocess.run([os.environ["SCRATCH_BIN"] + "/relais", "programme", "tick", "--quiet"],
                           stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL)
        time.sleep(1)
os.wait()
"""


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest() if path.exists() else None


class Scratch:
    def __init__(self, name, release, old):
        self.root = Path(tempfile.mkdtemp(prefix=f"co-{name[:8]}-", dir="/tmp")).resolve()
        self.home = self.root / "h"
        self.bin = self.root / "bin"
        self.release = release
        self.old = old
        for directory in (self.home / ".local" / "bin", self.home / ".claude", self.bin):
            directory.mkdir(parents=True)
        shutil.copyfile(old, self.bin / "relais")
        os.chmod(self.bin / "relais", 0o755)
        launchctl = self.root / "launchctl"
        launchctl.write_text(f'#!/bin/sh\necho "$@" >> {self.root}/launchctl.log\n')
        launchctl.chmod(0o755)
        claude = Path(shutil.which("claude")).resolve()
        (self.bin / "claude").symlink_to(claude)
        self.env = {
            "HOME": str(self.home), "SCRATCH_BIN": str(self.bin), "LANG": "en_US.UTF-8",
            "PATH": f"{self.bin}:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
            "TMPDIR": "/tmp",
            # A tick finds maps under its working directory unless told: without
            # these a scratch tick drives this user's real programmes.
            "RELAIS_PROGRAMME_ROOT": str(self.home), "GREENLIFT_PROGRAMME_ROOT": str(self.home),
            # ssh reads the real ~/.ssh whatever HOME says: no remote is reachable.
            "GIT_SSH_COMMAND": "false", "GIT_TERMINAL_PROMPT": "0",
            "GREENLIFT_CUTOVER_BIN_DIR": str(self.bin), "GREENLIFT_LAUNCHCTL": str(launchctl),
            "GREENLIFT_CUTOVER_POLL_SECS": "1", "GREENLIFT_CUTOVER_TICK_SECS": "60",
        }
        self.state = self.home / ".local" / "state"
        self.cutover = self.state / "greenlift-cutover"
        self.loop = None
        self.seed()

    def sh(self, *argv, check=True, cwd=None, env=None):
        done = subprocess.run([str(a) for a in argv], cwd=cwd or self.home,
                              env={**self.env, **(env or {})}, capture_output=True, text=True,
                              stdin=subprocess.DEVNULL, timeout=900)
        if check and done.returncode:
            raise AssertionError(f"{argv}: exit {done.returncode}\n{done.stdout}{done.stderr}")
        return done

    def seed(self):
        """A relais Mac: config, state, a ledger, the plugin, a tick loop, and
        the two leftovers of the rolled-back install."""
        repo = self.home / "repo"
        repo.mkdir()
        self.sh("git", "init", "-q", cwd=repo)
        self.sh("git", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q",
                "--allow-empty", "-m", "one", cwd=repo)
        self.sh(self.bin / "relais", "doctor", "--json", check=False, cwd=repo)
        install = [self.bin / "relais", "install", "--claude", "--hooks", "--user", "--write"]
        self.sh(*install, check=False)
        # relais edits only a settings.json in its own sorted form, which the
        # plugin step leaves. This Mac's file carries the hooks and is not in it.
        settings = self.home / ".claude" / "settings.json"
        hook_settings = json.loads(settings.read_text())
        settings.write_text(json.dumps(hook_settings, indent=2, sort_keys=True) + "\n")
        self.sh(*install, check=False)
        assert f"{self.bin / 'relais'} hook" in settings.read_text(), "no hooks seeded"
        settings.write_text(json.dumps(json.loads(settings.read_text()), indent=4) + "\n")
        # The ledger names two places: the checkout, and what is left of a
        # removed worktree.
        self.leftover = self.home / "gone-wt-canyon"
        (self.leftover / ".vite").mkdir(parents=True)
        for index, path in enumerate((repo, self.leftover)):
            self.ledger_run(f"run-seed-{index}", path)
        stray = self.state / "greenlift"
        (stray / "sessions").mkdir(parents=True, exist_ok=True)
        (stray / "coordinator.log").write_text("rolled back\n")
        loop = self.home / ".local" / "bin" / "relais-tick-loop"
        loop.write_text(LOOP)
        self.loop = subprocess.Popen([sys.executable, str(loop)], env=self.env, cwd=self.home,
                                     start_new_session=True)
        self.wait(lambda: (self.state / "relais" / "watch" / "last-tick").exists(),
                  "the old tick loop to tick")
        self.before = {"relais": sha(self.bin / "relais"),
                       "settings": sha(self.home / ".claude" / "settings.json")}

    def ledger_run(self, run_id, repo):
        """A run that ended, so `migrate` looks at its checkout."""
        with sqlite3.connect(self.state / "relais" / "ledger.sqlite") as db:
            columns = db.execute("pragma table_info(runs)").fetchall()
            values = {name: (0 if "INT" in kind.upper() else "x")
                      for _, name, kind, required, default, _ in columns
                      if required and default is None}
            values.update(id=run_id, repo_path=str(repo), status="accepted")
            db.execute(f"insert into runs ({','.join(values)}) values "
                       f"({','.join('?' * len(values))})", list(values.values()))

    def marker(self):
        path = self.home / "repo" / ".git" / "relais-inplace" / "run-dead.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("{}")
        return path

    def wait(self, ready, what, seconds=120):
        deadline = time.time() + seconds
        while not ready():
            if time.time() > deadline:
                raise AssertionError(f"timed out waiting for {what}")
            time.sleep(0.2)

    def arm(self, answer="yes", env=None):
        """`arm` on a real terminal, as a person does it."""
        pid, master = pty.fork()
        if pid == 0:
            os.chdir(self.home)
            os.execve("/usr/bin/python3", ["python3", "-I", str(JOB), "arm", "--from",
                                           str(self.release)], {**self.env, **(env or {})})
        seen = b""
        while True:
            try:
                chunk = os.read(master, 4096)
            except OSError:
                break
            if not chunk:
                break
            seen += chunk
            if b"Type yes: " in seen and answer is not None:
                os.write(master, (answer + "\n").encode())
                answer = None
        _, status = os.waitpid(pid, 0)
        return os.waitstatus_to_exitcode(status), seen.decode(errors="replace")

    def armed(self):
        code, out = self.arm()
        assert code == 0, out
        return out

    def start(self, env=None):
        log = open(self.cutover / "job.log", "a")
        return subprocess.Popen(
            ["/usr/bin/python3", "-I", str(self.cutover / "greenlift-cutover.py"), "run"],
            cwd=self.home, env={**self.env, **(env or {})}, stdout=log, stderr=log,
            stdin=subprocess.DEVNULL)

    def run(self, env=None):
        return self.start(env).wait(timeout=900)

    def receipt(self):
        return json.loads((self.cutover / "receipt.json").read_text())

    def phases(self):
        seen = []
        for entry in self.receipt()["log"]:
            if entry["detail"] == "started":
                seen.append(entry["phase"])
        return seen

    def stopped_processes(self):
        out = subprocess.run(["ps", "-x", "-ww", "-o", "state=,command="], capture_output=True,
                             text=True).stdout
        mark = str(self.home / ".local" / "bin" / "relais-tick-loop")
        return [line for line in out.splitlines() if mark in line and line.strip()[0] == "T"]

    def wrap_claude(self, body):
        """`claude`, with `body` run first on the greenlift plugin's install."""
        link = self.bin / "claude"
        real = Path(shutil.which("claude")).resolve()
        link.unlink()
        link.write_text(f'#!/bin/sh\ncase "$*" in "plugin install greenlift@greenlift-local")\n'
                        f'{body}\n;; esac\nexec {real} "$@"\n')
        link.chmod(0o755)

    def stop_file(self):
        return self.state / "greenlift" / "orchestrator" / "stop.json"

    def stop_file_anywhere(self):
        old = self.state / "relais" / "orchestrator" / "stop.json"
        return old if old.exists() else self.stop_file()

    def assert_reads_relais(self):
        """0.125.0 reads its state, and the stop is lifted."""
        state = self.state / "relais"
        assert state.is_dir() and not state.is_symlink(), "relais state is not back"
        assert sha(self.bin / "relais") == self.before["relais"], "the old binary is not back"
        assert not (self.bin / "greenlift").exists(), "greenlift was left"
        doctor = self.sh(self.bin / "relais", "doctor", check=False).stdout
        assert str(state) in doctor, doctor
        assert not (state / "orchestrator" / "stop.json").exists(), "the stop was not lifted"
        assert not (self.home / "Library" / "LaunchAgents" / "greenlift.cutover.plist").exists()
        assert not self.stopped_processes(), "the tick loop is frozen"

    def assert_stayed_home(self):
        """No scratch tick read a repository of this user's."""
        real = pwd.getpwuid(os.getuid()).pw_dir + "/"
        for name in ("relais", "greenlift"):
            repos = self.state / name / "orchestrator" / "repos.json"
            if repos.exists():
                assert real not in repos.read_text(), f"{repos} names a real repository"

    def close(self):
        if self.loop:
            try:
                os.killpg(self.loop.pid, signal.SIGCONT)
            except ProcessLookupError:  # the loop already ended
                pass
            out = subprocess.run(["ps", "-x", "-ww", "-o", "pid=,command="], capture_output=True,
                                 text=True).stdout
            for line in out.splitlines():
                if str(self.root) in line:
                    try:
                        os.kill(int(line.split()[0]), signal.SIGKILL)
                    except ProcessLookupError:  # it ended since the listing
                        pass
        for binary in ("relais", "greenlift"):
            if (self.bin / binary).exists():
                self.sh(self.bin / binary, "coordinator", "stop", check=False)


def show(scratch, title):
    record = scratch.receipt()
    print(f"--- {title}: outcome={record['outcome']} phases={' > '.join(scratch.phases())}")
    if record.get("error"):
        print(f"    error: {record['error'][:300]}")
    if record.get("holders"):
        print(f"    holders: {record['holders']}")




def case_switch(scratch):
    marker = scratch.marker()
    scratch.armed()
    code = scratch.run()
    show(scratch, "switch")
    assert code == 0 and scratch.receipt()["outcome"] == "switched"
    assert scratch.phases() == ["stop", "drain", "freeze", "clear", "migrate", "swap", "verify",
                          "start"]
    assert (scratch.state / "relais").is_symlink()
    assert (scratch.state / "greenlift.rolled-back" / "coordinator.log").exists()
    assert not marker.exists() and not scratch.leftover.exists()
    assert (scratch.cutover / "aside" / "gone-wt-canyon").is_dir()
    assert f"greenlift {VERSION}" in scratch.sh(scratch.bin / "greenlift", "--version").stdout
    assert not (scratch.state / "greenlift" / "orchestrator" / "stop.json").exists()
    assert not scratch.stopped_processes()
    # A real install leaves nothing holding its lock, or a later revert would wait on it.
    assert (scratch.cutover / "install.lock").exists()
    assert not lock_held(scratch.cutover / "install.lock")


def case_clear(scratch):
    """A dead run's in-place marker over a dirty tree fails `clear`."""
    marker = scratch.marker()
    (scratch.home / "repo" / "dirty.txt").write_text("unsaved\n")
    scratch.armed()
    scratch.run()
    show(scratch, "clear")
    record = scratch.receipt()
    assert record["outcome"] == "reverted" and record["failed_in"] == "clear", record
    scratch.assert_reads_relais()
    assert marker.exists() and (scratch.state / "greenlift" / "coordinator.log").exists()


def case_migrate(scratch):
    """A step that cannot move, after others moved: a ref is locked."""
    scratch.sh("git", "update-ref", "refs/relais/x", "HEAD", cwd=scratch.home / "repo")
    lock = scratch.home / "repo" / ".git" / "refs" / "greenlift" / "x.lock"
    lock.parent.mkdir(parents=True)
    lock.touch()
    scratch.armed()
    scratch.run()
    show(scratch, "migrate")
    assert scratch.receipt()["failed_in"] == "migrate" and scratch.receipt()["outcome"] == "reverted"
    scratch.assert_reads_relais()


def case_swap(scratch):
    """The plugin install is refused."""
    scratch.armed()
    scratch.wrap_claude("echo refused >&2; exit 1")
    scratch.run()
    show(scratch, "swap")
    assert scratch.receipt()["failed_in"] == "swap" and scratch.receipt()["outcome"] == "reverted"
    scratch.assert_reads_relais()
    assert sha(scratch.home / ".claude" / "settings.json") == scratch.before["settings"]


def case_verify(scratch):
    """A wedged tick loop: no pass after the thaw. A `greenlift` that was
    already there comes back byte for byte."""
    other = scratch.bin / "greenlift"
    other.write_text("#!/bin/sh\necho greenlift 0.0.0\n")
    other.chmod(0o755)
    before = sha(other)
    scratch.armed()
    (scratch.home / "wedge").touch()
    scratch.run(env={"GREENLIFT_CUTOVER_TICK_SECS": "8"})
    show(scratch, "verify")
    assert scratch.receipt()["failed_in"] == "verify" and scratch.receipt()["outcome"] == "reverted"
    assert sha(other) == before, "the earlier greenlift is not back"
    other.unlink()
    scratch.assert_reads_relais()
    assert sha(scratch.home / ".claude" / "settings.json") == scratch.before["settings"]


def write_map(scratch):
    repo = scratch.home / "repo"
    maps = repo / "docs" / "programmes" / "p"
    maps.mkdir(parents=True)
    (maps / "map.md").write_text("# p\n\n## Destination\nx\n\n## Notes\nx\n\n"
                                 "## Not yet specified\n\n## Out of scope\n")
    (maps / "t01-a.md").write_text(
        '+++\ntype = "task"\nmode = "afk"\nstatus = "open"\nblocked_by = []\n+++\n# a\n'
        "## Question\nq\n## Look at\n- x\n## Answer looks like\nx\n")
    return maps


def claim(scratch):
    repo, maps = scratch.home / "repo", write_map(scratch)
    scratch.sh(scratch.bin / "relais", "programme", "claim", "p", "t01-a", "--dir", maps, cwd=repo,
         env={"CLAUDE_CODE_SESSION_ID": "11111111-2222-3333-4444-555555555555"})


def case_wall(scratch):
    claim(scratch)
    scratch.armed()
    scratch.run(env={"GREENLIFT_CUTOVER_WALL_SECS": "5"})
    show(scratch, "wall")
    record = scratch.receipt()
    assert record["outcome"] == "drain_timeout", record
    assert any("claim" in holder for holder in record["holders"]), record["holders"]
    scratch.assert_reads_relais()


def case_cancel(scratch):
    claim(scratch)
    scratch.armed()
    job = scratch.start()
    scratch.wait(lambda: (scratch.cutover / "receipt.json").exists() and scratch.receipt()["phase"] == "drain",
           "the drain")
    done = scratch.sh("/usr/bin/python3", "-I", scratch.cutover / "greenlift-cutover.py", "cancel")
    job.wait(timeout=60)
    show(scratch, "cancel")
    print(f"    cancel said: {done.stdout.strip()[:200]}")
    assert scratch.receipt()["outcome"] == "cancelled"
    scratch.assert_reads_relais()
    # A second arm is not cancelled by the first one's flag.
    scratch.sh("rm", "-rf", scratch.state / "relais" / "claims")
    scratch.armed()
    scratch.run()
    show(scratch, "arm again after cancel")
    assert scratch.receipt()["outcome"] == "switched"


def case_signals(scratch):
    """KILL while the loop is frozen: the watchdog thaws it, and the next start
    reverts instead of swapping a second time."""
    scratch.armed()
    real = scratch.bin / "claude"
    target = real.resolve()
    real.unlink()
    real.write_text(
        '#!/bin/sh\ncase "$*" in "plugin install greenlift@greenlift-local") '
        f'touch {scratch.root}/installing; sleep 8;; esac\nexec {target} "$@"\n')
    real.chmod(0o755)
    job = scratch.start()
    scratch.wait((scratch.root / "installing").exists, "the plugin install", 180)
    assert scratch.stopped_processes(), "the loop is not frozen during the swap"
    job.send_signal(signal.SIGKILL)
    job.wait(timeout=60)
    scratch.wait(lambda: not scratch.stopped_processes(), "the watchdog's thaw", 20)
    print("    SIGKILL in swap: the watchdog thawed the loop")
    time.sleep(12)  # the orphaned install ends
    scratch.run()
    show(scratch, "signals (restart after SIGKILL)")
    assert scratch.receipt()["outcome"] == "reverted" and scratch.receipt()["failed_in"] == "swap"
    scratch.assert_reads_relais()
    assert sha(scratch.home / ".claude" / "settings.json") == scratch.before["settings"]


def lock_held(path):
    if not path.exists():
        return False
    with open(path, "rb") as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return True
    return False


def files_under(directory):
    return sorted(str(path.relative_to(directory)) for path in directory.rglob("*"))


def case_overlap(scratch):
    """KILL in the install, restarted at once, as `launchctl kickstart` does:
    the revert waits for the orphaned install before it freezes the loop."""
    seeded = files_under(scratch.state / "greenlift")
    scratch.armed()
    real = Path(shutil.which("claude")).resolve()
    # The install is held until the revert has moved the state back, which is when
    # its next write does the damage, or until the cap: a revert that waits for
    # the install moves nothing while it is held.
    old = scratch.state / "relais"
    scratch.wrap_claude(f'{real} "$@"; rc=$?; touch {scratch.root}/installing; n=0\n'
                        f'while [ -L {old} ] && [ $n -lt {OVERLAP_SECS * 5} ]; do '
                        f'sleep 0.2; n=$((n+1)); done; exit $rc')
    job = scratch.start()
    scratch.wait((scratch.root / "installing").exists, "the plugin install", 180)
    job.send_signal(signal.SIGKILL)
    job.wait(timeout=60)
    held = lock_held(scratch.cutover / "install.lock")
    scratch.run()
    show(scratch, "overlap (restart at once)")
    record = scratch.receipt()
    assert record["outcome"] == "reverted" and record["failed_in"] == "swap", record["outcome"]
    assert held, "the install's lock was not held at the restart"
    details = [entry["detail"] for entry in record["log"] if entry["phase"] == "revert"]
    waited = next(i for i, d in enumerate(details) if d.startswith("the revert waits for the install"))
    frozen = next(i for i, d in enumerate(details) if d.startswith("tick loop frozen"))
    assert waited < frozen, details
    scratch.assert_reads_relais()
    left = files_under(scratch.state / "greenlift")
    assert left == seeded, f"the greenlift state holds {left}, seeded {seeded}"


def case_term(scratch):
    """TERM while the loop is frozen: the install finishes, the job thaws and
    keeps its plist, and the next start reverts."""
    scratch.armed()
    scratch.wrap_claude(f"touch {scratch.root}/installing; sleep 8")
    job = scratch.start()
    scratch.wait((scratch.root / "installing").exists, "the plugin install", 180)
    job.send_signal(signal.SIGTERM)
    job.wait(timeout=120)
    assert scratch.receipt()["outcome"] is None and not scratch.stopped_processes()
    assert (scratch.home / "Library" / "LaunchAgents" / "greenlift.cutover.plist").exists()
    print("    SIGTERM in swap: thawed, plist kept")
    scratch.run()
    show(scratch, "term (restart)")
    assert scratch.receipt()["outcome"] == "reverted"
    scratch.assert_reads_relais()


def case_hung(scratch):
    """A tick that never ends after the thaw: verify fails, and the revert
    ends the tick."""
    scratch.armed()
    scratch.wrap_claude(f"touch {scratch.home}/hang")
    scratch.run(env={"GREENLIFT_CUTOVER_TICK_SECS": "20"})
    show(scratch, "hung tick")
    assert scratch.receipt()["failed_in"] == "verify" and scratch.receipt()["outcome"] == "reverted"
    (scratch.home / "hang").unlink()
    scratch.assert_reads_relais()


def held_socket(scratch):
    path = scratch.state / "relais" / "relais.sock"
    scratch.sh(scratch.bin / "relais", "coordinator", "stop", check=False)
    path.unlink(missing_ok=True)
    holder = subprocess.Popen(["/usr/bin/python3", "-c",
                               "import socket,sys,time;sock=socket.socket(socket.AF_UNIX);"
                               "sock.bind(sys.argv[1]);sock.listen(64);time.sleep(900)", str(path)])
    scratch.wait(path.exists, "the socket")
    return holder, path


def case_cancel_after_bounce(scratch):
    """Cancelled once back in the drain: what clear moved comes back."""
    marker = scratch.marker()
    scratch.armed()
    holder, path = held_socket(scratch)
    job = scratch.start(env={"GREENLIFT_CUTOVER_POLL_SECS": "20"})
    try:
        scratch.wait(lambda: (scratch.cutover / "receipt.json").exists() and any(
            "draining again" in e["detail"] for e in scratch.receipt()["log"]), "the refusal", 600)
        (scratch.cutover / "cancel").touch()
        job.wait(timeout=600)
    finally:
        holder.kill()
        path.unlink(missing_ok=True)
    show(scratch, "cancel after a bounce")
    assert scratch.receipt()["outcome"] == "cancelled"
    assert marker.exists() and scratch.leftover.is_dir()
    assert (scratch.state / "greenlift" / "coordinator.log").exists()
    scratch.assert_reads_relais()


def case_bounce(scratch):
    """A socket that answers when `migrate` runs: back to the drain, not a
    failure, on the same deadline."""
    scratch.armed()
    holder, path = held_socket(scratch)
    job = scratch.start()
    try:
        scratch.wait(lambda: (scratch.cutover / "receipt.json").exists() and any(
            "draining again" in e["detail"] for e in scratch.receipt()["log"]), "the refusal", 600)
        deadline = scratch.receipt()["drain_deadline"]
    finally:
        holder.kill()
        path.unlink(missing_ok=True)
    job.wait(timeout=600)
    show(scratch, "bounce")
    assert scratch.receipt()["outcome"] == "switched" and scratch.receipt()["drain_deadline"] == deadline


def case_term_in_revert(scratch):
    """TERM while the revert waits on a live claim: the loop is thawed, the
    plist kept, and the next start finishes the revert without migrating."""
    scratch.armed()
    maps = write_map(scratch)
    session = "11111111-2222-3333-4444-555555555555"
    scratch.wrap_claude(f"cd {scratch.home}/repo && CLAUDE_CODE_SESSION_ID={session} "
                  f"{scratch.bin}/relais programme claim p t01-a --dir {maps} >&2; exit 1")
    job = scratch.start()
    scratch.wait(lambda: (scratch.cutover / "receipt.json").exists() and any(
        "the revert waits" in e["detail"] for e in scratch.receipt()["log"]), "the revert to wait", 600)
    job.send_signal(signal.SIGTERM)
    job.wait(timeout=300)
    assert scratch.receipt()["outcome"] is None and scratch.receipt()["phase"] == "revert"
    assert (scratch.home / "Library" / "LaunchAgents" / "greenlift.cutover.plist").exists()
    assert not scratch.stopped_processes(), "the loop stayed frozen after TERM"
    print("    SIGTERM in the revert: thawed, plist kept, phase kept")
    shutil.rmtree(scratch.state / "greenlift" / "claims")
    scratch.run()
    show(scratch, "term in revert")
    assert scratch.receipt()["outcome"] == "reverted" and scratch.phases().count("migrate") == 1
    scratch.assert_reads_relais()
    assert sha(scratch.home / ".claude" / "settings.json") == scratch.before["settings"]


def case_revert_fails(scratch):
    """A checkout gone after its refs moved: `migrate --revert` exits 0 and
    keeps the step, so the stop stays."""
    scratch.sh("git", "update-ref", "refs/relais/x", "HEAD", cwd=scratch.home / "repo")
    scratch.armed()
    scratch.wrap_claude(f"mv {scratch.home}/repo {scratch.home}/repo.away; exit 1")
    code = scratch.run()
    show(scratch, "revert fails")
    record = scratch.receipt()
    assert code == 3 and record["outcome"] == "revert_failed", record
    assert record["next"] and scratch.stop_file_anywhere().exists(), "the stop was lifted"
    assert not scratch.stopped_processes()


def case_start_fails(scratch):
    scratch.armed()
    code = scratch.run(env={"GREENLIFT_CUTOVER_FAULT": "start"})
    show(scratch, "start fails")
    record = scratch.receipt()
    assert code == 1 and record["outcome"] == "start_failed" and "revert" not in scratch.phases()
    assert record["next"].endswith("orchestrator start") and scratch.stop_file().exists()
    assert (scratch.state / "relais").is_symlink()


def kill_in_slots(scratch, kills):
    """A wrapper on the old binary's `slots`: once, it puts the binary back and
    then runs `kills`, where `$$` is the command and `$PPID` the job."""
    real = scratch.root / "real" / "relais"
    real.parent.mkdir(exist_ok=True)
    shutil.copy2(scratch.bin / "relais", real)
    wrapper = scratch.root / "wrapper"
    kept, used = shlex.quote(str(real)), shlex.quote(str(scratch.bin / "relais"))
    wrapper.write_text(f'#!/bin/sh\nif [ "$*" = "slots --once" ]; then\n'
                       f'  mv {kept} {used}\n  {kills}\nfi\nexec {kept} "$@"\n')
    wrapper.chmod(0o755)
    os.replace(wrapper, scratch.bin / "relais")  # in one step: the tick loop calls it


def assert_waits_for_login(scratch, code):
    record = scratch.receipt()
    assert code != 0 and record["outcome"] is None and record["phase"] == "drain", (code, record)
    assert (scratch.home / "Library" / "LaunchAgents" / "greenlift.cutover.plist").exists()
    assert not scratch.stopped_processes()


def logout_of_the_job(scratch):
    """The job gets the signal too, after its command and then before it."""
    scratch.armed()
    log = scratch.cutover / "job.log"
    # The command first: the job is signalled once it says it is waiting.
    kill_in_slots(scratch, "kill -TERM $$")
    job = scratch.start(env={"GREENLIFT_CUTOVER_POLL_SECS": "30"})
    scratch.wait(lambda: "was killed by SIGTERM; draining again in 30 s" in log.read_text(),
                 "the retry wait")
    job.send_signal(signal.SIGTERM)
    assert_waits_for_login(scratch, job.wait(timeout=120))
    print("    command, then job: plist and phase kept")
    kill_in_slots(scratch, "kill -TERM $PPID; kill -TERM $$")
    assert_waits_for_login(scratch, scratch.run())
    said = log.read_text()
    assert "drain: interrupted: `" in said and "slots --once` was killed by SIGTERM" in said, said
    assert "the next login picks the job up" in said, said
    print("    job, then command: plist and phase kept")
    scratch.run()
    show(scratch, "logout (next login)")
    assert scratch.receipt()["outcome"] == "switched"


def logout_of_a_command(scratch):
    """The command alone is killed: the same process drains again."""
    scratch.armed()
    kill_in_slots(scratch, "kill -TERM $$")
    code = scratch.run()
    show(scratch, "logout (command alone)")
    said = (scratch.cutover / "job.log").read_text()
    assert code == 0 and scratch.receipt()["outcome"] == "switched", said
    assert "slots --once` was killed by SIGTERM; draining again in 1 s" in said, said
    assert said.count("drain: started") == 2, said


def reset_logout_signals():
    """In the child: the probe must not inherit what the run ignores or blocks."""
    for signum in PROBED_SIGNALS:
        signal.signal(signum, signal.SIG_DFL)
    signal.pthread_sigmask(signal.SIG_UNBLOCK, PROBED_SIGNALS)


def full_pipe():
    """A pipe filled until a one-byte write fails: the next writer blocks."""
    reader, writer = os.pipe()
    os.set_blocking(writer, False)
    for chunk in (b"x" * 4096, b"x"):
        try:
            while True:
                os.write(writer, chunk)
        except BlockingIOError:  # full at this write size
            pass
    os.set_blocking(writer, True)
    return reader, writer


def probe(argv, signum, env, cwd, settle=2):
    """`argv`, blocked on its output, must die of `signum`."""
    argv = [str(a) for a in argv]
    name = signal.Signals(signum).name
    reader, writer = full_pipe()
    try:
        process = subprocess.Popen(argv, env=env, cwd=cwd, stdin=subprocess.DEVNULL,
                                   stdout=writer, stderr=writer,
                                   preexec_fn=reset_logout_signals)
        try:
            time.sleep(settle)  # past startup: the signal lands on the command itself
            code = process.poll()
            assert code is None, f"{argv}: {name}: exited by itself, return code {code}"
            process.send_signal(signum)
            try:
                code = process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                raise AssertionError(f"{argv}: {name}: still running") from None
            assert code == -signum, f"{argv}: {name}: return code {code}"
        finally:
            process.kill()
            process.wait(timeout=10)
    finally:
        os.close(reader)
        os.close(writer)


def settle_for(argv, env, cwd):
    """How long `argv` gets to reach its write: well past what it takes
    unblocked, so that a loaded Mac does not turn the probe into a pass."""
    began = time.monotonic()
    subprocess.run([str(a) for a in argv], env=env, cwd=cwd, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
    return max(2.0, 3 * (time.monotonic() - began))


def check_probed_binaries(scratch, old, new):
    for binary, wanted in ((old, OLD_VERSION), (new, VERSION)):
        said = scratch.sh(binary, "--version").stdout.split()
        found = said[1] if len(said) > 1 else ""
        release = found.split("+")[0] if binary == old else found
        assert release == wanted, f"{binary} reports {found!r}, not {wanted}"
        print(f"    {binary.name} {found} sha256 {sha(binary)}", flush=True)


def logout_of_each_command(scratch):
    """No command of `stop`, `drain` and `freeze` traps a logout signal."""
    scratch.armed()
    old = scratch.bin / "relais"
    new = scratch.cutover / "staged" / "greenlift"
    check_probed_binaries(scratch, old, new)
    stop = [old, "orchestrator", "stop", "--reason", "greenlift cutover"]
    start = [old, "orchestrator", "start"]
    daemon = None

    def serving():
        said = scratch.sh(old, "coordinator", "status", "--json").stdout
        return json.loads(said)["coordinator"] == "serving"

    def coordinator_up():
        nonlocal daemon
        # A daemon told to stop may still answer: end it before starting one.
        scratch.sh(old, "coordinator", "stop", check=False)
        if daemon:
            daemon.wait(timeout=30)
        with open(scratch.root / "coordinator-daemon.log", "ab") as log:
            daemon = subprocess.Popen([str(old), "coordinator", "daemon"], env=scratch.env,
                                      cwd=scratch.home, stdin=subprocess.DEVNULL,
                                      stdout=log, stderr=log)
        scratch.wait(serving, "the scratch coordinator", 30)

    commands = (
        (stop, lambda: scratch.sh(*start)),
        ([old, "slots", "--once"], None),
        ([old, "coordinator", "stop"], coordinator_up),
        ([old, "doctor", "--json"], None),
        (start, lambda: scratch.sh(*stop)),
        ([new, "migrate", "--dry-run"], None),
    )
    try:
        names = ", ".join(signum.name for signum in PROBED_SIGNALS)
        for argv, restore in commands:
            if restore:
                restore()
            settle = settle_for(argv, scratch.env, scratch.home)
            for signum in PROBED_SIGNALS:
                if restore:
                    restore()
                probe(argv, signum, scratch.env, scratch.home, settle)
            print(f"    dies of {names} (settle {settle:.1f} s): {argv[0].name} "
                  f"{' '.join(argv[1:])}", flush=True)
    finally:
        if daemon:
            daemon.kill()
            daemon.wait(timeout=10)


def in_another_home(name, label, scratch, part):
    other = Scratch(name, scratch.release, scratch.old)
    try:
        part(other)
        other.assert_stayed_home()
    except BaseException:
        print(f"    {label} home: {other.root}")
        raise
    finally:
        other.close()
    shutil.rmtree(other.root, ignore_errors=True)


def case_logout(scratch):
    """A logout during the drain does not end the job."""
    logout_of_the_job(scratch)
    in_another_home("logout-alone", "second", scratch, logout_of_a_command)
    in_another_home("logout-probe", "third", scratch, logout_of_each_command)


def case_refuses(scratch):
    code, out = scratch.arm(env={"CLAUDECODE": "1"}, answer=None)
    assert code == 3 and "arming is the person's" in out, out
    code, out = scratch.arm(env={"RELAIS_STATE_DIR": "/tmp/x"}, answer=None)
    assert code == 3 and "RELAIS_STATE_DIR" in out, out
    piped = scratch.sh("/usr/bin/python3", "-I", JOB, "arm", check=False)
    assert piped.returncode == 3, piped.stderr
    code, out = scratch.arm(answer="no")
    assert code == 3 and "not armed" in out, out
    assert not (scratch.home / "Library" / "LaunchAgents").exists()
    assert not (scratch.root / "launchctl.log").exists()
    print("--- refuses: CLAUDECODE, an override, no terminal, and 'no' each arm nothing")


CASES = {name[5:]: fn for name, fn in globals().items() if name.startswith("case_")}


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--release", required=True, type=Path)
    parser.add_argument("--old", type=Path, default=Path("/usr/local/bin/relais"))
    parser.add_argument("--keep", action="store_true", help="keep the scratch homes")
    parser.add_argument("cases", nargs="*", default=list(CASES))
    args = parser.parse_args()
    if sys.platform != "darwin":
        sys.exit("macOS only")
    real = Path(pwd.getpwuid(os.getuid()).pw_dir)
    failed = []
    for name in args.cases:
        scratch = Scratch(name, args.release.resolve(), args.old)
        assert scratch.home != real
        try:
            CASES[name](scratch)
            scratch.assert_stayed_home()
            print(f"PASS {name}")
        except Exception as error:  # report every case
            failed.append(name)
            print(f"FAIL {name}: {type(error).__name__}: {error}\n     in {scratch.root}")
        finally:
            scratch.close()
        if not args.keep and name not in failed:
            shutil.rmtree(scratch.root, ignore_errors=True)
    print(f"{len(args.cases) - len(failed)} of {len(args.cases)} passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
