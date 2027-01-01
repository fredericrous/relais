#!/usr/bin/env python3
"""The pure rules of greenlift-cutover.py, with no Mac, release or fleet: what
counts as drained, whose a stop is, and what the plist runs; and, with fake
binaries on a temporary home, the revert after a kill inside the install; and,
with real processes, the install's lock and session. The
job end to end is scripts/greenlift_cutover_scratch.py, run by hand on macOS."""
import contextlib
import fcntl
import importlib.util
import io
import json
import os
import plistlib
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "cutover", Path(__file__).resolve().parent / "greenlift-cutover.py")
cutover = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(cutover)

PREFIX = "greenlift migrate: refused: "
RUNS = "2 run(s) are not over: run-1 (Running) — let each end"
CLAIMS = "1 session(s) hold a ticket claim: abc — let those sessions end"
SOCKET = "a process answers on /x/relais.sock — stop it"
LOCK = "another greenlift migrate holds /x/lock — wait for it to end"
REFS = "refs/relais/a and refs/greenlift/a differ in /x — delete one"


class Refusals(unittest.TestCase):
    def test_only_refused_lines_are_causes(self):
        stderr = f"{PREFIX}{RUNS}\ngreenlift migrate: skipped /x\n{PREFIX}{REFS}\n"
        self.assertEqual(cutover.refusals(stderr), [RUNS, REFS])

    def test_work_holds_the_drain_and_the_socket_does_not(self):
        self.assertEqual(cutover.drain_holders([RUNS, CLAIMS, SOCKET, LOCK, REFS]),
                         [RUNS, CLAIMS, LOCK])

    def test_a_refusal_a_drain_cannot_fix_is_not_transient(self):
        self.assertTrue(cutover.only_transient([RUNS, SOCKET]))
        self.assertFalse(cutover.only_transient([RUNS, REFS]))
        self.assertFalse(cutover.only_transient([]))

    def test_a_store_that_cannot_be_read_is_blind_and_a_checkout_is_not(self):
        self.assertTrue(cutover.BLIND.match("the ledger /x/ledger.sqlite cannot be read (bad)"))
        self.assertTrue(cutover.BLIND.match("the claims under /x cannot be read (bad)"))
        self.assertFalse(cutover.BLIND.match("/x cannot be read as a checkout (no)"))


class Readings(unittest.TestCase):
    def test_busy_slot_lines_hold_the_drain(self):
        frame = "relais slots\nevent runs: 0 of 5 running\nticket sessions: 3 of 5 running\n"
        self.assertEqual(cutover.slot_holders(frame), ["ticket sessions: 3 of 5 running"])

    def test_only_an_idle_slot_line_lets_the_drain_pass(self):
        idle = "event runs: 0 of 5 running\nticket sessions: 0 of 5 running\n"
        self.assertEqual(cutover.slot_holders(idle), [])
        for busy in ("event runs: 0 of 5 (1 map unreadable)", "ticket sessions: 6 of 5, over the cap",
                     "ticket sessions: not counted"):
            self.assertIn(busy, cutover.slot_holders(idle + busy), busy)
        self.assertEqual(len(cutover.slot_holders("relais slots")), 2)

    def test_only_the_jobs_own_reason_is_its_stop(self):
        self.assertTrue(cutover.is_our_stop(json.dumps({"reason": cutover.REASON})))
        self.assertFalse(cutover.is_our_stop(json.dumps({"reason": "lunch"})))
        self.assertFalse(cutover.is_our_stop("not json"))

    def test_version_grants_and_schema(self):
        self.assertEqual(cutover.parse_version("relais 0.125.0+fabric.1\n"), "0.125.0+fabric.1")
        findings = cutover.doctor_findings(json.dumps({"findings": [
            {"component": "machine.toml", "detail": "valid; 39 repository grant(s), 1 legacy"},
            {"component": "ledger", "detail": "schema v53 at /x"}]}))
        self.assertEqual(cutover.grant_count(findings), 39)
        self.assertEqual(cutover.schema_version(findings), 53)
        with self.assertRaises(cutover.Failed):
            cutover.doctor_findings("panic")


class Shapes(unittest.TestCase):
    def test_a_wrong_shape_from_claude_or_doctor_is_a_failure(self):
        for text in ("{}", "[1]", "nope"):
            with self.assertRaises(cutover.Failed):
                cutover.enabled_plugins(text)
        with self.assertRaises(cutover.Failed):
            cutover.doctor_findings('{"findings": 3}')

    def test_only_enabled_plugins_count(self):
        listed = json.dumps([{"id": "a", "version": "1", "enabled": True},
                             {"id": "b", "version": "1", "enabled": False}])
        self.assertEqual(cutover.enabled_plugins(listed), {"a": "1"})


class Ends(unittest.TestCase):
    """What a failure or a restart does, on a home with no fleet in it."""

    def job(self, phase, **record):
        home = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, home)
        mac = cutover.Mac(home, home / "bin")
        mac.dir.mkdir(parents=True)
        (mac.dir / "job.json").write_text('{"version": "1", "had_greenlift": false}')
        mac.receipt.write_text(json.dumps(
            {"version": "1", "phase": phase, "outcome": None, "log": [], **record}))
        job = cutover.Job(mac)
        self.reverts = []
        job.revert = lambda: self.reverts.append(job.record["phase"])
        job.signal_loop = lambda _signum: []
        return job

    def test_nothing_reverts_once_start_has_begun(self):
        job = self.job("start")

        def broken():
            raise OSError("disk full")

        job.start = broken
        self.assertEqual(job.run(), 1)
        self.assertEqual((job.record["outcome"], self.reverts), ("start_failed", []))

    def test_a_restart_in_a_changing_phase_reverts(self):
        for phase in ("clear", "migrate", "swap", "verify", "revert"):
            job = self.job(phase, failure="x")
            job.run()
            self.assertEqual((job.record["outcome"], len(self.reverts)), ("reverted", 1), phase)

    def test_a_stop_that_cannot_be_lifted_still_ends_the_job(self):
        job = self.job("drain")

        def refused(_binary):
            raise cutover.Failed("no")

        job.lift = refused
        job.give_up("drain_timeout")
        self.assertEqual(job.record["outcome"], "drain_timeout")
        self.assertTrue(job.record["next"].endswith("orchestrator start"))

    def test_the_wall_holds_when_migrate_keeps_refusing(self):
        job = self.job("drain", drain_deadline=0)
        job.lift = lambda _binary: None
        job.stop = job.freeze = job.baseline = job.clear = lambda *_args: None
        job.drain = lambda: None
        job.mac.detached_passes = lambda: []
        job.migrate = lambda: False
        job.run()
        self.assertEqual(job.record["outcome"], "drain_timeout")

    def test_a_path_that_cannot_go_back_is_named(self):
        job = self.job("drain")
        job.lift = lambda _binary: None
        aside = job.mac.home / "aside"
        aside.write_text("x")
        blocked = job.mac.home / "file"
        blocked.write_text("")
        back, kept = job.mac.home / "back", job.mac.home / "kept"
        kept.write_text("y")
        # Restored last to first: the one that fails must not end the loop.
        job.record["moved"] = [[str(back), str(kept)], [str(blocked / "gone"), str(aside)]]
        job.give_up("cancelled")
        self.assertIn(str(aside), job.record["summary"])
        self.assertTrue(back.exists())

    def test_a_revert_that_cannot_put_back_keeps_the_stop(self):
        job = self.job("revert", restore_settings=False)
        lifted = []
        job.lift = lifted.append
        job.freeze_for_revert = lambda _binary: None
        job.mac.migrated = lambda: False
        aside = job.mac.home / "aside"
        aside.write_text("x")
        taken = job.mac.home / "taken"
        taken.write_text("")
        job.record["moved"] = [[str(taken), str(aside)]]
        with self.assertRaisesRegex(cutover.Failed, "could not put back"):
            cutover.Job.revert(job)
        self.assertEqual(lifted, [])

    def test_an_interrupted_bootstrap_leaves_nothing_armed(self):
        job = self.job("stop")
        mac = job.mac

        def interrupted(argv, **_kwargs):
            if "bootstrap" in argv:
                mac.attempt = unload_fails
                raise KeyboardInterrupt

        def unload_fails(argv, **_kwargs):
            raise KeyboardInterrupt  # pressed again, inside the cleanup


        mac.run, mac.attempt = interrupted, lambda _argv: None
        with self.assertRaises(KeyboardInterrupt):
            cutover.load_agent(mac, b"plist")
        self.assertFalse(mac.plist.exists() or (mac.dir / "job.json").exists())

    def test_a_stop_that_cannot_be_lifted_is_said(self):
        mac = self.job("stop", own_stop=True).mac
        mac.receipt.write_text(json.dumps({"own_stop": True}))
        mac.stop_file().parent.mkdir(parents=True, exist_ok=True)
        mac.stop_file().write_text(json.dumps({"reason": cutover.REASON}))

        def fails(argv, **_kwargs):
            raise cutover.Failed("no launchd here")

        mac.run = mac.attempt = fails
        said = io.StringIO()
        with contextlib.redirect_stderr(said):
            cutover.unload_abandoned(mac, "launchctl", ["launchctl", "bootout", "gui/1/x"])
            cutover.lift_abandoned_stop(mac)
        self.assertIn("launchctl bootout gui/1/x", said.getvalue())
        self.assertIn("orchestrator start", said.getvalue())

    def test_a_failed_revert_names_the_step_that_is_safe(self):
        for journal, said in ((False, "put back"), (True, "migrate --revert --dry-run")):
            job = self.job("revert")
            job.mac.migrated = lambda: False
            if journal:
                job.mac.journal.parent.mkdir(parents=True, exist_ok=True)
                job.mac.journal.write_text("{}")
            job.finish("revert_failed", "why")
            self.assertIn(said, job.record["next"], journal)

    def test_a_pid_now_another_users_is_no_pass(self):
        mac = self.job("drain").mac
        (mac.state() / "orchestrator").mkdir(parents=True, exist_ok=True)
        (mac.state() / "orchestrator" / "sweep.pid").write_text("1 0\n")  # launchd, root's
        self.assertEqual(mac.detached_passes(), [])

    def test_a_finished_job_keeps_its_exit_code(self):
        job = self.job("revert")
        job.record["outcome"] = "revert_failed"
        self.assertEqual(job.run(), 3)


class Killed(BaseException):
    """What a SIGKILL leaves: nothing after the command runs, no handler either."""


OLD_RELAIS = """#!/bin/sh
echo "relais $*" >> {log}
case "$*" in
  "--version")
    [ -d {state}/relais ] && [ ! -L {state}/relais ] && [ -f {state}/relais/ledger.sqlite ] || exit 1
    echo "relais 0.125.0" ;;
  "orchestrator start")
    # Started only on a home put back whole: state, settings, plugins.
    [ -d {state}/relais ] && [ ! -L {state}/relais ] && cmp -s {settings} {before} \
      && [ "$(ls {plugins})" = relais@relais-local ] || exit 1
    rm {state}/relais/orchestrator/stop.json ;;
  "install --claude --user --write")
    echo '{{"hooks": "relais hook", "written": "by the old install"}}' > {settings}
    : > {plugins}/relais@relais-local ;;
  *) exit 2 ;;
esac
"""

NEW_GREENLIFT = """#!/bin/sh
echo "greenlift $*" >> {log}
case "$*" in
  "migrate --revert --dry-run"|"coordinator stop") ;;
  "migrate --revert")
    rm {state}/relais && mv {state}/greenlift {state}/relais && rm {state}/greenlift-migrate.json ;;
  "install --claude --hooks --user --write")
    printf '{{"hooks": "%s/greenlift hook"}}\\n' {bin} > {settings}
    rm -f {plugins}/relais@relais-local
    : > {plugins}/greenlift@greenlift-local ;;
  *) exit 2 ;;
esac
"""

CLAUDE = """#!/bin/sh
echo "claude $*" >> {log}
case "$1 $2" in
  "plugin list")
    printf '['; sep=
    for f in {plugins}/*; do
      [ -e "$f" ] || continue
      printf '%s{{"id": "%s", "version": "1", "enabled": true}}' "$sep" "${{f##*/}}"; sep=,
    done
    printf ']\\n' ;;
  "plugin uninstall") rm -f {plugins}/"$3" ;;
  "plugin marketplace") ;;
  *) exit 2 ;;
esac
"""


class KilledInTheInstall(unittest.TestCase):
    """Step 7 killed inside `greenlift install`: the next start reverts to a
    home relais 0.125.0 reads, and lifts the stop only when it is the job's."""

    BEFORE = '{"hooks": "relais hook"}\n'

    def home(self, stop_reason):
        home = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, home)
        mac = cutover.Mac(home, home / "bin")
        fakes = home / "fakes"
        plugins = home / "plugins"
        for directory in (mac.bin, mac.staged, mac.claude, fakes, plugins):
            directory.mkdir(parents=True)
        self.log = home / "calls.log"
        self.log.touch()
        state = mac.old_state.parent
        paths = {name: shlex.quote(str(path)) for name, path in (
            ("log", self.log), ("state", state), ("plugins", plugins), ("bin", mac.bin),
            ("settings", mac.claude / "settings.json"), ("before", home / "before.json"))}
        for path, text in ((mac.saved_bin, OLD_RELAIS), (mac.new_bin, NEW_GREENLIFT),
                           (fakes / "claude", CLAUDE)):
            path.write_text(text.format(**paths))
            path.chmod(0o755)
        shutil.copy(mac.saved_bin, mac.old())
        (plugins / "relais@relais-local").touch()
        (mac.claude / "settings.json").write_text(self.BEFORE)
        (home / "before.json").write_text(self.BEFORE)
        # As `migrate` leaves it: greenlift's state, relais's a link to it.
        (mac.new_state / "orchestrator").mkdir(parents=True)
        (mac.new_state / "ledger.sqlite").write_text("")
        (mac.new_state / "orchestrator" / "stop.json").write_text(
            json.dumps({"reason": stop_reason}))
        mac.old_state.symlink_to(mac.new_state)
        mac.journal.write_text("{}")
        (mac.dir / "job.json").write_text('{"version": "0.126.0", "had_greenlift": false}')
        mac.receipt.write_text(json.dumps({
            "version": "0.126.0", "phase": "migrate", "outcome": None, "log": [],
            # The job stopped the fleet; in the foreign case someone replaced its stop.
            "own_stop": True,
            "before": {"grants": 1, "runs": 0}}))
        patched_env = patch.dict(
            os.environ, {"PATH": f"{fakes}{os.pathsep}{os.environ['PATH']}",
                         "HOME": str(home),
                         **{name: str(home / "leak") for name in cutover.OVERRIDES}})
        patched_env.start()
        self.addCleanup(patched_env.stop)
        # An override the job would honour must not lead out of the temporary home:
        # set above so the loop always has one to clear (patch.dict's stop restores).
        for name in cutover.OVERRIDES:
            os.environ.pop(name, None)
        return mac

    @staticmethod
    def job(mac):
        job = cutover.Job(mac)
        job.signal_loop = lambda _signum: []
        job.watch_over = lambda: None
        mac.processes = lambda: []
        return job

    def kill_in_the_install(self, mac):
        job = self.job(mac)

        def install(argv, record_session):
            cutover.Mac.install(mac, argv, record_session)
            # Killed mid-write: settings.json holds the first half of the new one.
            settings = mac.claude / "settings.json"
            written = settings.read_bytes()
            settings.write_bytes(written[:len(written) // 2])
            raise Killed()

        mac.install = install
        with self.assertRaises(Killed):
            job.swap()
        return (mac.claude / "settings.json").read_bytes()

    def revert(self, stop_reason):
        mac = self.home(stop_reason)
        half = self.kill_in_the_install(mac)
        self.assertNotEqual(half.decode(), self.BEFORE)
        # launchd starts the job again: a new process, the receipt its only memory.
        mac = cutover.Mac(mac.home, mac.bin)
        job = self.job(mac)
        said = io.StringIO()
        with contextlib.redirect_stderr(said):
            code = job.run()
        self.assertEqual(code, 1, said.getvalue())
        self.assertEqual(job.record["outcome"], "reverted", job.record.get("error"))
        self.assertTrue(mac.old_state.is_dir() and not mac.old_state.is_symlink())
        self.assertFalse(mac.new_state.exists() or mac.journal.exists())
        version = mac.attempt([mac.old(), "--version"], timeout=30)
        self.assertEqual(version.stdout, "relais 0.125.0\n")
        # A command the test does not fake acts on the temporary home, not ~/.claude.
        self.assertEqual(mac.attempt(["printenv", "HOME"], timeout=30).stdout,
                         f"{mac.home}\n")
        env = mac.attempt(["env"], timeout=30)
        self.assertEqual(env.returncode, 0, env.stderr)
        leaked = [line for line in env.stdout.splitlines() if line.split("=")[0] in cutover.OVERRIDES]
        self.assertEqual(leaked, [])
        self.assertFalse((mac.bin / "greenlift").exists())
        self.assertEqual((mac.claude / "settings.json").read_text(), self.BEFORE)
        self.assertEqual((mac.staged / "settings.json.replaced").read_bytes(), half)
        self.assertEqual(sorted(p.name for p in (mac.home / "plugins").iterdir()),
                         ["relais@relais-local"])
        return mac, self.log.read_text().splitlines()

    def test_the_jobs_own_stop_is_lifted_by_the_old_binary(self):
        mac, calls = self.revert(cutover.REASON)
        self.assertEqual(calls.count("relais orchestrator start"), 1)
        self.assertNotIn("greenlift orchestrator start", calls)
        self.assertFalse(mac.stop_file().exists())

    def test_a_stop_that_is_not_the_jobs_stays(self):
        mac, calls = self.revert("lunch")
        self.assertFalse([c for c in calls if c.endswith("orchestrator start")])
        self.assertEqual(json.loads(mac.stop_file().read_text()), {"reason": "lunch"})


class Frozen(BaseException):
    """Ends a revert where it would freeze the tick loop."""


class Install(unittest.TestCase):
    """The install's lock and session, with real processes."""

    def job(self, install="exit 0", **record):
        home = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, home)
        mac = cutover.Mac(home, home / "bin")
        for directory in (mac.bin, mac.staged):
            directory.mkdir(parents=True)
        (mac.dir / "job.json").write_text('{"version": "1", "had_greenlift": false}')
        mac.receipt.write_text(json.dumps(
            {"version": "1", "phase": "swap", "outcome": None, "log": [], **record}))
        mac.new_bin.write_text(f"#!/bin/sh\n{install}\n")
        mac.new_bin.chmod(0o755)
        job = cutover.Job(mac)
        job.poll = 0.02
        job.plugins = lambda: {}
        self.addCleanup(self.end_recorded_session, job)
        return job

    @staticmethod
    def members(job):
        session = job.record["install_session"]
        return [pid for pid, _, state, _ in job.mac.processes()
                if not state.startswith("Z") and cutover.in_session(pid, session)]

    def end_recorded_session(self, job):
        """What a failed test would leave running."""
        session = job.record.get("install_session")
        if session is not None:
            job.mac.end_session(session)

    def spawn(self, argv, **options):
        """A process in a session of its own, ended with the test."""
        process = subprocess.Popen(argv, start_new_session=True, **options)

        def end():
            # macOS answers EPERM for a group that holds only zombies.
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.killpg(process.pid, signal.SIGKILL)
            process.wait(timeout=30)
            if process.stdout:
                process.stdout.close()

        self.addCleanup(end)
        return process

    def recorded_bystander(self, job):
        """An unrelated session that reused the recorded number."""
        bystander = self.spawn(["sleep", "60"])
        job.record["install_session"] = bystander.pid
        # `spawn` ends it: the session cleanup must not race it to the reap.
        self.addCleanup(job.record.pop, "install_session")
        return bystander

    def holder(self, mac, argv, **options):
        """`argv`, holding install.lock as an orphaned install does."""
        with open(mac.install_lock, "ab") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return self.spawn(argv, pass_fds=(lock.fileno(),), **options)

    def test_the_install_never_runs_when_its_session_cannot_be_saved(self):
        job = self.job("touch ran")
        save = job.save

        def full_disk():
            if "install_session" in job.record:
                raise OSError("disk full")
            save()

        job.save = full_disk
        with self.assertRaisesRegex(OSError, "disk full"):
            job.swap()
        self.assertFalse((job.mac.staged / "ran").exists())
        self.assertFalse(job.mac.install_running())

    def test_a_step_timeout_leaves_no_process_of_the_session(self):
        # The grandchild leads its own group, as a `claude` step does.
        python = shlex.quote(sys.executable)
        job = self.job(f"{python} -c 'import os, time; os.setpgrp(); "
                       "open(\"grandchild\", \"w\").close(); time.sleep(60)' &\nsleep 60")
        # Room for a shell and a Python to start on a loaded host.
        with patch.object(cutover, "STEP_TIMEOUT_SECS", 15), \
                self.assertRaisesRegex(cutover.Failed, "did not end within"):
            job.swap()
        self.assertTrue((job.mac.staged / "grandchild").exists())
        self.assertEqual(self.members(job), [])
        self.assertFalse(job.mac.install_running())

    def test_a_refused_install_leaves_no_process_of_the_session(self):
        job = self.job("sleep 60 &\necho boom >&2\nexit 1")
        with self.assertRaisesRegex(cutover.Failed, "install exited 1: boom"):
            job.swap()
        self.assertEqual(self.members(job), [])
        self.assertFalse(job.mac.install_running())
        for name in ("install.out", "install.err"):
            self.assertEqual((job.mac.dir / name).stat().st_mode & 0o777, 0o600, name)

    def test_an_install_is_refused_while_the_lock_is_held(self):
        job = self.job("touch ran")
        self.holder(job.mac, ["sleep", "60"])
        with self.assertRaisesRegex(cutover.Failed, "install.lock"):
            job.swap()
        self.assertFalse((job.mac.staged / "ran").exists())

    def test_the_revert_waits_for_what_a_returned_install_left(self):
        job = self.job("(while [ ! -e release ]; do sleep 0.02; done) &\nexit 0",
                       settings_write="started", settings_after=None)
        job.mac.install([job.mac.new_bin], job.record_install_session)
        self.assertTrue(job.mac.install_running())
        note, held_at_freeze = job.note, []

        def release_once_waiting(detail):
            note(detail)
            if "waits for the install" in detail:
                (job.mac.staged / "release").touch()

        def freeze(_binary):
            held_at_freeze.append(job.mac.install_running())
            raise Frozen()

        job.note, job.freeze_for_revert = release_once_waiting, freeze
        with self.assertRaises(Frozen):
            job.revert()
        self.assertEqual(held_at_freeze, [False])
        self.assertIn("the install has ended", [e["detail"] for e in job.record["log"]])

    def test_a_free_lock_signals_nothing(self):
        job = self.job(settings_write="started")
        bystander = self.recorded_bystander(job)
        job.mac.install_lock.touch()
        with patch.object(cutover.os, "kill") as kill:
            job.await_install()
        kill.assert_not_called()
        self.assertIsNone(bystander.poll())
        self.assertEqual(job.record["log"], [])

    def test_a_holder_outside_the_recorded_session_is_killed_alone(self):
        job = self.job()
        bystander = self.recorded_bystander(job)
        holder = self.holder(job.mac, ["sleep", "60"])
        began = time.monotonic()
        with patch.object(cutover, "STEP_TIMEOUT_SECS", 0.3):
            job.await_install()
        self.assertGreaterEqual(time.monotonic() - began, 0.3)
        self.assertEqual(holder.wait(timeout=30), -signal.SIGKILL)
        self.assertIsNone(bystander.poll())
        self.assertEqual(len(job.record["log"]), 3)

    def test_a_holder_in_the_recorded_session_ends_the_whole_session(self):
        job = self.job()
        # The leader holds the lock; its child, in the same session, does not.
        leader = self.holder(job.mac, [sys.executable, "-c",
                             "import subprocess, time; subprocess.Popen(['sleep', '60']); "
                             "print('up', flush=True); time.sleep(60)"],
                             stdout=subprocess.PIPE)
        self.assertEqual(leader.stdout.readline(), b"up\n")
        job.record["install_session"] = leader.pid
        self.assertEqual(len(self.members(job)), 2)
        with patch.object(cutover, "STEP_TIMEOUT_SECS", 0):
            job.await_install()
        self.assertEqual(self.members(job), [])

    def test_a_signal_is_honoured_while_the_revert_waits(self):
        job = self.job()
        holder = self.holder(job.mac, ["sleep", "60"])
        job.stopping = True
        with self.assertRaises(cutover.Interrupted):
            job.await_install()
        self.assertIsNone(holder.poll())

    def test_a_lock_that_stays_held_names_the_kill_first(self):
        job = self.job(settings_write="started")
        self.holder(job.mac, ["sleep", "60"])
        job.end_install = lambda: None
        with patch.object(cutover, "STEP_TIMEOUT_SECS", 0), \
                patch.object(cutover, "KILLED_WAIT_SECS", 0), \
                self.assertRaisesRegex(cutover.Failed, "still held"):
            job.await_install()
        job.finish("revert_failed", "why")
        self.assertTrue(job.record["next"].startswith("first `kill -9 $(/usr/sbin/lsof -t "))


# `fault NAME` runs what a test put in `faults/NAME`: the shell that runs it is
# the command the job started, so `$$` is the command and `$PPID` the job.
FAULT = """#!/bin/sh
fault() {{ if [ -f {faults}/"$1" ]; then . {faults}/"$1"; fi; }}
"""

DRAINED_RELAIS = FAULT + """case "$1 $2" in
  "orchestrator stop")
    fault stop
    printf '{{"reason": "%s"}}' "$4" > {state}/relais/orchestrator/stop.json ;;
  "orchestrator start") rm -f {state}/relais/orchestrator/stop.json ;;
  "slots --once")
    fault slots
    printf 'ticket sessions: 0 of 5 running\\nevent runs: 0 of 5 running\\n' ;;
  "doctor --json")
    printf '{{"findings": [{{"component": "machine.toml", "detail": "1 repository grant"}}]}}\\n'
    fault doctor
    exit 1 ;;
  *) exit 2 ;;
esac
"""

IDLE_GREENLIFT = FAULT + """case "$*" in
  "migrate --dry-run") fault dry-run ;;
  "migrate") ;;
  *) exit 2 ;;
esac
"""

PS = FAULT + """fault ps
exec /bin/ps "$@"
"""

LOGOUT = 'kill -TERM "$PPID"\nkill -TERM $$\n'


class Clock:
    """`time` as the job sees it: a sleep moves it, and nothing waits."""

    strftime, gmtime = staticmethod(time.strftime), staticmethod(time.gmtime)

    def __init__(self):
        self.now = 1000.0
        self.on_sleep = lambda: None

    def time(self):
        return self.now

    monotonic = time

    def sleep(self, seconds):
        self.now += seconds
        self.on_sleep()


class Logout(unittest.TestCase):
    """Commands that die of a signal before the switch, through the real `Mac`
    methods and the real `drain`."""

    def setUp(self):
        self.home = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.home)
        self.mac = mac = cutover.Mac(self.home, self.home / "bin")
        self.faults = self.home / "faults"
        fakes = self.home / "fakes"
        for directory in (mac.bin, mac.staged, self.faults, fakes, mac.plist.parent,
                          mac.old_state / "orchestrator"):
            directory.mkdir(parents=True)
        paths = {"faults": shlex.quote(str(self.faults)),
                 "state": shlex.quote(str(mac.old_state.parent))}
        for path, text in ((mac.old(), DRAINED_RELAIS), (mac.new_bin, IDLE_GREENLIFT),
                           (fakes / "ps", PS)):
            path.write_text(text.format(**paths))
            path.chmod(0o755)
        (mac.dir / "job.json").write_text('{"version": "1", "had_greenlift": false}')
        mac.plist.write_text("armed")
        self.clock = Clock()
        clocked = patch.object(cutover, "time", self.clock)
        clocked.start()
        self.addCleanup(clocked.stop)
        environment = patch.dict(os.environ, {
            "PATH": f"{fakes}{os.pathsep}{os.environ['PATH']}",
            "GREENLIFT_CUTOVER_POLL_SECS": "60", "GREENLIFT_CUTOVER_WALL_SECS": "3600",
            "GREENLIFT_CUTOVER_FAULT": ""})
        environment.start()
        self.addCleanup(environment.stop)
        for signum in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            self.addCleanup(signal.signal, signum, signal.getsignal(signum))

    def fault(self, name, script):
        (self.faults / name).write_text(script)

    def once(self, name, script):
        self.fault(name, f'rm {shlex.quote(str(self.faults / name))}\n{script}')

    def nth_dry_run(self, number):
        """The drain runs the first, `clear` the second, `migrate` the third."""
        count = shlex.quote(str(self.home / "dry-runs"))
        self.fault("dry-run", f'echo >> {count}\n'
                   f'if [ "$(wc -l < {count})" -eq {number} ]; then kill -TERM $$; fi\n')

    def run_job(self, revert=None):
        """`run`, with its signal handlers; only what follows `migrate` is faked."""
        job = cutover.Job(self.mac)
        job.watch_over = lambda: None
        job.swap = job.verify = job.start = lambda: None
        self.reverts = []
        job.revert = revert or (lambda: self.reverts.append(job.record["phase"]))
        with patch.object(cutover, "Job", lambda _mac: job), \
                contextlib.redirect_stderr(io.StringIO()):
            code = cutover.run(self.mac)
        return code, job.record

    def lines(self, record, part):
        return [f"{e['phase']}: {e['detail']}" for e in record["log"] if part in e["detail"]]

    def drains(self, record):
        return len([e for e in record["log"]
                    if (e["phase"], e["detail"]) == ("drain", "started")])

    def assert_resumes(self, code, record, phase):
        self.assertEqual((code, record["outcome"], record["phase"]), (1, None, phase), record)
        self.assertTrue(self.mac.plist.exists())
        self.assertEqual(json.loads(self.mac.receipt.read_text())["phase"], phase)

    def test_only_the_four_signals_are_signalled_and_never_by_attempt(self):
        signal.signal(signal.SIGINT, signal.default_int_handler)  # not ignored in the child
        for name in ("TERM", "HUP", "INT", "KILL"):
            self.fault("slots", f"kill -{name} $$\n")
            argv = [self.mac.old(), "slots", "--once"]
            with self.assertRaisesRegex(cutover.Signalled, f"killed by SIG{name}"):
                self.mac.run(argv)
            self.assertEqual(self.mac.attempt(argv).returncode, -getattr(signal, f"SIG{name}"))
        self.fault("slots", "kill -USR1 $$\n")
        with self.assertRaises(cutover.Failed) as failed:
            self.mac.run(argv)
        self.assertNotIsInstance(failed.exception, cutover.Signalled)

    def test_a_job_signalled_with_its_command_keeps_its_plist_and_phase(self):
        self.fault("slots", LOGOUT)
        code, record = self.run_job()
        self.assert_resumes(code, record, "drain")
        self.assertEqual(len(self.lines(record, "interrupted: `")), 1, record["log"])
        self.assertEqual(len(self.lines(record, "the next login picks the job up")), 1)

    def test_a_job_signal_during_the_retry_wait_keeps_plist_and_phase(self):
        self.once("slots", "kill -TERM $$\n")
        self.clock.on_sleep = lambda: os.kill(os.getpid(), signal.SIGTERM)
        # The wall passed during the same wait: the signal still wins.
        os.environ["GREENLIFT_CUTOVER_WALL_SECS"] = "1"
        code, record = self.run_job()
        self.assert_resumes(code, record, "drain")
        self.assertEqual(self.clock.now, 1001)  # not the whole 60 s poll

    def test_a_job_signal_while_the_drain_waits_is_acted_on_within_a_second(self):
        self.fault("slots", "echo 'ticket sessions: 1 of 5 running'\nexit 0\n")
        self.clock.on_sleep = lambda: os.kill(os.getpid(), signal.SIGTERM)
        code, record = self.run_job()
        self.assert_resumes(code, record, "drain")
        self.assertEqual(self.clock.now, 1001)

    def test_a_signalled_job_resumes_when_its_command_exits_non_zero(self):
        self.fault("slots", 'kill -TERM "$PPID"\nexit 1\n')
        code, record = self.run_job()
        self.assert_resumes(code, record, "drain")

    def test_a_lone_killed_command_is_tried_again(self):
        self.once("slots", "kill -TERM $$\n")
        code, record = self.run_job()
        self.assertEqual((code, record["outcome"]), (0, "switched"), record.get("error"))
        self.assertEqual(self.drains(record), 2)
        said = self.lines(record, "slots --once` was killed by SIGTERM; draining again in 60 s")
        self.assertEqual(len(said), 1, record["log"])

    def test_a_doctor_killed_in_freeze_is_tried_again(self):
        self.once("doctor", "kill -KILL $$\n")  # after its whole report
        code, record = self.run_job()
        self.assertEqual((code, record["outcome"]), (0, "switched"), record.get("error"))
        self.assertEqual(self.drains(record), 2)
        self.assertTrue(self.lines(record, "doctor --json` was killed by SIGKILL")[0]
                        .startswith("freeze: "))

    def test_a_command_that_always_dies_ends_at_the_wall(self):
        self.fault("slots", "kill -TERM $$\n")
        os.environ["GREENLIFT_CUTOVER_WALL_SECS"] = "0"
        code, record = self.run_job()
        self.assertEqual((code, record["outcome"]), (1, "drain_timeout"), record.get("error"))
        self.assertFalse(self.mac.plist.exists())

    def test_a_stop_that_always_dies_ends_at_the_wall(self):
        self.fault("stop", "kill -HUP $$\n")
        os.environ["GREENLIFT_CUTOVER_WALL_SECS"] = "150"
        code, record = self.run_job()
        self.assertEqual((code, record["outcome"]), (1, "drain_timeout"), record.get("error"))
        self.assertEqual(len(self.lines(record, "draining again")), 3)

    def test_a_freeze_command_that_always_dies_ends_at_the_wall(self):
        self.fault("doctor", "kill -KILL $$\n")
        os.environ["GREENLIFT_CUTOVER_WALL_SECS"] = "150"
        code, record = self.run_job()
        self.assertEqual((code, record["outcome"]), (1, "drain_timeout"), record.get("error"))
        said = self.lines(record, "draining again")
        self.assertEqual([line.split(":")[0] for line in said], ["freeze"] * 3)
        self.assertFalse(self.mac.plist.exists())

    def test_a_failed_thaw_is_made_again_by_the_next_drain(self):
        broken = shlex.quote(str(self.faults / "ps"))
        self.once("slots", f"printf 'rm %s\\nexit 1\\n' {broken} > {broken}\nkill -TERM $$\n")
        with patch.object(cutover.Job, "thaw", autospec=True,
                          side_effect=cutover.Job.thaw) as thaw:
            code, record = self.run_job()
            job_thaws = thaw.call_count
        self.assertEqual((code, record["outcome"]), (0, "switched"), record.get("error"))
        self.assertEqual(len(self.lines(record, "the thaw failed")), 1, record["log"])
        # `run`'s first and last, the retry's, and the one the drain owed.
        self.assertEqual(job_thaws, 4)

    def test_a_thaw_that_keeps_failing_still_ends_the_job(self):
        broken = shlex.quote(str(self.faults / "ps"))
        self.fault("slots", f"echo 'exit 1' > {broken}\nkill -TERM $$\n")
        os.environ["GREENLIFT_CUTOVER_WALL_SECS"] = "0"
        code, record = self.run_job()
        self.assertEqual((code, record["outcome"]), (1, "drain_timeout"), record.get("error"))
        self.assertFalse(self.mac.plist.exists())
        self.assertIn("the tick loop may still be stopped", record["summary"])
        self.assertRegex(record["next"], r"^first `/usr/bin/pkill -CONT -f tick-loop`, then: .* arm$")

    def test_a_cancel_during_a_stop_that_always_dies_is_heeded(self):
        cancel = shlex.quote(str(self.mac.dir / "cancel"))
        self.fault("stop", f"touch {cancel}\nkill -TERM $$\n")
        code, record = self.run_job()
        self.assertEqual((code, record["outcome"]), (1, "cancelled"), record.get("error"))

    def test_a_dry_run_killed_past_the_freeze_reverts_without_a_second_drain(self):
        for number, phase in ((2, "clear"), (3, "migrate")):
            with self.subTest(phase):
                self.mac.receipt.unlink(missing_ok=True)
                (self.home / "dry-runs").unlink(missing_ok=True)
                self.mac.plist.write_text("armed")
                self.nth_dry_run(number)
                code, record = self.run_job()
                self.assertEqual((code, record["outcome"], record.get("failed_in")),
                                 (1, "reverted", phase), record.get("error"))
                self.assertEqual((self.reverts, self.drains(record)), ([phase], 1))

    def test_a_thaw_that_fails_after_a_failed_revert_still_ends_the_job(self):
        self.nth_dry_run(2)

        def revert():
            self.fault("ps", "exit 1\n")
            raise cutover.Failed("the revert broke")

        code, record = self.run_job(revert)
        self.assertEqual((code, record["outcome"]), (3, "revert_failed"), record["log"])
        self.assertIn("the revert broke", record["error"])
        self.assertTrue(self.lines(record, "the thaw failed"), record["log"])

    def test_a_cancel_is_heeded_between_retries(self):
        cancel = shlex.quote(str(self.mac.dir / "cancel"))
        self.fault("slots", f"touch {cancel}\nkill -TERM $$\n")
        code, record = self.run_job()
        self.assertEqual((code, record["outcome"]), (1, "cancelled"), record.get("error"))

    def test_an_ordinary_exit_143_is_still_a_failure(self):
        self.fault("slots", "exit 143\n")
        code, record = self.run_job()
        self.assertEqual((code, record["outcome"]), (1, "failed"))
        self.assertIn("exited 143", record["error"])

    def test_a_thaw_that_fails_after_the_job_signal_keeps_the_plist(self):
        broken = shlex.quote(str(self.faults / "ps"))
        self.fault("slots", f"echo 'exit 1' > {broken}\n{LOGOUT}")
        code, record = self.run_job()
        self.assert_resumes(code, record, "drain")
        self.assertTrue(self.lines(record, "the thaw failed"), record["log"])


class Plist(unittest.TestCase):
    def test_the_system_python_runs_the_staged_copy_once_per_login(self):
        plist = plistlib.loads(cutover.render_plist(
            cutover.PYTHON, "/h/dir/greenlift-cutover.py", "/h", "/bin", {}))
        self.assertEqual(plist["ProgramArguments"],
                         ["/usr/bin/python3", "-I", "/h/dir/greenlift-cutover.py", "run"])
        self.assertTrue(plist["RunAtLoad"] and plist["AbandonProcessGroup"])
        self.assertNotIn("KeepAlive", plist)
        self.assertEqual(plist["StandardErrorPath"], "/h/dir/job.log")


if __name__ == "__main__":
    unittest.main()
