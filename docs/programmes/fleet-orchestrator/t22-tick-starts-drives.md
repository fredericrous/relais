+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t05-adr-orchestrator-starts-drives", "t14-readers-honour-a-pause", "t15-watcher-holds-a-paused-driver", "t17-driver-lease", "t18-headless-driver-relay", "t23-orchestrator-stop-start"]
repos = ["relais"]
+++
# The tick starts the next eligible drive on the laptop

## Question

Implement t04 on the laptop: each tick, unless stopped (t23), pick the
eligible programmes in t04's order and, when no orchestrator driver runs and
load is under 2x cores, start one headless driver (t18) on the first, taking
its lease (t17).

## Look at

- t04's Resolution and the ADR of t05; `relais programme list --json`,
  `frontier`, `capacity`; `programme/launch/claude_code.rs`.

## Answer looks like

A merged change and a live proof: with one scratch programme ready, the
tick starts its driver within a minute, starts no second one, and starts
nothing while the stop file is present or the map is paused.
