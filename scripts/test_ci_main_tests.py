#!/usr/bin/env python3
"""Tests for the composite action .github/actions/main-tests (stdlib, bash and
node only, deterministic): the run scripts are cut out of action.yaml and run
with bash, on fixture legs, with a fake `curl` for the post."""

import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ACTION = os.path.join(HERE, os.pardir, ".github", "actions", "main-tests")
JOIN = os.path.join(ACTION, "join.py")
RUN_URL = "https://forge.example/o/r/actions/runs/7"
SHA_1 = "1111111aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
SHA_2 = "2222222bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"

FAKE_CURL = """#!/usr/bin/env python3
import json, os, sys
root = os.path.dirname(os.path.abspath(__file__))
args = sys.argv[1:]
body = open(args[args.index("--data") + 1][1:], encoding="utf-8").read()
with open(os.path.join(root, "sent.json"), "w") as f:
    json.dump({"args": args, "stdin": sys.stdin.read(), "body": json.loads(body)}, f)
open(args[args.index("-o") + 1], "w").write("{}")
sys.stdout.write(os.environ.get("FAKE_CODE", "201"))
"""


def action_steps():
    """The steps of action.yaml, cut out textually: their text, id, `if`,
    continue-on-error and run script."""
    with open(os.path.join(ACTION, "action.yaml"), encoding="utf-8") as f:
        text = f.read()
    body = text.split("\n  steps:\n", 1)[1]
    steps = []
    for chunk in re.split(r"(?m)^    - ", body)[1:]:
        chunk = "      " + chunk
        ident = re.search(r"(?m)^      id: (\S+)$", chunk)
        condition = re.search(r"(?m)^      if: (.+)$", chunk)
        run = None
        if "\n      run: |\n" in chunk:
            lines = []
            for line in chunk.split("\n      run: |\n", 1)[1].split("\n"):
                if line and not line.startswith(" " * 8):
                    break
                lines.append(line[8:])
            run = "\n".join(lines).rstrip() + "\n"
        steps.append({"id": ident and ident.group(1), "if": condition and condition.group(1),
                      "continues_on_error": "\n      continue-on-error: true\n" in chunk,
                      "run": run, "text": chunk})
    return steps


STEPS = action_steps()
SCRIPTS = {s["id"] or "post": s["run"] for s in STEPS if s["run"]}


class Workspace(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = os.path.realpath(temporary.name)

    def path(self, *parts):
        return os.path.join(self.root, *parts)

    def write(self, name, content):
        os.makedirs(os.path.dirname(self.path(name)), exist_ok=True)
        with open(self.path(name), "wb") as f:
            f.write(content.encode() if isinstance(content, str) else content)

    def read(self, name):
        with open(self.path(name), "rb") as f:
            return f.read().decode("utf-8")

    def leg(self, name, tests="success", job="success", failing=None, **files):
        directory = f".ci/legs/main-tests-{name}"
        os.makedirs(self.path(directory), exist_ok=True)
        if tests is not None:
            self.write(f"{directory}/result", f"tests={tests}\njob={job}\n")
        if failing is not None:
            self.write(f"{directory}/failing.txt", "".join(i + "\n" for i in failing))
        names = {"log": "test.log", "report": "test-report.json"}
        for key, content in files.items():
            self.write(f"{directory}/{names[key]}", content)

    def env(self, **extra):
        env = dict(os.environ, GITHUB_ACTION_PATH=ACTION,
                   GITHUB_OUTPUT=self.path("output"),
                   GITHUB_STEP_SUMMARY=self.path("summary"))
        env.update(extra)
        return env

    def run_step(self, name, **extra):
        # GitHub's own `shell: bash` invocation.
        command = ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", SCRIPTS[name]]
        return subprocess.run(command, cwd=self.root, env=self.env(**extra),
                              capture_output=True, text=True, timeout=60)

    def output(self, key):
        values = [line.split("=", 1)[1] for line in self.read("output").splitlines()
                  if line.startswith(key + "=")]
        return values[-1]


class JoinRules(Workspace):
    def join(self, results, legs):
        jobs = json.dumps({name: {"result": result} for name, result in results.items()})
        done = subprocess.run([sys.executable, JOIN], cwd=self.root,
                              env=self.env(JOBS=jobs, LEGS=legs),
                              capture_output=True, text=True, timeout=60)
        self.assertEqual(done.returncode, 0, done.stderr)
        return self.read(".ci/failing.txt").splitlines(), self.output("outcome")

    def test_failing_ids_are_prefixed_with_the_leg(self):
        self.leg("rust", "failure", "failure", ["a::one", "a::two"])
        self.assertEqual(self.join({"rust": "failure"}, "rust"),
                         (["rust:a::one", "rust:a::two"], "failure"))

    def test_tests_failed_and_none_named(self):
        self.leg("rust", "failure", "failure")
        self.assertEqual(self.join({"rust": "failure"}, "rust"),
                         (["rust: tests failed, none named"], "cancelled"))

    def test_another_step_failed(self):
        self.leg("rust", "success", "failure")
        self.assertEqual(self.join({"rust": "failure"}, "rust"),
                         (["rust: a step besides the tests failed"], "failure"))

    def test_cancelled_skipped_or_without_a_result_is_no_report(self):
        self.leg("rust-a", "cancelled", "cancelled")
        self.leg("rust-b", "skipped", "failure")
        self.leg("rust-c", tests=None)
        self.assertEqual(self.join({"rust": "failure"}, "rust-a rust-b rust-c"),
                         ([f"rust-{x}: no report" for x in "abc"], "cancelled"))

    def test_a_leg_cancelled_after_some_tests_failed_is_incomplete(self):
        self.leg("rust", "failure", "cancelled", ["a::one"])
        self.assertEqual(self.join({"rust": "cancelled"}, "rust"),
                         (["rust:a::one"], "cancelled"))

    def test_ids_without_a_result_file_are_incomplete(self):
        self.leg("rust", tests=None, failing=["a::one"])
        self.assertEqual(self.join({"rust": "failure"}, "rust"),
                         (["rust:a::one"], "cancelled"))

    def test_a_leg_cancelled_after_its_tests_passed_is_no_report(self):
        self.leg("rust", "success", "cancelled")
        self.assertEqual(self.join({"rust": "cancelled"}, "rust"),
                         (["rust: no report"], "cancelled"))

    def test_a_result_that_is_not_an_outcome_is_no_report(self):
        for tests, job in (("success", ""), ("", "success"), ("passed", "success")):
            with self.subTest(tests=tests, job=job):
                self.leg("rust", tests, job)
                self.assertEqual(self.join({"rust": "failure"}, "rust"),
                                 (["rust: no report"], "cancelled"))

    def test_a_leg_missing_from_the_artifacts(self):
        self.leg("rust-linux")
        self.assertEqual(self.join({"rust": "success"}, "rust-linux\n rust-macos-15-intel"),
                         (["rust-macos-15-intel: no report"], "cancelled"))

    def test_a_failed_job_without_a_leg_line(self):
        self.leg("rust")
        self.assertEqual(self.join({"rust": "failure", "lint": "failure"}, "rust"),
                         (["rust: failure", "lint: failure"], "failure"))

    def test_a_job_that_did_not_fail_nor_succeed_cancels(self):
        for result in ("cancelled", "skipped"):
            with self.subTest(result):
                self.leg("rust")
                self.assertEqual(self.join({"rust": "success", "web": result}, "rust"),
                                 ([f"web: {result}"], "cancelled"))

    def test_a_leg_belongs_to_the_longest_job_id(self):
        self.leg("rust-lint-linux", "success", "failure")
        self.leg("rust")
        lines, _ = self.join({"rust": "failure", "rust-lint": "failure"},
                             "rust rust-lint-linux")
        self.assertEqual(lines, ["rust-lint-linux: a step besides the tests failed",
                                 "rust: failure"])

    def test_all_green(self):
        self.leg("rust")
        self.assertEqual(self.join({"rust": "success", "mode": "success"}, "rust"),
                         ([], "success"))

    def test_two_legs_failing_the_same_test(self):
        for name in ("rust-linux", "rust-mac"):
            self.leg(name, "failure", "failure", ["a::one"])
        self.assertEqual(self.join({"rust": "failure"}, "rust-linux rust-mac"),
                         (["rust-linux:a::one", "rust-mac:a::one"], "failure"))

    def test_long_ids_stay_distinct_and_fit(self):
        start, end = "crate::" + "é" * 40, "é" * 60 + "::ends"
        ids = [start + "one" + end, start + "two" + end]
        self.leg("rust", "failure", "failure", ids)
        lines, _ = self.join({"rust": "failure"}, "rust")
        self.assertEqual(len(set(lines)), 2)
        for test, line in zip(ids, lines):
            digest = hashlib.sha256(f"rust:{test}".encode()).hexdigest()[:8]
            self.assertTrue(line.startswith(f"rust:{digest}…"), line)
            self.assertTrue(test.endswith(line.split("…", 1)[1]), line)
            # The longest tail: one more 2-byte character would not fit.
            self.assertIn(len(line.encode()), (99, 100))
        summary = self.read("summary")
        for test in ids:
            self.assertIn("rust:" + test, summary)

    def test_an_id_of_exactly_100_bytes_is_kept(self):
        test = "x" * 95
        self.leg("rust", "failure", "failure", [test])
        self.assertEqual(self.join({"rust": "failure"}, "rust")[0], ["rust:" + test])

    def test_bytes_that_are_not_utf8(self):
        self.leg("rust", "failure", "failure")
        self.write(".ci/legs/main-tests-rust/failing.txt", b"bad\xff\xfeid\r\n")
        self.assertEqual(self.join({"rust": "failure"}, "rust")[0],
                         ["rust:bad\ufffd\ufffdid"])

    def test_bad_input_exits_1_and_usage_exits_2(self):
        good = json.dumps({"rust": {"result": "success"}})
        cases = [("not json", "rust", [], 1), ("[]", "rust", [], 1),
                 ('{"rust": {"result": "odd"}}', "rust", [], 1), (good, " ", [], 1),
                 (good, "web", [], 1), (good, "rust-/../x", [], 1),
                 (good, "rust", ["--what"], 2), (None, "rust", [], 2)]
        for jobs, legs, arguments, code in cases:
            with self.subTest(jobs=jobs, legs=legs, arguments=arguments):
                env = self.env(LEGS=legs)
                env.pop("JOBS", None)
                if jobs is not None:
                    env["JOBS"] = jobs
                done = subprocess.run([sys.executable, JOIN, *arguments], cwd=self.root,
                                      env=env, capture_output=True, text=True, timeout=60)
                self.assertEqual(done.returncode, code, done.stderr)
                self.assertTrue(done.stderr)
                self.assertFalse(os.path.exists(self.path(".ci/failing.txt")))


    def test_no_github_output_is_a_usage_error(self):
        env = self.env(JOBS='{"rust": {"result": "success"}}', LEGS="rust")
        del env["GITHUB_OUTPUT"]
        done = subprocess.run([sys.executable, JOIN], cwd=self.root, env=env,
                              capture_output=True, text=True, timeout=60)
        self.assertEqual(done.returncode, 2, done.stderr)


class Post(Workspace):
    def post(self, code="201", **outcomes):
        self.write("bin/curl", FAKE_CURL)
        os.chmod(self.path("bin/curl"), 0o755)
        env = {"EXTRACT_OUTCOME": "success", "JOIN_OUTCOME": "success",
               "LABEL_OUTCOME": "success", "SAVE_OUTCOME": "skipped", **outcomes}
        done = self.run_step(
            "post", PATH=self.path("bin") + os.pathsep + os.environ["PATH"],
            FAKE_CODE=code, TOKEN="s3cret", RUN_URL=RUN_URL, GITHUB_SHA=SHA_1,
            GITHUB_REPOSITORY="o/r", GITHUB_API_URL="https://api.example", **env)
        return done, json.loads(self.read("bin/sent.json"))

    def test_sends_the_status_with_the_run_url(self):
        status = {"state": "success", "context": "greensummit/main-tests",
                  "description": "main green"}
        self.write(".ci/status.json", json.dumps(status))
        done, sent = self.post()
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(sent["body"], dict(status, target_url=RUN_URL))
        self.assertEqual(sent["args"][-1], f"https://api.example/repos/o/r/statuses/{SHA_1}")
        self.assertIn("s3cret", sent["stdin"])
        self.assertNotIn("s3cret", " ".join(sent["args"]))
        for flag, value in (("--connect-timeout", "10"), ("--max-time", "30"), ("--retry", "3")):
            self.assertEqual(sent["args"][sent["args"].index(flag) + 1], value)

    def test_a_403_fails_the_step(self):
        self.write(".ci/status.json", '{"state":"success"}')
        done, _ = self.post(code="403")
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("HTTP 403", done.stdout)

    def test_names_the_first_step_that_did_not_succeed(self):
        cases = [({"EXTRACT_OUTCOME": "skipped", "JOIN_OUTCOME": "skipped"}, "extract skipped"),
                 ({"JOIN_OUTCOME": "failure", "LABEL_OUTCOME": "skipped"}, "join failure"),
                 ({"LABEL_OUTCOME": "failure"}, "label failure"),
                 ({"SAVE_OUTCOME": "failure"}, "save failure")]
        for outcomes, named in cases:
            with self.subTest(named):
                self.write(".ci/status.json", '{"state":"success"}')
                done, sent = self.post(**outcomes)
                self.assertEqual(done.returncode, 0, done.stderr)
                self.assertEqual(sent["body"], {
                    "state": "failure", "context": "greensummit/main-tests",
                    "description": f"no status computed ({named})", "target_url": RUN_URL})

    def test_a_join_that_fails_posts_failure(self):
        joined = self.run_step("join", JOBS="not json", LEGS="rust")
        self.assertEqual(joined.returncode, 1, joined.stderr)
        done, sent = self.post(JOIN_OUTCOME="failure", LABEL_OUTCOME="skipped")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(sent["body"]["state"], "failure")
        self.assertEqual(sent["body"]["description"], "no status computed (join failure)")


class Chain(Workspace):
    """extract, join and label as the action chains them."""

    def chain(self, sha, jobs, legs):
        done = self.run_step("extract")
        self.assertEqual(done.returncode, 0, done.stderr)
        done = self.run_step("join", JOBS=json.dumps(jobs), LEGS=legs)
        self.assertEqual(done.returncode, 0, done.stderr)
        done = self.run_step("label", GITHUB_SHA=sha, TEST_OUTCOME=self.output("outcome"))
        self.assertEqual(done.returncode, 0, done.stderr)
        return done.stdout, json.loads(self.read(".ci/status.json"))

    def test_new_then_still_failing(self):
        log = ("     Running unittests src\\lib.rs (target\\debug\\deps\\core-0a1b2c.exe)\r\n"
               "test a::one ... FAILED\r\ntest a::two ... ok\r\n")
        report = json.dumps({"testResults": [{
            "name": self.path("src/x.test.ts"), "status": "failed",
            "assertionResults": [{"status": "failed", "fullName": "x works"}]}]})
        self.leg("rust-windows", "failure", "failure", log=log.encode() + b"\xff\r\n")
        self.leg("web", "failure", "failure", report=report)
        jobs = {"rust": {"result": "failure"}, "web": {"result": "failure"}}
        ids = ["rust-windows:core::a::one", "web:src/x.test.ts > x works"]

        said, status = self.chain(SHA_1, jobs, "rust-windows web")
        self.assertEqual(self.read(".ci/failing.txt").splitlines(), ids)
        self.assertEqual(status["state"], "failure")
        for test in ids:
            self.assertIn("new (no baseline): " + test, said)
        self.assertEqual(self.output("save"), "true")

        said, status = self.chain(SHA_2, jobs, "rust-windows web")
        for test in ids:
            self.assertIn(f"still failing since {SHA_1[:7]}: {test}", said)
        self.assertTrue(status["description"].startswith(f"red main since {SHA_1[:7]}:"))

    def test_a_crashed_binary_beside_a_named_failure_is_never_the_baseline(self):
        # cargo's own words for an abort, LF and CRLF.
        log = ("     Running tests/a.rs (target/debug/deps/a-b3e9)\n"
               "test named ... FAILED\n\nerror: test failed, to rerun pass `--test a`\n"
               "     Running tests/b.rs (target/debug/deps/b-473c)\n\nrunning 1 test\n"
               "error: test failed, to rerun pass `--test b`\n\nCaused by:\n"
               "  process didn't exit successfully: `/t/b-473c` (signal: 6, SIGABRT)\n")
        for text in (log, log.replace("\n", "\r\n")):
            self.leg("rust", "failure", "failure", log=text)
            self.chain(SHA_1, {"rust": {"result": "failure"}}, "rust")
            self.assertEqual(self.read(".ci/failing.txt").splitlines(),
                             ["rust:a::named", "rust:--test b crashed"])
            self.assertEqual(self.output("save"), "false")

    def test_three_long_ids_leave_a_readable_status(self):
        tests = [f"{n}_" + "x" * 140 + f"::ends_{n}" for n in ("one", "two", "three")]
        self.leg("rust", "failure", "failure",
                 log="".join(f"test {test} ... FAILED\n" for test in tests))
        _, status = self.chain(SHA_1, {"rust": {"result": "failure"}}, "rust")
        self.assertLessEqual(len(status["description"].encode()), 140)
        self.assertRegex(status["description"], r": rust:[0-9a-f]{8}….*::ends_one \+2 more$")

    def test_all_green_is_main_green(self):
        self.leg("rust", log="test a::one ... ok\n")
        self.leg("web", report='{"testResults": []}')
        jobs = {"rust": {"result": "success"}, "web": {"result": "success"}}
        _, status = self.chain(SHA_1, jobs, "rust web")
        self.assertEqual((status["state"], status["description"]), ("success", "main green"))

    def test_no_artifact_at_all(self):
        _, status = self.chain(SHA_1, {"rust": {"result": "cancelled"}}, "rust")
        self.assertEqual(status["state"], "failure")
        self.assertEqual(self.read(".ci/failing.txt"), "rust: no report\n")
        self.assertEqual(self.output("save"), "false")

    def test_an_unreadable_report_fails_extract(self):
        self.leg("web", "failure", "failure", report="{")
        self.assertNotEqual(self.run_step("extract").returncode, 0)


class Shape(unittest.TestCase):
    def test_every_step_before_the_post_continues_on_error_and_the_post_does_not(self):
        self.assertEqual([s["id"] for s in STEPS[:-1]],
                         ["download", "extract", "join", "baseline", "label", "save"])
        self.assertTrue(all(s["continues_on_error"] for s in STEPS[:-1]))
        self.assertNotIn("continue-on-error", STEPS[-1]["text"])
        self.assertEqual(STEPS[-1]["if"], "always()")

    def test_each_step_runs_only_after_the_outcome_of_the_one_before(self):
        for before, step in zip(STEPS, STEPS[1:-1]):
            self.assertIn(f"steps.{before['id']}.outcome == 'success'", step["if"])
        self.assertIn("steps.label.outputs.save == 'true'", STEPS[-2]["if"])

    def test_no_expression_inside_a_run_script(self):
        for name, script in SCRIPTS.items():
            self.assertNotIn("${{", script, name)


if __name__ == "__main__":
    unittest.main()
