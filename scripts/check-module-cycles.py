#!/usr/bin/env python3
"""Architecture gates over `crates/greenlift/src`, `crates/greenlift-report/src`, `crates/greenlift-programme/src`, `crates/greenlift-view/src`, `crates/greenlift-map/src`, `crates/greenlift-verify/src`, `crates/greenlift-routing/src`, `crates/greenlift-ledger/src`,
`crates/greenlift-admission/src`,
`crates/greenlift-policy/src`, `crates/greenlift-ports/src` and `crates/greenlift-core/src`, run by
`make lint` and CI.

Two properties that a compiler cannot state and a reviewer cannot keep in
their head:

1. The module graph is acyclic (fleet constraint
   `components.acyclic-dependencies`). Rust happily compiles a cycle
   between two modules of one crate; nothing else notices that `policy`
   and `route` each reach into the other until a reader tries to
   understand either one alone.
2. The pure modules are pure (fleet constraint
   `architecture.dependency-rule`, and `effects.no-ambient-access`):
   they decide from parsed documents and values handed in, and never
   touch the filesystem, the process table or the environment. PATH
   probes live in `tooling`, repository files in `repo`, the clock is a
   parameter. `policy` is the one the audit caught; the rest are listed
   so the property is enforced rather than re-checked by hand.
3. Exactly one module names a platform API (fleet constraint
   `boundaries.own-the-interface`): `libc::` and `windows_sys::` appear
   in `procs.rs` and nowhere else, tests included. `ipc` used to spell
   `umask` and `EMFILE` itself, so the `unsafe` and the errno tables
   lived in two places at once.

The graph is built from `use crate::X` and `crate::X::` in non-test code:
test modules may reach anywhere, since a cycle through a test is not a
cycle in the shipped design. The graph is within each crate: a path into
another member (`greenlift_core::`) is not an edge, and the order between
members is Cargo's, which refuses a cycle. Python 3 rather than shell because both the
macOS workstation and the ubuntu CI runner have it, and neither has a
portable way to do this in bash 3.2.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

CRATES = Path(__file__).resolve().parent.parent / "crates"
# Every member's `src`: a module that moved into `greenlift-admission`,
# `greenlift-policy` or `greenlift-core` keeps its purity claim, and a gate that read only
# `greenlift/src` would drop it silently.
MEMBERS = ["greenlift", "greenlift-programme", "greenlift-view", "greenlift-map", "greenlift-report", "greenlift-verify", "greenlift-routing", "greenlift-ledger", "greenlift-admission", "greenlift-policy", "greenlift-ports", "greenlift-core"]
SRCS = [CRATES / member / "src" for member in MEMBERS]
# A member whose modules sit flat under its `src` and share names with other
# members' modules (`greenlift-ledger` has an `admission` and a `router`):
# the graph here is keyed by module name, so its files are not read for
# edges. Its children are checked by `scripts/check-child-cycles.py`, and its
# place above the crates it names is Cargo's.
FLAT_MEMBERS = {"greenlift-ledger"}


def read_manifest(path: Path, shown_as: str) -> dict:
    """A parsed `Cargo.toml`; a missing `tomllib` (Python before 3.11) or an
    unreadable manifest is a layout problem, never a traceback."""
    try:
        import tomllib
    except ImportError as missing:
        raise LayoutProblem(
            f"python {sys.version.split()[0]} has no `tomllib` (3.11 or later): {missing}"
        ) from None
    try:
        return tomllib.loads(path.read_text())
    except (OSError, tomllib.TOMLDecodeError) as problem:
        raise LayoutProblem(f"{shown_as}: cannot read the manifest: {problem}") from None


def check_members() -> None:
    """`MEMBERS` is the workspace's own member list. A crate cut out later
    and left off it would drop its modules from every check below without a
    word, so a difference either way is a layout problem."""
    root = read_manifest(CRATES.parent / "Cargo.toml", "Cargo.toml")
    declared = set(root.get("workspace", {}).get("members", []))
    expected = {f"crates/{member}" for member in MEMBERS}
    if declared != expected:
        raise LayoutProblem(
            "Cargo.toml [workspace] members and this script's MEMBERS differ: "
            f"only in the workspace {sorted(declared - expected)}, "
            f"only in MEMBERS {sorted(expected - declared)}"
        )


def feature_failures() -> list[str]:
    """A `greenlift-*` crate's `testing` feature turns on failure injection
    and the test helpers, so only a dev-dependency may enable it: a
    `features` key on a member's normal or target-specific `greenlift-*`
    entry would ship them in every build. Each member's manifest is parsed,
    so the inline form, the `[dependencies.greenlift-core]` table form and
    `[target.'cfg(..)'.dependencies]` are all seen; `[dev-dependencies]` is
    where `testing` belongs and is not read."""
    failures = []
    for member in MEMBERS:
        manifest = read_manifest(CRATES / member / "Cargo.toml", f"{member}/Cargo.toml")
        tables = [("[dependencies]", manifest.get("dependencies", {}))]
        for target, body in manifest.get("target", {}).items():
            tables.append((f"[target.{target!r}.dependencies]", body.get("dependencies", {})))
        for section, dependencies in tables:
            for name, spec in dependencies.items():
                if name.startswith("greenlift-") and isinstance(spec, dict) and "features" in spec:
                    failures.append(
                        f"{member}/Cargo.toml: `{name}` in {section} names `features`; "
                        "`testing` belongs to [dev-dependencies] only"
                    )
    return failures


def source_files() -> list[Path]:
    files = []
    for root in SRCS:
        found = sorted(root.rglob("*.rs"))
        if not found:
            # `rglob` on a missing directory yields nothing and raises
            # nothing: without this a moved or mistyped root would pass
            # with fewer modules.
            raise LayoutProblem(f"{root}: no `.rs` file under this root")
        files.extend(found)
    owner: dict[str, Path] = {}
    for path in files:
        if is_flat(path):
            continue
        name = rel(path).parts[0].removesuffix(".rs")
        if name in ROOTS_STEMS:
            continue
        first = owner.setdefault(name, root_of(path))
        if first != root_of(path):
            raise LayoutProblem(
                f"module `{name}` exists under both {first} and {root_of(path)}: "
                "the graph is keyed by module name, so the two would merge"
            )
    return sorted(files)


def root_of(path: Path) -> Path:
    return next(root for root in SRCS if root in path.parents)


def is_flat(path: Path) -> bool:
    return root_of(path).parent.name in FLAT_MEMBERS


def rel(path: Path) -> Path:
    return path.relative_to(root_of(path))


def shown(path: Path) -> str:
    """The path as a failure message names it: crate first, so a finding in
    `greenlift-core` is not mistaken for one in `greenlift`."""
    return f"{root_of(path).parent.name}/{rel(path)}"

# `main.rs` is the binary crate and `lib.rs` the library root: both are
# allowed to name every module, and neither is a module anything imports.
ROOTS = {"main.rs", "lib.rs"}
ROOTS_STEMS = {"main", "lib"}

USE_CRATE = re.compile(r"\buse\s+crate::(?:\{)?([a-z_0-9:,\s{}]+)")
PATH_CRATE = re.compile(r"\bcrate::([a-z_][a-z_0-9]*)")

IMPURE = {
    "std::fs": "the filesystem",
    "std::process": "the process table",
    "std::env": "the environment",
}
# Modules whose non-test code must stay free of the operations above.
# `policy` decides authority; `contract` and `route` decide from it;
# `acceptance`, `money`, `ids`, `lifecycle`, `outcome` and `resume` are
# leaf calculations whose inputs — including the clock — are parameters.
# Single files that are pure inside a module that is not. A module is
# the top-level directory here (`module_of`), so a pure decision function
# living beside an impure sibling — `hook/decide.rs` next to a
# `hook/mod.rs` that runs processes and writes files — cannot be named on
# the list above without claiming its sibling is pure too. Keyed on the
# path relative to `src/`, so the claim is exactly as narrow as it is
# true.
PURE_FILES = {
    "hook/decide.rs",
    "hook/pairing.rs",
    "learn/drift.rs",
    "route/trial.rs",
    "router/holdout.rs",
    "router/mode.rs",
    "router/outcome.rs",
    "router/pins.rs",
    "router/report.rs",
    "router/state.rs",
    "router/stats.rs",
    "router/table.rs",
    "router/wire.rs",
}

PURE_MODULES = {
    "acceptance",
    "catalog",
    "contract",
    "ids",
    "lifecycle",
    "money",
    "native",
    "orchestration",
    "outcome",
    "policy",
    "resume",
    "route",
}

# Platform APIs, and the one module allowed to name them.
PLATFORM_CRATES = ("libc::", "windows_sys::")
PLATFORM_MODULE = "procs"


def strip_comments_and_strings(line: str) -> str:
    """Blank out `//` comments and string literals, so a `crate::x` in
    prose or a brace in a JSON fixture never reaches the parser."""
    out = []
    i = 0
    n = len(line)
    while i < n:
        c = line[i]
        if c == "/" and i + 1 < n and line[i + 1] == "/":
            break
        if c == '"':
            i += 1
            while i < n:
                if line[i] == "\\":
                    i += 2
                    continue
                if line[i] == '"':
                    i += 1
                    break
                i += 1
            out.append(" ")
            continue
        out.append(c)
        i += 1
    return "".join(out)


class LayoutProblem(Exception):
    """The file does not put its test code where this script can see it."""


def production_lines(path: Path) -> list[str]:
    """The file's non-test lines, comments and string literals removed.

    A top-level `#[cfg(test)]` opens the in-file test module, which every
    file in this crate puts last; everything from there on is test code.
    That convention is what makes the cut safe, so it is checked rather
    than assumed: a second one, or one on anything but a `mod`, would
    hide real code from the graph and turn this whole script into a
    green light that proves nothing.
    """
    code_lines = [
        strip_comments_and_strings(raw)
        for raw in path.read_text(encoding="utf-8").splitlines()
    ]
    marks = [i for i, line in enumerate(code_lines) if line.startswith("#[cfg(test)]")]
    if not marks:
        return code_lines
    if len(marks) > 1:
        raise LayoutProblem(
            f"{path.name}: {len(marks)} top-level `#[cfg(test)]` items; this "
            "script reads everything after the first as test code, so put "
            "test-only code in the one trailing `mod tests`"
        )
    first = marks[0]
    follows = next(
        (line for line in code_lines[first + 1 :] if line.strip()),
        "",
    )
    if not re.match(r"(pub(\([a-z]+\))? )?mod ", follows):
        raise LayoutProblem(
            f"{path.name}: the top-level `#[cfg(test)]` is on `{follows.strip()}`, "
            "not on the trailing `mod tests` (`pub(crate) mod tests` is fine); this script would read the rest of "
            "the file as test code"
        )
    return code_lines[:first]


def module_of(path: Path) -> str:
    return rel(path).parts[0].removesuffix(".rs")


def imports(lines: list[str]) -> set[str]:
    found: set[str] = set()
    for line in lines:
        for group in USE_CRATE.findall(line):
            for item in re.split(r"[,{}\s]+", group):
                head = item.split("::")[0].strip()
                if head:
                    found.add(head)
        found.update(PATH_CRATE.findall(line))
    return found


def build_graph() -> dict[str, dict[str, set[str]]]:
    """module -> imported module -> the files that import it."""
    graph: dict[str, dict[str, set[str]]] = {}
    for path in source_files():
        if is_flat(path) or (path.name in ROOTS and path.parent == root_of(path)):
            continue
        module = module_of(path)
        edges = graph.setdefault(module, {})
        for target in imports(production_lines(path)):
            if target == module:
                continue
            edges.setdefault(target, set()).add(str(rel(path)))
    return graph


def strongly_connected(graph: dict[str, dict[str, set[str]]]) -> list[list[str]]:
    """Every group of two or more modules that can all reach each other —
    Tarjan's algorithm, iterative so a deep graph cannot exhaust the
    recursion limit. Each group is one cycle to break, reported whole
    rather than as a single arbitrary loop through it."""
    index: dict[str, int] = {}
    low: dict[str, int] = {}
    on_stack: set[str] = set()
    stack: list[str] = []
    groups: list[list[str]] = []
    counter = 0

    for root in sorted(graph):
        if root in index:
            continue
        work: list[tuple[str, list[str]]] = [
            (root, [child for child in sorted(graph[root]) if child in graph])
        ]
        index[root] = low[root] = counter
        counter += 1
        stack.append(root)
        on_stack.add(root)
        while work:
            node, children = work[-1]
            if children:
                child = children.pop()
                if child not in index:
                    index[child] = low[child] = counter
                    counter += 1
                    stack.append(child)
                    on_stack.add(child)
                    work.append(
                        (child, [c for c in sorted(graph[child]) if c in graph])
                    )
                elif child in on_stack:
                    low[node] = min(low[node], index[child])
                continue
            work.pop()
            if work:
                low[work[-1][0]] = min(low[work[-1][0]], low[node])
            if low[node] == index[node]:
                group = []
                while True:
                    member = stack.pop()
                    on_stack.discard(member)
                    group.append(member)
                    if member == node:
                        break
                if len(group) > 1:
                    groups.append(sorted(group))
    return groups


def cycle_edges(
    graph: dict[str, dict[str, set[str]]], group: list[str]
) -> list[str]:
    members = set(group)
    lines = []
    for source in group:
        for target in sorted(graph[source]):
            if target in members:
                where = ", ".join(sorted(graph[source][target]))
                lines.append(f"    {source} -> {target} from {where}")
    return lines


def purity_failures() -> list[str]:
    failures = []
    for path in source_files():
        module = module_of(path)
        relative = rel(path).as_posix()
        pure = module in PURE_MODULES or relative in PURE_FILES
        if not pure or path.name in ROOTS:
            continue
        for number, line in enumerate(production_lines(path), start=1):
            for needle, what in IMPURE.items():
                if needle in line:
                    failures.append(
                        f"{shown(path)}:{number}: `{module}` reaches "
                        f"{what} (`{needle}`); that belongs in an adapter module"
                    )
    return failures


def platform_failures() -> list[str]:
    """`libc` and `windows_sys` outside `procs`.

    Whole files, test code included: a test that spells an errno itself
    is a second copy of the table the module is supposed to own, and it
    is how the first copy got there.
    """
    failures = []
    for path in source_files():
        if module_of(path) == PLATFORM_MODULE:
            continue
        for number, raw in enumerate(
            path.read_text(encoding="utf-8").splitlines(), start=1
        ):
            line = strip_comments_and_strings(raw)
            for needle in PLATFORM_CRATES:
                if needle in line:
                    failures.append(
                        f"{shown(path)}:{number}: names `{needle}` "
                        f"outside `{PLATFORM_MODULE}.rs`, the one module that "
                        "owns a platform API"
                    )
    return failures


def main() -> int:
    try:
        check_members()
        graph = build_graph()
        impure = purity_failures()
        platform = platform_failures()
        features = feature_failures()
    except LayoutProblem as problem:
        print(problem, file=sys.stderr)
        return 1
    problems = 0

    for group in strongly_connected(graph):
        problems += 1
        print("module cycle: {" + ", ".join(group) + "}", file=sys.stderr)
        for line in cycle_edges(graph, group):
            print(line, file=sys.stderr)

    for failure in impure + platform + features:
        problems += 1
        print(failure, file=sys.stderr)

    if problems:
        print(
            f"{problems} architecture problem(s); see "
            "scripts/check-module-cycles.py for what is checked",
            file=sys.stderr,
        )
        return 1
    print(
        f"module graph: {len(graph)} modules, no cycles; "
        f"{len(PURE_MODULES)} pure modules and {len(PURE_FILES)} pure files "
        f"touch no ambient state; "
        f"only {PLATFORM_MODULE}.rs names a platform API"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
