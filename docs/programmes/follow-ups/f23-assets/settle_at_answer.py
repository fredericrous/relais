#!/usr/bin/env python3
"""f23: do relais worker stops settle within 60 s of the dispatch's end?

Joins each relais worker dispatch (dispatch_started / dispatch_ended in
~/.local/state/relais/runs/*/events.jsonl) to its agent's stop by agent id:

  journal     the SubagentStop rows of ~/.local/state/relais/hook_journal.jsonl*
              (payload.background_tasks says what still ran at the stop)
  transcript  the agent's own transcript: where the journal has no row, the
              last end_turn inside the dispatch stands for the stop. In both
              cases a background Bash call (asked for, or moved there at the
              120 s limit) with no completion notice or kill by then is a
              shell of the worker's own: the journal's background_tasks has
              no owner field and also lists the session's shells

A stop belongs to the dispatch of its agent whose window holds it
(dispatch_started .. dispatch_ended + 5 s). lag = dispatch_ended - stop.

Also counts the worker results that carry the plugin's stop note, and the
attempts that ended TerminalResultMissing.

Usage: python3 -I settle_at_answer.py <from-iso> <to-iso> [--json out.json]
"""
import datetime as dt, glob, json, os, re, sys

HOME = os.path.expanduser("~")
STATE = f"{HOME}/.local/state/relais"
PROJECTS = f"{HOME}/.claude/projects"
NOTE = "relais plugin: the worker ended its turn with background work still running"


def ts(s):
    return dt.datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


def iso(t):
    return dt.datetime.fromtimestamp(t, dt.timezone.utc).strftime("%m-%d %H:%M:%S")


def dispatches(t_from, t_to):
    out = {}
    for ev in glob.glob(f"{STATE}/runs/run-*/events.jsonl"):
        run = os.path.basename(os.path.dirname(ev))
        for line in open(ev):
            if '"dispatch_' not in line and "TerminalResultMissing" not in line:
                continue
            try:
                e = json.loads(line)
            except ValueError:
                continue
            k = e["event"].get("kind")
            if k == "dispatch_started":
                out.setdefault(e["event"]["dispatch"], {}).update(
                    run=run, start=ts(e["at"]), kind=e["event"].get("agent_kind"),
                    model=e["event"].get("model"), attempt=e["event"].get("attempt"))
            elif k == "dispatch_ended":
                out.setdefault(e["event"]["dispatch"], {}).update(
                    run=run, end=ts(e["at"]), agent=e["event"].get("agent"),
                    outcome=e["event"].get("outcome"))
    return {d: v for d, v in out.items()
            if "start" in v and "end" in v and t_from <= v["end"] < t_to}


def journal_stops():
    stops, span = {}, [None, None]
    for f in sorted(glob.glob(f"{STATE}/hook_journal.jsonl*"), reverse=True):
        if f.endswith(".lock"):
            continue
        for line in open(f):
            if '"SubagentStop"' not in line:
                continue
            try:
                e = json.loads(line)
            except ValueError:
                continue
            p = e.get("payload") or {}
            t = ts(e["recorded_at"])
            span[0] = t if span[0] is None else min(span[0], t)
            span[1] = t if span[1] is None else max(span[1], t)
            if p.get("hook_event_name") != "SubagentStop":
                continue
            own = p.get("agent_id")
            others = [b for b in p.get("background_tasks") or []
                      if isinstance(b, dict) and b.get("id") != own and b.get("status") == "running"]
            shells = [b for b in others if b.get("type") not in ("subagent", "agent")]
            stops.setdefault(own, []).append(dict(at=t, shells=shells, others=others,
                                                  type=p.get("agent_type")))
    return stops, span


def transcript(agent):
    for f in glob.glob(f"{PROJECTS}/*/*/subagents/agent-{agent}.jsonl"):
        return f
    return None


BG_ID = re.compile(r"(?:Command running in background with ID: |moved to the background \(ID: )(\w+)")


def transcript_stop(path, t0, t1):
    """(time of the last end_turn in t0..t1, else of the last line there,
    [background shells the agent started by then with no end seen])."""
    last, answered, launched, ended = None, None, {}, set()
    uses = {}
    for line in open(path):
        try:
            e = json.loads(line)
        except ValueError:
            continue
        if "timestamp" not in e:
            continue
        t = ts(e["timestamp"])
        if t > t1:
            break
        if t >= t0:
            last = t
            if (e.get("message") or {}).get("stop_reason") == "end_turn":
                answered = t
        c = (e.get("message") or {}).get("content")
        if isinstance(c, str):
            for m in re.finditer(r"<task-id>(\S+?)</task-id>", c):
                ended.add(m.group(1))
            continue
        if not isinstance(c, list):
            continue
        for b in c:
            if not isinstance(b, dict):
                continue
            if b.get("type") == "tool_use":
                inp = b.get("input") or {}
                uses[b["id"]] = (b.get("name"), inp)
                if b.get("name") in ("KillShell", "TaskStop"):
                    ended.add(inp.get("shell_id") or inp.get("task_id"))
            elif b.get("type") == "tool_result":
                txt = b.get("content")
                if isinstance(txt, list):
                    txt = "\n".join(x.get("text", "") for x in txt if isinstance(x, dict))
                txt = txt or ""
                name, inp = uses.get(b.get("tool_use_id"), (None, {}))
                m = BG_ID.search(txt)
                if name == "Bash" and m:
                    launched[m.group(1)] = (inp.get("command") or "")[:120]
                for m in re.finditer(r"<task-id>(\S+?)</task-id>", txt):
                    ended.add(m.group(1))
                if name in ("BashOutput", "TaskOutput") and re.search(
                        r"<status>(completed|failed|killed)</status>", txt):
                    ended.add(inp.get("bash_id") or inp.get("task_id"))
            elif b.get("type") == "text":
                for m in re.finditer(r"<task-id>(\S+?)</task-id>", b.get("text", "")):
                    ended.add(m.group(1))
    return answered or last, {k: v for k, v in launched.items() if k not in ended}


def main():
    t_from, t_to = ts(sys.argv[1]), ts(sys.argv[2])
    disp = dispatches(t_from, t_to)
    stops, span = journal_stops()
    rows = []
    for did, d in sorted(disp.items(), key=lambda kv: kv[1]["end"]):
        if d.get("kind") not in (None, "worker"):
            continue
        row = dict(dispatch=did, run=d["run"], agent=d.get("agent"), outcome=d.get("outcome"),
                   model=d.get("model"), end=iso(d["end"]), wall=round(d["end"] - d["start"]))
        # The stop is the agent's last one inside the dispatch (a 5 s slack for
        # the two clocks); a later one belongs to the next dispatch of a repair.
        mine = [s for s in stops.get(d.get("agent"), []) if d["start"] <= s["at"] <= d["end"] + 5]
        path = transcript(d["agent"]) if d.get("agent") else None
        last, left = transcript_stop(path, d["start"], d["end"] + 5) if path else (None, {})
        row.update(shell=bool(left) if path else None, shells=list(left.values()),
                   session_tasks=0)
        if mine:
            s = mine[-1]
            row.update(source="journal", lag=round(d["end"] - s["at"], 1), stops=len(mine),
                       session_tasks=len(s["others"]))
        elif last is not None:
            row.update(source="transcript", lag=round(d["end"] - last, 1))
        else:
            row.update(source="none", lag=None)
        res = glob.glob(f"{STATE}/runs/{d['run']}/attempt-{d.get('attempt')}-result.txt")
        row["note"] = any(NOTE in open(f, errors="replace").read() for f in res)
        rows.append(row)
    if "--json" in sys.argv:
        json.dump(rows, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1)
    print(f"window {sys.argv[1]} .. {sys.argv[2]}; journal spans {iso(span[0])} .. {iso(span[1])} UTC")
    print(f"worker dispatches ended in window: {len(rows)}")
    for src in ("journal", "transcript", "none"):
        r = [x for x in rows if x["source"] == src]
        lag = [x for x in r if x["lag"] is not None]
        late = [x for x in lag if x["lag"] > 60]
        sh = [x for x in r if x["shell"]]
        print(f"  {src}: {len(r)} dispatches, {len(lag)} with a stop, "
              f"{len(late)} settle > 60 s late ({len([x for x in late if x['shell']])} with an own shell), "
              f"{len(sh)} with an own shell running at the stop "
              f"({len([x for x in sh if x['lag'] is not None and x['lag'] <= 60])} within 60 s), "
              f"max lag {max([x['lag'] for x in lag], default=None)}")
    print(f"  results carrying the plugin's stop note: {sum(x['note'] for x in rows)}")
    for x in rows:
        if x["shell"] or (x["lag"] is not None and x["lag"] > 60) or x["note"]:
            print("   ", x["end"], x["run"], x["agent"], x["source"], f"lag={x['lag']}",
                  f"outcome={x['outcome']}", f"note={x['note']}", x.get("shells"))


if __name__ == "__main__":
    main()
