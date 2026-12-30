#!/usr/bin/env python3
"""The pure rules of greenlift-cutover.py, with no Mac, release or fleet: what
counts as drained, whose a stop is, and what the plist runs. The job end to end
is scripts/greenlift_cutover_scratch.py, run by hand on macOS."""
import importlib.util
import json
import plistlib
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


class Plist(unittest.TestCase):
    def test_the_system_python_runs_the_staged_copy_once_per_login(self):
        plist = plistlib.loads(cutover.render_plist(
            cutover.PYTHON, "/h/dir/greenlift-cutover.py", "/h", "/bin", {}))
        self.assertEqual(plist["ProgramArguments"],
                         ["/usr/bin/python3", "-I", "/h/dir/greenlift-cutover.py", "run"])
        self.assertTrue(plist["RunAtLoad"] and plist["AbandonProcessGroup"])
        self.assertNotIn("KeepAlive", plist)
        self.assertEqual(plist["StandardErrorPath"], "/h/dir/job.log")


class Source(unittest.TestCase):
    def test_the_job_never_opens_machine_toml_or_grants_trust(self):
        source = (Path(__file__).resolve().parent / "greenlift-cutover.py").read_text()
        self.assertNotIn('"machine.toml"', source.split("def finding_text")[0])
        for line in source.splitlines():
            if "machine.toml" in line:
                self.assertNotIn("open(", line)
                self.assertNotIn("read_", line)
        self.assertNotIn('"trust"', source)


if __name__ == "__main__":
    unittest.main()
