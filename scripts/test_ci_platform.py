#!/usr/bin/env python3
"""Tests for the CI platform scripts (stdlib only, deterministic):
ci-platform-touched.sh over a real throwaway history, ci-platform-plan.sh
over its environment, ci-release-platforms.sh over a check-runs fixture."""

import json
import os
import subprocess
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))


def script(name):
    return os.path.join(HERE, name)


def git(repo, *args):
    env = dict(os.environ)
    for key in [k for k in env if k.startswith("GIT_")]:
        del env[key]
    env.update(
        GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t",
        GIT_COMMITTER_EMAIL="t@t", GIT_CONFIG_GLOBAL=os.devnull,
        GIT_CONFIG_NOSYSTEM="1",
    )
    return subprocess.run(
        ["git", "-c", "core.hooksPath=/dev/null", *args], cwd=repo, env=env,
        check=True, capture_output=True, text=True,
    ).stdout.strip()


def write(repo, path, text):
    full = os.path.join(repo, path)
    os.makedirs(os.path.dirname(full), exist_ok=True)
    with open(full, "w") as f:
        f.write(text)


class Touched(unittest.TestCase):
    """The last line says whether the change is platform-specific."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = self.tmp.name
        git(self.repo, "init", "-q", "-b", "main")
        write(self.repo, "README.md", "hello\n")
        write(self.repo, "crates/greenlift/src/ipc.rs", "#[cfg(unix)]\nfn a() {}\n")
        write(self.repo, "crates/greenlift/src/plain.rs", "fn b() {}\n")
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "base")
        self.base = git(self.repo, "rev-parse", "HEAD")

    def tearDown(self):
        self.tmp.cleanup()

    def change(self, path, text):
        write(self.repo, path, text)
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "change")

    def verdict(self, base=None):
        out = subprocess.run(
            ["sh", script("ci-platform-touched.sh"), base or self.base],
            cwd=self.repo, check=True, capture_output=True, text=True,
        ).stdout.strip().splitlines()
        return out[-1], out[:-1]

    def test_documentation_only_is_not_platform_code(self):
        self.change("README.md", "hello again\n")
        self.assertEqual(self.verdict()[0], "false")

    def test_a_portable_source_file_is_not_platform_code(self):
        self.change("crates/greenlift/src/plain.rs", "fn b() { let _ = 1; }\n")
        self.assertEqual(self.verdict()[0], "false")

    def test_a_cfg_gated_source_file_is_platform_code(self):
        self.change("crates/greenlift/src/ipc.rs", "#[cfg(unix)]\nfn a() { }\n")
        verdict, reasons = self.verdict()
        self.assertEqual(verdict, "true")
        self.assertIn("crates/greenlift/src/ipc.rs: compiles per platform", reasons)

    def test_every_cfg_form_is_platform_code(self):
        forms = {
            "macro": "fn a() -> bool { cfg!(windows) }\n",
            "any": "#[cfg(any(unix, windows))]\nfn a() {}\n",
            "all": "#[cfg(all(test, unix))]\nfn a() {}\n",
            "not": "#[cfg(not(windows))]\nfn a() {}\n",
            "target_os": "#[cfg(target_os = \"macos\")]\nfn a() {}\n",
            "attr": "#[cfg_attr(unix, derive(Debug))]\nstruct A;\n",
        }
        for name, text in forms.items():
            with self.subTest(form=name):
                self.change("crates/greenlift/src/plain.rs", text)
                verdict, reasons = self.verdict()
                self.assertEqual(verdict, "true")
                self.assertIn("crates/greenlift/src/plain.rs: compiles per platform", reasons)
                git(self.repo, "reset", "-q", "--hard", self.base)

    def test_a_cfg_that_names_no_platform_is_not_platform_code(self):
        self.change("crates/greenlift/src/plain.rs", "#[cfg(test)]\nfn a() {}\n#[cfg(feature = \"x\")]\nfn b() {}\n")
        self.assertEqual(self.verdict()[0], "false")

    def test_a_deleted_source_file_cannot_be_inspected_so_it_counts(self):
        git(self.repo, "rm", "-q", "crates/greenlift/src/plain.rs")
        git(self.repo, "commit", "-q", "-m", "delete")
        verdict, reasons = self.verdict()
        self.assertEqual(verdict, "true")
        self.assertIn("crates/greenlift/src/plain.rs: deleted, cannot inspect", reasons)

    def test_a_cfg_gated_test_is_not_platform_code(self):
        self.change("crates/greenlift/tests/it/x.rs", "#[cfg(unix)]\n#[test]\nfn t() {}\n")
        self.assertEqual(self.verdict()[0], "false")

    def test_build_inputs_are_platform_code(self):
        for path in [".github/workflows/ci.yaml", "scripts/x.sh", "Makefile",
                     "Cargo.lock", "crates/greenlift/Cargo.toml", "install/install.sh"]:
            with self.subTest(path=path):
                self.change(path, path + "\n")
                self.assertEqual(self.verdict()[0], "true")
                git(self.repo, "reset", "-q", "--hard", self.base)

    def test_an_unreadable_base_runs_every_platform(self):
        self.assertEqual(self.verdict("0" * 40)[0], "true")


class Plan(unittest.TestCase):
    """Which legs run, and the summary line that names the deferred ones."""

    def plan(self, **env):
        with tempfile.TemporaryDirectory() as d:
            out = os.path.join(d, "out")
            summary = os.path.join(d, "summary")
            full = {k: v for k, v in os.environ.items()
                    if k not in ("EVENT", "PLATFORM_CODE", "FULL_CI")}
            full.update(env, GITHUB_OUTPUT=out, GITHUB_STEP_SUMMARY=summary)
            subprocess.run(["sh", script("ci-platform-plan.sh")], env=full,
                           check=True, capture_output=True, text=True)
            with open(out) as f:
                values = dict(line.split("=", 1) for line in f.read().splitlines())
            with open(summary) as f:
                return values, f.read()

    def oses(self, values):
        return [leg["os"] for leg in json.loads(values["test_matrix"])]

    def test_a_portable_pull_request_tests_macos_and_says_what_it_deferred(self):
        values, summary = self.plan(EVENT="pull_request", PLATFORM_CODE="false", FULL_CI="false")
        self.assertEqual(values["run_other"], "false")
        self.assertEqual(self.oses(values), ["macos-15-intel"])
        self.assertIn("test (ubuntu-latest), test (windows-latest): deferred to the push to main", summary)

    def test_platform_code_or_the_label_runs_every_platform(self):
        for env in [dict(PLATFORM_CODE="true", FULL_CI="false"),
                    dict(PLATFORM_CODE="false", FULL_CI="true"),
                    dict()]:
            with self.subTest(env=env):
                values, summary = self.plan(EVENT="pull_request", **env)
                self.assertEqual(values["run_other"], "true")
                self.assertEqual(self.oses(values), ["macos-15-intel", "ubuntu-latest", "windows-latest"])
                self.assertNotIn("deferred", summary)

    def test_main_and_the_schedule_test_every_platform(self):
        for event in ["push", "schedule"]:
            with self.subTest(event=event):
                values, _ = self.plan(EVENT=event, PLATFORM_CODE="false", FULL_CI="false")
                self.assertEqual(values["run_other"], "true")
                self.assertEqual(self.oses(values)[:3],
                                 ["macos-15-intel", "ubuntu-latest", "windows-latest"])

    def test_apple_silicon_runs_on_the_schedule_only_and_is_advisory(self):
        values, _ = self.plan(EVENT="schedule")
        legs = json.loads(values["test_matrix"])
        self.assertEqual([leg for leg in legs if leg.get("advisory")],
                         [{"os": "macos-latest", "platform": "aarch64-macos", "advisory": True}])
        self.assertEqual(len(legs), 4)
        for env in [dict(EVENT="push"), dict(EVENT="pull_request"),
                    dict(EVENT="pull_request", PLATFORM_CODE="false")]:
            with self.subTest(env=env):
                values, summary = self.plan(**env)
                self.assertNotIn("macos-latest", self.oses(values))
                self.assertIn("Apple Silicon is left to the weekly run", summary)

    def test_each_leg_names_the_platform_its_attestation_must_match(self):
        values, _ = self.plan(EVENT="push")
        platforms = {leg["os"]: leg["platform"] for leg in json.loads(values["test_matrix"])}
        self.assertEqual(platforms, {"macos-15-intel": "x86_64-macos",
                                     "ubuntu-latest": "x86_64-linux",
                                     "windows-latest": "x86_64-windows"})


class ReleasePlatforms(unittest.TestCase):
    """The release waits for all three `test` legs, in the push-to-main runs
    of the tagged commit."""

    def run_with(self, jobs):
        """The guard over a {"jobs": [...]} fixture, in place of the API."""
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as handle:
            if isinstance(jobs, str):
                handle.write(jobs)
            else:
                json.dump({"jobs": jobs}, handle)
            path = handle.name
        try:
            env = dict(os.environ, JOBS_JSON=path)
            return subprocess.run(["sh", script("ci-release-platforms.sh"), "abc123"],
                                  env=env, capture_output=True, text=True)
        finally:
            os.unlink(path)

    def leg(self, os_name, conclusion="success"):
        return {"name": f"test ({os_name})", "conclusion": conclusion}

    def fake_gh(self, directory, body):
        """A `gh` on PATH that logs its arguments and answers as `body` says."""
        path = os.path.join(directory, "gh")
        with open(path, "w") as handle:
            handle.write("#!/bin/sh\n" + body)
        os.chmod(path, 0o755)
        return dict(os.environ, PATH=directory + os.pathsep + os.environ["PATH"],
                    GITHUB_REPOSITORY="o/r", GH_LOG=os.path.join(directory, "gh.log"))

    def test_every_leg_passed_releases(self):
        guard = self.run_with([self.leg("macos-15-intel"), self.leg("ubuntu-latest"),
                               self.leg("windows-latest"), self.leg("lint", "success")])
        self.assertEqual(guard.returncode, 0, guard.stderr)

    def test_a_missing_or_failed_leg_blocks_and_is_named(self):
        guard = self.run_with([self.leg("macos-15-intel"), self.leg("ubuntu-latest"),
                               self.leg("windows-latest", "failure")])
        self.assertEqual(guard.returncode, 1)
        self.assertIn("test (windows-latest)", guard.stderr)
        guard = self.run_with([self.leg("macos-15-intel")])
        self.assertEqual(guard.returncode, 1)
        self.assertIn("test (ubuntu-latest)", guard.stderr)

    def test_an_unreadable_answer_blocks_and_says_so(self):
        guard = self.run_with("not json")
        self.assertEqual(guard.returncode, 1)
        self.assertIn("::warning::check-runs query failed", guard.stderr)

    def test_a_failing_gh_is_reported_with_its_reason_not_swallowed(self):
        with tempfile.TemporaryDirectory() as directory:
            env = self.fake_gh(directory, 'echo "gh: HTTP 403 rate limited" >&2\nexit 1\n')
            guard = subprocess.run(["sh", script("ci-release-platforms.sh"), "abc123"],
                                   env=env, capture_output=True, text=True)
        self.assertEqual(guard.returncode, 1)
        self.assertIn("::warning::check-runs query failed", guard.stderr)
        self.assertIn("HTTP 403 rate limited", guard.stderr)
        self.assertIn("test (macos-15-intel)", guard.stderr)

    def fake_attest(self, directory, covered_by_platform):
        """A `greensummit` that answers `covered --platform P` from a dict."""
        cases = "\n".join(
            f'  {p}) echo "{" ".join(g)}" ;;' for p, g in covered_by_platform.items())
        path = os.path.join(directory, "greensummit")
        with open(path, "w") as handle:
            handle.write("#!/bin/sh\n"
                         'case "$3" in\n' + cases + "\n  *) : ;;\nesac\n")
        os.chmod(path, 0o755)
        return path

    def guard_with_attest(self, covered, attest_check):
        jobs = [self.leg("macos-15-intel"), self.leg("ubuntu-latest"), self.leg("windows-latest")]
        with tempfile.TemporaryDirectory() as directory:
            env = dict(os.environ, GREENSUMMIT_BIN=self.fake_attest(directory, covered),
                       ATTEST_CHECK=attest_check)
            with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as handle:
                json.dump({"jobs": jobs}, handle)
                env["JOBS_JSON"] = handle.name
            try:
                return subprocess.run(["sh", script("ci-release-platforms.sh"), "abc123"],
                                      env=env, capture_output=True, text=True)
            finally:
                os.unlink(env["JOBS_JSON"])

    def test_attestation_off_ignores_signatures(self):
        """Until the first signed run exists, a tag needs only the check runs."""
        guard = self.guard_with_attest({}, "0")
        self.assertEqual(guard.returncode, 0, guard.stderr)

    def test_attestation_on_requires_a_signature_on_every_platform(self):
        covered = {"x86_64-linux": ["pre-push-cargo-test"],
                   "x86_64-macos": ["pre-push-cargo-test"],
                   "x86_64-windows": []}
        guard = self.guard_with_attest(covered, "1")
        self.assertNotEqual(guard.returncode, 0, guard.stdout)
        self.assertIn("x86_64-windows pre-push-cargo-test (attested)", guard.stderr)

    def test_attestation_on_passes_when_every_platform_is_signed(self):
        covered = {p: ["pre-push-cargo-test"]
                   for p in ("x86_64-linux", "x86_64-macos", "x86_64-windows")}
        guard = self.guard_with_attest(covered, "1")
        self.assertEqual(guard.returncode, 0, guard.stderr)

    def test_the_clusters_linux_pass_counts_on_linux_only(self):
        """greengate.conf's `cargo-test-linux` is signed by a cluster pod for
        x86_64-linux alone: it stands for the suite there, and nowhere else."""
        others = ["pre-push-cargo-test"]
        covered = {"x86_64-linux": ["pre-push-cargo-test-linux"],
                   "x86_64-macos": others, "x86_64-windows": others}
        self.assertEqual(self.guard_with_attest(covered, "1").returncode, 0)
        covered["x86_64-macos"] = ["pre-push-cargo-test-linux"]
        guard = self.guard_with_attest(covered, "1")
        self.assertNotEqual(guard.returncode, 0, guard.stdout)
        self.assertIn("x86_64-macos pre-push-cargo-test (attested)", guard.stderr)

    def test_only_push_to_main_runs_count(self):
        legs = json.dumps({"jobs": [self.leg("macos-15-intel"), self.leg("ubuntu-latest"),
                                    self.leg("windows-latest")]})
        body = (
            'echo "$@" >> "$GH_LOG"\n'
            'case "$*" in\n'
            '  *actions/runs\\?head_sha=*) echo 101 ;;\n'
            "  *actions/runs/101/jobs*) echo '" + legs + "' ;;\n"
            "esac\n"
        )
        with tempfile.TemporaryDirectory() as directory:
            env = self.fake_gh(directory, body)
            guard = subprocess.run(["sh", script("ci-release-platforms.sh"), "abc123"],
                                   env=env, capture_output=True, text=True)
            with open(env["GH_LOG"]) as handle:
                calls = handle.read()
        self.assertEqual(guard.returncode, 0, guard.stderr)
        self.assertIn("head_sha=abc123&event=push&branch=main", calls)

    def test_the_release_publishes_on_mains_proof_and_runs_no_suite(self):
        """The guard is the only test gate before `publish`: the workflow must
        wire it in, ask it for signatures, and run no suite of its own."""
        root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
        with open(os.path.join(root, ".github/workflows/release.yaml")) as handle:
            code = [line for line in handle.read().splitlines()
                    if not line.lstrip().startswith("#")]
        publish = code[code.index("  publish:"):]
        needs = next(line for line in publish if line.startswith("    needs:"))
        self.assertIn("platforms", needs)
        self.assertTrue(any("ATTEST_CHECK=1 ./scripts/ci-release-platforms.sh" in line
                            for line in code))
        self.assertEqual([line for line in code if "cargo test" in line], [])


if __name__ == "__main__":
    unittest.main()
