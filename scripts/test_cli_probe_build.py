#!/usr/bin/env python3
"""Tests for cli-probe-build.sh (stdlib only, deterministic): a real worktree
and a detached checkout of it, with a fake `cargo` that logs where it ran."""

import os
import subprocess
import tempfile
import unittest

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cli-probe-build.sh")

# Logs its directory and argv, runs FAKE_CARGO_DO, then writes a binary that
# names the directory it was built in, where the real cargo would put it.
CARGO = """#!/bin/sh
echo "$(pwd -P) $*" >> "$FAKE_CARGO_LOG"
eval "${FAKE_CARGO_DO:-}"
out=${CARGO_TARGET_DIR:-target}
case "$*" in *"--target-dir target"*) out=target;; esac
mkdir -p "$out/debug" && pwd -P > "$out/debug/greenlift"
"""
ARGV = "build -q --bin greenlift --examples --target-dir target"


class CliProbeBuild(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = os.path.realpath(scratch.name)
        self.source = os.path.join(root, "source")
        self.snapshot = os.path.join(root, "snapshot")
        self.log = os.path.join(root, "cargo.log")
        bin_dir = os.path.join(root, "bin")
        os.makedirs(bin_dir)
        os.makedirs(self.source)
        cargo = os.path.join(bin_dir, "cargo")
        with open(cargo, "w") as f:
            f.write(CARGO)
        os.chmod(cargo, 0o755)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env.update(
            PATH=bin_dir + os.pathsep + os.environ["PATH"], FAKE_CARGO_LOG=self.log,
            GREENGATE_WORKTREE=self.source, GIT_CONFIG_GLOBAL=os.devnull,
            GIT_CONFIG_NOSYSTEM="1", GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t",
            GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t",
        )
        self.git("init", "-q", "-b", "main")
        self.write(".gitignore", "target\n")
        self.write("a.rs", "one\n")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "base")
        self.git("worktree", "add", "-q", "--detach", self.snapshot)
        os.makedirs(os.path.join(self.source, "target", "debug"))

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.source, env=self.env, check=True)

    def write(self, path, text):
        with open(os.path.join(self.source, path), "w") as f:
            f.write(text)

    def build(self, *args, cwd=None, **env):
        """Runs the script; returns its status and where cargo ran, in order.
        Its stderr is left in `self.stderr`."""
        done = subprocess.run(
            [SCRIPT, *args], cwd=cwd or self.snapshot, env={**self.env, **env},
            capture_output=True, text=True,
        )
        self.stderr = done.stderr
        if not os.path.exists(self.log):
            return done.returncode, []
        with open(self.log) as f:
            runs = [line.rstrip("\n").split(" ", 1) for line in f]
        self.assertEqual([argv for _, argv in runs], [ARGV] * len(runs))
        return done.returncode, [where for where, _ in runs]

    def binary(self):
        with open(os.path.join(self.snapshot, "target/debug/greenlift")) as f:
            return f.read().strip()

    def test_a_clean_worktree_on_the_same_tree_is_built_and_its_binary_copied(self):
        self.assertEqual(self.build(), (0, [self.source]))
        self.assertEqual(self.binary(), self.source)

    def test_an_uncommitted_edit_builds_here(self):
        self.write("a.rs", "two\n")
        self.assertEqual(self.build(), (0, [self.snapshot]))
        self.assertIn("has uncommitted changes; building here", self.stderr)

    def test_an_untracked_file_git_is_told_to_hide_builds_here(self):
        self.git("config", "status.showUntrackedFiles", "no")
        self.write("b.rs", "new\n")
        self.assertEqual(self.build(), (0, [self.snapshot]))

    def test_an_old_binary_is_not_copied_under_a_target_dir_override(self):
        self.write("target/debug/greenlift", "old\n")
        elsewhere = os.path.join(self.source, "..", "elsewhere")
        self.assertEqual(self.build(CARGO_TARGET_DIR=elsewhere), (0, [self.source]))
        self.assertEqual(self.binary(), self.source)

    def test_a_worktree_on_another_tree_builds_here(self):
        self.write("a.rs", "two\n")
        self.git("commit", "-q", "-a", "-m", "next")
        self.assertEqual(self.build(), (0, [self.snapshot]))
        self.assertIn("is on another tree; building here", self.stderr)

    def test_a_worktree_never_built_builds_here(self):
        os.removedirs(os.path.join(self.source, "target", "debug"))
        self.assertEqual(self.build(), (0, [self.snapshot]))
        self.assertIn("has no debug build; building here", self.stderr)

    def test_no_worktree_named_builds_here(self):
        self.assertEqual(self.build(GREENGATE_WORKTREE=""), (0, [self.snapshot]))

    def test_the_worktree_itself_builds_once(self):
        self.assertEqual(self.build(cwd=self.source), (0, [self.source]))

    def test_an_edit_during_the_build_is_not_an_answer(self):
        edit = f'[ "$(pwd -P)" = "{self.source}" ] && echo two > a.rs'
        self.assertEqual(self.build(FAKE_CARGO_DO=edit), (0, [self.source, self.snapshot]))
        self.assertEqual(self.binary(), self.snapshot)

    def test_a_build_that_failed_on_an_edited_tree_is_not_an_answer(self):
        edit = f'[ "$(pwd -P)" = "{self.source}" ] && echo two > a.rs && exit 101'
        self.assertEqual(self.build(FAKE_CARGO_DO=edit), (0, [self.source, self.snapshot]))

    def test_a_directory_git_cannot_read_builds_here(self):
        bare = os.path.join(os.path.dirname(self.source), "bare")
        os.makedirs(os.path.join(bare, "target", "debug"))
        self.assertEqual(self.build(GREENGATE_WORKTREE=bare), (0, [self.snapshot]))
        self.assertIn(f"git could not read {bare}; building here", self.stderr)

    def test_a_failed_build_of_the_same_tree_keeps_cargos_status_and_names_it(self):
        self.assertEqual(self.build(FAKE_CARGO_DO="exit 101"), (101, [self.source]))
        last = self.stderr.splitlines()[-1]
        self.assertIn(f"the build failed in {self.source}; rerun there: cargo {ARGV}", last)

    def test_a_hooks_git_dir_does_not_answer_for_the_worktree(self):
        self.write("a.rs", "two\n")
        self.git("commit", "-q", "-a", "-m", "next")
        hook = os.path.join(self.source, ".git")
        self.assertEqual(self.build(GIT_DIR=hook), (0, [self.snapshot]))

    def test_an_argument_is_a_usage_error(self):
        for arguments in (["--bogus"], [""], ["", "--bogus"], ["--help", "x"]):
            with self.subTest(arguments):
                self.assertEqual(self.build(*arguments), (2, []))


if __name__ == "__main__":
    unittest.main()
