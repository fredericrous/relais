#!/usr/bin/env python3
"""The pure rules of greenlift-cutover.py, with no Mac, release or fleet: what
counts as drained, whose a stop is, and what the plist runs. The job end to end
is scripts/greenlift_cutover_scratch.py, run by hand on macOS."""
import contextlib
import importlib.util
import io
import json
import plistlib
import shutil
import tempfile
import unittest
from pathlib import Path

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
