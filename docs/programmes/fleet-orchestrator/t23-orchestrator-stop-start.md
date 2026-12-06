+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t04-when-it-starts-a-drive"]
repos = ["relais"]
+++
# relais orchestrator stop and start, and a spend ceiling that trips stop

## Question

Add `relais orchestrator stop` and `start` (t04): a stop file under the
relais state directory that the tick reads before any session start,
resume or model run; pages still go out; running sessions are untouched.
Add a daily spend ceiling for everything the tick starts, read from
relais's own run accounting: when the day's spend passes it, the tick
writes the stop file with the reason and logs an at-once event, which t19
pages once it lands. Which figure relais
already records per session, and what the ceiling defaults to, is part of
the work; follow-ups f51's interactive spawn cap is the precedent.

## Look at

- t04's Resolution; `crates/relais/src/cli/` for the subcommand layout;
  relais's cost accounting; follow-ups f51.

## Answer looks like

A merged change; with the stop file present a killed scratch session is not
resumed, and is within one tick of `start`; a ceiling set below a scratch
run's cost writes the stop file with its reason.

## Resolution

gist: `relais orchestrator stop|start` writes and lifts `<state>/orchestrator/stop.json`; the tick (`programme watch`) and `programme launch` read it, and a UTC-day spend ceiling (default USD 25, `RELAIS_ORCHESTRATOR_DAILY_CEILING_MICROS`) summed from imported `orchestration_usage` rows of launched sessions writes the stop and an `events.jsonl` line.

- Figure: `orchestration_usage.cost_micros` of the sessions in launch records (live or started in the last two days), imported each acting tick; a lower bound, as the runner's `per_day_micros`.
- A stop skips resumes of dead drivers (claims are still freed) and makes `launch` exit 3 before the claim moves; running sessions are untouched. `start` records a lift so spend already allowed does not re-trip.
- t19 reads `events.jsonl` (`kill_switch_tripped`) to page.
