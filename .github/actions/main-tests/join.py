#!/usr/bin/env python3
"""Join the test legs of a push to main into one list of failing ids.

Reads JOBS (the caller's toJSON(needs)) and LEGS (leg names separated by white
space) from the environment and each leg's artifact from
.ci/legs/main-tests-<leg>/. Writes .ci/failing.txt, one id per line, and the
step output `outcome` (success, failure or cancelled).

Exit 0 when the list was written, 1 on bad input, 2 on wrong usage.
"""

import hashlib
import json
import os
import re
import sys
import tempfile
from dataclasses import dataclass
from enum import Enum

LEGS_DIR = os.path.join(".ci", "legs")
FAILING = os.path.join(".ci", "failing.txt")
MAX_ID_BYTES = 100
# How cargo reports a test binary that died (a signal, an abort, an early exit)
# rather than ended with failed tests: the tests it still held are not named.
CRASHED = re.compile(rb"to rerun pass `([^`\r\n]*)`\r?\n\r?\nCaused by:\r?\n"
                     rb"  process didn't exit successfully: ")


class BadInput(Exception):
    pass


class Outcome(Enum):
    """How GitHub says a step or a job ended."""

    SUCCESS = "success"
    FAILURE = "failure"
    CANCELLED = "cancelled"
    SKIPPED = "skipped"


OUTCOMES = {outcome.value: outcome for outcome in Outcome}


@dataclass(frozen=True)
class Leg:
    name: str
    job: str


@dataclass(frozen=True)
class Result:
    """A leg's `result` file."""

    tests: Outcome
    job: Outcome

    @property
    def finished(self) -> bool:
        """The tests ran to their end. A leg cancelled part way may still say
        `tests=failure`, with tests it never reached."""
        return self.job != Outcome.CANCELLED and self.tests in (Outcome.SUCCESS, Outcome.FAILURE)


@dataclass(frozen=True)
class Report:
    """What a leg uploaded. `result` is None without a readable result file;
    `crashed` holds cargo's arguments for each test binary that died."""

    result: "Result | None"
    failing: "tuple[str, ...]"
    crashed: "tuple[str, ...]"


@dataclass(frozen=True)
class Line:
    """One id of the list. `incomplete` says the failing set is not known."""

    full: str
    written: str
    incomplete: bool


def parse_jobs(text: str) -> "dict[str, Outcome]":
    try:
        needs = json.loads(text)
    except ValueError as error:
        raise BadInput(f"JOBS is not JSON: {error}") from error
    if not isinstance(needs, dict):
        raise BadInput("JOBS is not a JSON object of jobs")
    jobs = {}
    for name, job in needs.items():
        result = job.get("result") if isinstance(job, dict) else None
        if result not in OUTCOMES:
            raise BadInput(f"JOBS: job {name!r} has no result among {', '.join(OUTCOMES)}")
        jobs[name] = OUTCOMES[result]
    return jobs


def parse_legs(text: str, jobs: "dict[str, Outcome]") -> "list[Leg]":
    names = list(dict.fromkeys(text.split()))
    if not names:
        raise BadInput("LEGS names no leg")
    legs = []
    for name in names:
        if "/" in name or "\\" in name:
            raise BadInput(f"LEGS: leg {name!r} holds a path separator")
        owners = [job for job in jobs if name == job or name.startswith(job + "-")]
        if not owners:
            raise BadInput(f"LEGS: leg {name!r} belongs to no job of JOBS")
        # `rust-lint-linux` is job `rust-lint`'s, not job `rust`'s.
        legs.append(Leg(name, max(owners, key=len)))
    return legs


def _content(path: str) -> bytes:
    """The file's bytes, or none when there is no file."""
    try:
        with open(path, "rb") as file:
            return file.read()
    except FileNotFoundError:
        return b""


def _text_lines(path: str) -> "list[str]":
    """Never fails on bytes that are not UTF-8."""
    return [line.rstrip(b"\r").decode("utf-8", "replace") for line in _content(path).split(b"\n")]


def read_report(leg: Leg) -> Report:
    directory = os.path.join(LEGS_DIR, f"main-tests-{leg.name}")
    fields = dict(line.split("=", 1) for line in _text_lines(os.path.join(directory, "result"))
                  if "=" in line)
    result = None
    tests, job = (OUTCOMES.get(fields.get(key, "").strip()) for key in ("tests", "job"))
    if tests and job:
        result = Result(tests, job)
    failing = _text_lines(os.path.join(directory, "failing.txt"))
    crashed = CRASHED.findall(_content(os.path.join(directory, "test.log")))
    return Report(result, tuple(dict.fromkeys(line for line in failing if line)),
                  tuple(dict.fromkeys(target.decode("utf-8", "replace") for target in crashed)))


def failing_line(leg: str, test: str, *, incomplete: bool) -> Line:
    """`<leg>:<test>`, or, past MAX_ID_BYTES, the leg, a hash of the whole id
    and as much of its end as fits, so that two long ids stay distinct."""
    full = f"{leg}:{test}"
    if len(full.encode()) <= MAX_ID_BYTES:
        return Line(full, full, incomplete)
    head = f"{leg}:{hashlib.sha256(full.encode()).hexdigest()[:8]}…"
    encoded = test.encode()
    room = max(MAX_ID_BYTES - len(head.encode()), 0)
    tail = encoded[max(len(encoded) - room, 0):]
    # Continuation bytes (10xxxxxx) at the front are the end of a cut character.
    while tail and tail[0] & 0xC0 == 0x80:
        tail = tail[1:]
    return Line(full, head + tail.decode(), incomplete)


def note(text: str, *, incomplete: bool) -> Line:
    return Line(text, text, incomplete)


def leg_lines(leg: Leg, report: Report) -> "list[Line]":
    result = report.result
    finished = result is not None and result.finished
    named = [failing_line(leg.name, test, incomplete=not finished) for test in report.failing]
    named += [failing_line(leg.name, f"{target} crashed", incomplete=True)
              for target in report.crashed]
    if named:
        return named
    if result is None or not finished:
        return [note(f"{leg.name}: no report", incomplete=True)]
    if result.tests == Outcome.FAILURE:
        return [note(f"{leg.name}: tests failed, none named", incomplete=True)]
    if result.job == Outcome.SUCCESS:
        return []
    return [note(f"{leg.name}: a step besides the tests failed", incomplete=False)]


def join(jobs: "dict[str, Outcome]", legs: "list[Leg]",
         reports: "dict[str, Report]") -> "tuple[list[Line], Outcome]":
    """The lines of the list and the outcome of the test run as a whole:
    cancelled when the list may lack a failing test."""
    lines = []
    reported = set()
    for leg in legs:
        found = leg_lines(leg, reports[leg.name])
        if found:
            reported.add(leg.job)
        lines.extend(found)
    for job, result in jobs.items():
        if result != Outcome.SUCCESS and job not in reported:
            lines.append(note(f"{job}: {result.value}", incomplete=result != Outcome.FAILURE))
    if any(line.incomplete for line in lines):
        return lines, Outcome.CANCELLED
    return lines, Outcome.FAILURE if lines else Outcome.SUCCESS


def write_list(lines: "list[Line]") -> None:
    directory = os.path.dirname(FAILING)
    os.makedirs(directory, exist_ok=True)
    handle, temporary = tempfile.mkstemp(prefix=".failing.", dir=directory)
    try:
        with os.fdopen(handle, "w", encoding="utf-8", newline="\n") as file:
            file.writelines(line.written + "\n" for line in lines)
        os.replace(temporary, FAILING)
    finally:
        if os.path.exists(temporary):
            os.remove(temporary)


def append(path: str, text: str) -> None:
    with open(path, "a", encoding="utf-8") as file:
        file.write(text)


def main(arguments: "list[str]") -> int:
    if arguments or not {"JOBS", "LEGS", "GITHUB_OUTPUT"} <= os.environ.keys():
        print("usage: JOBS=<toJSON(needs)> LEGS='<leg> ...' GITHUB_OUTPUT=<file> join.py", file=sys.stderr)
        return 2
    try:
        jobs = parse_jobs(os.environ["JOBS"])
        legs = parse_legs(os.environ["LEGS"], jobs)
        lines, outcome = join(jobs, legs, {leg.name: read_report(leg) for leg in legs})
        write_list(lines)
        summary = os.environ.get("GITHUB_STEP_SUMMARY")
        if lines and summary:
            listed = "".join(f"    {line.full}\n" for line in lines)
            append(summary, f"Failing ids of the test legs, in full:\n\n{listed}\n")
        append(os.environ["GITHUB_OUTPUT"], f"outcome={outcome.value}\n")
    except (BadInput, OSError) as error:
        print(f"join.py: {error}", file=sys.stderr)
        return 1
    print(f"join.py: {len(lines)} id(s), outcome {outcome.value}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
