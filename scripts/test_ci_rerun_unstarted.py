#!/usr/bin/env python3
"""Tests for ci-rerun-unstarted.sh (stdlib and jq only, deterministic): a
fake `gh` serves one recorded state per attempt and counts the re-runs."""

import json
import os
import subprocess
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "ci-rerun-unstarted.sh")
NO_RUNNER = "The job was not acquired by Runner of type hosted even after multiple attempts"
SUPERSEDED = "Canceling since a higher priority waiting request for ci-refs/pull/7/merge exists"

FAKE_GH = """#!/usr/bin/env python3
import json, os, subprocess, sys
root = os.path.dirname(os.path.abspath(__file__))
state = json.load(open(os.path.join(root, "state.json")))
count = os.path.join(root, "reruns")
done = int(open(count).read()) if os.path.exists(count) else 0
args = sys.argv[1:]
if args[:2] == ["run", "rerun"]:
    assert "--failed" in args, args
    open(count, "w").write(str(done + 1))
    sys.exit(0)
assert args[0] == "api", args
path = next(a for a in args[1:] if a.startswith("repos/"))
attempt = state["attempts"][min(done, len(state["attempts"]) - 1)]
if path.endswith("/annotations"):
    job = attempt["jobs"][int(path.split("/")[-2])]
    body = [{"message": m} for m in job["notes"]]
elif "/jobs" in path:
    body = {"jobs": [dict(j, id=i, steps=[{}] * j["steps"]) for i, j in enumerate(attempt["jobs"])]}
elif "/workflows/77/runs" in path:
    assert "event=" + state["event"] in path and "branch=feat/x" in path, path
    body = {"workflow_runs": [{"id": state.get("newest", 42)}]}
elif path.endswith("/pulls"):
    assert "head=someone:feat/x" in args, args
    body = [{"head": {"sha": state["pr_head"]}}] if state["pr_head"] else []
else:
    if state.get("unreadable"):
        sys.exit("HTTP 502")
    bad = any(j["conclusion"] not in ("success", "skipped") for j in attempt["jobs"])
    body = {"status": "completed", "conclusion": "failure" if bad else "success",
            "run_attempt": done + 1, "workflow_id": 77, "event": state["event"], "head_sha": "abc",
            "head_repository": {"owner": {"login": "someone"}}, "head_branch": "feat/x"}
jq = args[args.index("--jq") + 1]
sys.exit(subprocess.run(["jq", "-r", jq], input=json.dumps(body), text=True).returncode)
"""


def job(name, conclusion="success", steps=9, notes=()):
    return {"name": name, "conclusion": conclusion, "steps": steps, "notes": list(notes)}


PASSED = job("test (ubuntu-latest)")
MAC_PASSED = job("test (macos-15-intel)")
MAC_UNSTARTED = job("test (macos-15-intel)", "cancelled", 0, [NO_RUNNER])


class RerunUnstarted(unittest.TestCase):
    def watch(self, *attempts, event="push", pr_head="abc", latest_only="false",
              **extra):
        with tempfile.TemporaryDirectory() as tmp:
            gh = os.path.join(tmp, "gh")
            with open(gh, "w") as f:
                f.write(FAKE_GH)
            os.chmod(gh, 0o755)
            with open(os.path.join(tmp, "state.json"), "w") as f:
                json.dump({"attempts": [{"jobs": a} for a in attempts], "event": event,
                           "pr_head": pr_head, **extra}, f)
            env = dict(os.environ, PATH=tmp + os.pathsep + os.environ["PATH"],
                       GITHUB_REPOSITORY="o/r", POLL_SECONDS="0", MAX_ATTEMPTS="3",
                       LATEST_ONLY=latest_only)
            out = subprocess.run(["sh", SCRIPT, "42"], env=env, capture_output=True,
                                 text=True, timeout=60)
            reruns = 0
            count = os.path.join(tmp, "reruns")
            if os.path.exists(count):
                with open(count) as f:
                    reruns = int(f.read())
        return out, reruns

    def test_an_unstarted_job_is_rerun_until_it_gets_a_runner(self):
        out, reruns = self.watch([PASSED, MAC_UNSTARTED], [PASSED, MAC_UNSTARTED],
                                 [PASSED, MAC_PASSED])
        self.assertEqual((out.returncode, reruns), (0, 2), out.stderr)
        self.assertIn("passed on attempt 3", out.stdout)

    def test_it_stops_at_the_cap_and_warns(self):
        out, reruns = self.watch([MAC_UNSTARTED])
        self.assertEqual((out.returncode, reruns), (0, 2), out.stderr)
        self.assertIn("::warning::no runner after 3 attempts: [test (macos-15-intel)]", out.stdout)

    def test_a_red_test_is_never_rerun(self):
        red = job("test (ubuntu-latest)", "failure")
        for jobs in ([red, MAC_PASSED], [red, MAC_UNSTARTED]):
            out, reruns = self.watch(jobs)
            self.assertEqual((out.returncode, reruns), (0, 0), out.stderr)

    def test_a_red_test_after_a_rerun_ends_it(self):
        out, reruns = self.watch([MAC_UNSTARTED], [job("test (macos-15-intel)", "failure")])
        self.assertEqual((out.returncode, reruns), (0, 1), out.stderr)

    def test_an_advisory_failure_does_not_hold_the_rerun(self):
        audit = job("make audit (advisory, non-blocking)", "failure")
        _, reruns = self.watch([audit, MAC_UNSTARTED], [audit, MAC_PASSED])
        self.assertEqual(reruns, 1)

    def test_a_run_cancelled_by_a_person_or_a_newer_push_is_left_alone(self):
        for notes in ([], [SUPERSEDED]):
            out, reruns = self.watch([job("test (macos-15-intel)", "cancelled", 0, notes)])
            self.assertEqual((out.returncode, reruns), (0, 0), out.stderr)

    def test_an_old_or_closed_pull_request_is_left_alone(self):
        for head in ("newer", None):
            out, reruns = self.watch([MAC_UNSTARTED], event="pull_request", pr_head=head)
            self.assertEqual((out.returncode, reruns), (0, 0), out.stderr)
            self.assertIn("newer head", out.stdout)

    def test_a_current_pull_request_is_rerun(self):
        _, reruns = self.watch([MAC_UNSTARTED], [MAC_PASSED], event="pull_request")
        self.assertEqual(reruns, 1)

    def test_latest_only_leaves_a_run_with_a_newer_one_alone(self):
        for latest_only, newest, expected in (("true", 43, 0), ("true", 42, 1), ("false", 43, 1)):
            out, reruns = self.watch([MAC_UNSTARTED], [MAC_PASSED], latest_only=latest_only,
                                     newest=newest)
            self.assertEqual((out.returncode, reruns), (0, expected), out.stderr)

    def test_an_unreadable_run_fails_loudly(self):
        out, reruns = self.watch([MAC_UNSTARTED], unreadable=True)
        self.assertEqual((out.returncode, reruns), (1, 0))
        self.assertIn("HTTP 502", out.stderr)


if __name__ == "__main__":
    unittest.main()
