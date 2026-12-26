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
import sys
import tempfile
from dataclasses import dataclass

LEGS_DIR = os.path.join(".ci", "legs")
FAILING = os.path.join(".ci", "failing.txt")
MAX_ID_BYTES = 100
JOB_RESULTS = ("success", "failure", "cancelled", "skipped")


class BadInput(Exception):
    pass


@dataclass(frozen=True)
class Leg:
    name: str
    job: str


@dataclass(frozen=True)
class Result:
    """A leg's `result` file."""

    tests: str
    job: str


@dataclass(frozen=True)
class Report:
    """What a leg uploaded. `result` is None without a readable result file."""

    result: "Result | None"
    failing: "tuple[str, ...]"


@dataclass(frozen=True)
class Line:
    """One id of the list. `incomplete` says the failing set is not known."""

    full: str
    written: str
    incomplete: bool


def parse_jobs(text):
    try:
        needs = json.loads(text)
    except ValueError as error:
        raise BadInput(f"JOBS is not JSON: {error}") from error
    if not isinstance(needs, dict):
        raise BadInput("JOBS is not a JSON object of jobs")
    jobs = {}
    for name, job in needs.items():
        result = job.get("result") if isinstance(job, dict) else None
        if result not in JOB_RESULTS:
            raise BadInput(f"JOBS: job {name!r} has no result among {', '.join(JOB_RESULTS)}")
        jobs[name] = result
    return jobs


def parse_legs(text, jobs):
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


def _text_lines(path):
    """The file's lines, or none when there is no file. Never fails on bytes
    that are not UTF-8."""
    try:
        with open(path, "rb") as file:
            data = file.read()
    except FileNotFoundError:
        return []
    return [line.rstrip(b"\r").decode("utf-8", "replace") for line in data.split(b"\n")]


def read_report(leg):
    directory = os.path.join(LEGS_DIR, f"main-tests-{leg.name}")
    fields = dict(line.split("=", 1) for line in _text_lines(os.path.join(directory, "result"))
                  if "=" in line)
    result = None
    if "tests" in fields and "job" in fields:
        result = Result(fields["tests"].strip(), fields["job"].strip())
    failing = _text_lines(os.path.join(directory, "failing.txt"))
    return Report(result, tuple(dict.fromkeys(line for line in failing if line)))


def test_line(leg, test, *, incomplete):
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


def note(text, *, incomplete):
    return Line(text, text, incomplete)


def leg_lines(leg, report):
    result = report.result
    # A leg cancelled part way may still say `tests=failure`: what it named is
    # listed, but the tests it never reached are not known.
    finished = (result is not None and result.job != "cancelled"
                and result.tests in ("success", "failure"))
    if report.failing:
        return [test_line(leg.name, test, incomplete=not finished) for test in report.failing]
    if finished and result.tests == "failure":
        return [note(f"{leg.name}: tests failed, none named", incomplete=True)]
    if finished:
        if result.job == "success":
            return []
        return [note(f"{leg.name}: a step besides the tests failed", incomplete=False)]
    return [note(f"{leg.name}: no report", incomplete=True)]


def join(jobs, legs, reports):
    """The lines of the list and the outcome of the test run as a whole."""
    lines = []
    reported = set()
    for leg in legs:
        found = leg_lines(leg, reports[leg.name])
        if found:
            reported.add(leg.job)
        lines.extend(found)
    for job, result in jobs.items():
        if result != "success" and job not in reported:
            lines.append(note(f"{job}: {result}", incomplete=result != "failure"))
    if any(line.incomplete for line in lines):
        return lines, "cancelled"
    return lines, "failure" if lines else "success"


def write_list(lines):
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


def append(variable, text):
    path = os.environ.get(variable)
    if path:
        with open(path, "a", encoding="utf-8") as file:
            file.write(text)


def main(arguments):
    if arguments or "JOBS" not in os.environ or "LEGS" not in os.environ:
        print("usage: JOBS=<toJSON(needs)> LEGS='<leg> ...' join.py", file=sys.stderr)
        return 2
    try:
        jobs = parse_jobs(os.environ["JOBS"])
        legs = parse_legs(os.environ["LEGS"], jobs)
        lines, outcome = join(jobs, legs, {leg.name: read_report(leg) for leg in legs})
        write_list(lines)
        if lines:
            listed = "".join(f"    {line.full}\n" for line in lines)
            append("GITHUB_STEP_SUMMARY", f"Failing ids of the test legs, in full:\n\n{listed}\n")
        append("GITHUB_OUTPUT", f"outcome={outcome}\n")
    except (BadInput, OSError) as error:
        print(f"join.py: {error}", file=sys.stderr)
        return 1
    print(f"join.py: {len(lines)} id(s), outcome {outcome}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
