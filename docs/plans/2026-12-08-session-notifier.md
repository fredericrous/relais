---
status: active
branch: prog/fleet-orchestrator/t19-session-notifier
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t19-session-notifier
plan-id: p-01M9BAFS5M9BBKV2B4GD1XJC4Y
---
# The tick pages and posts a daily digest

## Review panel

👉 **Decide:** none — approve if one pager step after the drive, reading only `events.jsonl`, plus a code-written daily digest, is the whole channel.
📍 relais · 2 phases · 3 steps for you · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** permanent vs transient HTTP failures; torn-line and replaced-file cursor; curl tested for real through a test-only loopback constructor.
**Verdicts:** 4 approve-with-changes in both rounds; 10 carried into implementation; words 1413 → 1885 (×1.33, every addition answers a high finding); remove 0, merge 0.
📄 Full reviews: [2026-12-08-session-notifier.reviews.md](2026-12-08-session-notifier.reviews.md)

## Picture

```
programme tick: watch -> drive -> notify
  notify: orchestrator/events.jsonl (from its cursor) -> page each new
          ticket_held | session_given_up | kill_switch_tripped, once per
          kind + subject + UTC day -> Discord `sessions` webhook (curl)
        : once a day, after 08:00 local -> digest of the last UTC day:
          events.jsonl, drive/*/pass.log, watch/actions.log, relay
          submits, sessions/*.state, the day's spend snapshot
```

The tick gains a third step that pages new events once and posts one digest
a day, both to the `sessions` webhook.

## Goal

Build t08's channel, one only: a Discord webhook of its own for a
`sessions` channel. Its URL is in one file,
`<relais config>/discord-sessions-webhook` (by default
`~/.config/relais/discord-sessions-webhook`), owner-only, never a flag, an
argv entry or a log line. Each tick, after the drive, pages at once what
neither a rule nor a model run settles, and once a day posts a digest
written by code. No macOS banner.

## Non-goals

- t21's root-session pages (a dead root session given up, a stuck relay):
  t21 appends its own `session_given_up` lines to the same file, and this
  pager pages them unchanged.
- t28's `budget_warn` and `budget_downshift`: not paged here, counted in the
  digest. t28 adds them to the paged kinds when it lands.
- A homelab change: the cluster's webhooks stay in Vault through External
  Secrets; the laptop reads a file. The person may also keep the URL in
  Vault; nothing here reads it.
- A banner, a second channel, a retry queue beyond "not marked until 2xx". A post that lands but times out may page twice; accepted. The URL is validated to a safe charset before it goes into the curl config.

## Code review

- relais: backend, lang:rust, unix (tui left out: no screen changes)

## Behaviour

### The webhook file

- Path: `greenlift_core::paths::config_dir()/discord-sessions-webhook`, one
  line, an `https://discord.com/api/webhooks/...` (or `discordapp.com`) URL.
  Absent: notify does nothing, says so on stderr at most once a UTC day
  (a stamp in the notify state) naming the path and the setup steps, and the tick summary line reads `notify: off (no webhook file)` every tick. Group- or world-readable, or not an https
  Discord webhook URL: refused, one stderr line naming the path and the exact fix
  (`chmod 600 <path>`), never the content.
- The URL lives in a `WebhookUrl` newtype whose `Debug` prints
  `WebhookUrl(<redacted>)` and which has no `Display`.
- Post: `curl -sS --fail --proto =https --max-time 10 -K - --data-binary @<body file>
  -H 'Content-Type: application/json'`, the config on stdin holding only
  `url = "<url>"`. The body file is written 0600 under
  `<state>/orchestrator/notify/` and removed after; stale ones are removed at the start of each run. curl's stderr is
  reported with the URL replaced by `<webhook>`. The body sets
  `allowed_mentions: {"parse": []}` and caps `content` at 1,900 characters
  (Discord's cap is 2,000), cutting each list with `… and N more`.
- A `Poster` trait with the curl implementation and a test fake, which
  asserts the URL is in no argv and no error text. A pure `curl_args()` is unit-tested for no URL; a cargo integration test with a `TcpListener` covers one POST then none, and a 500 reply keeping the cursor. The loopback allowance is a test-only constructor, not an env var in the shipped path.

### Pages

- Source: `<state>/orchestrator/events.jsonl` only, read from a byte cursor
  in `<state>/orchestrator/notify.json` (written atomically, under a new
  `notify.lock` file (flock, try-acquire; tested): a busy lock skips this
  tick). The cursor moves only past `\n`-terminated lines (a torn tail waits for the next tick); a complete line that does not parse is skipped with one stderr note. A file shorter than the cursor, or whose first line's hash differs from the one kept (replaced), is read from 0, the dedup set still guarding. First run with no state: the cursor starts at the end
  of the file, so history is never paged.
- Paged kinds, each with its subject:
  - `ticket_held`: `programme/ticket`, plus the event key. Text names the
    ticket by its `# ` title (the drive adds `title` to the line it already
    appends; an older line without it falls back to the id) and
    `claude --resume <event session>`;
  - `session_given_up` (new, see below): the session id; text carries its
    reason and `claude --resume <session>`;
  - `kill_switch_tripped`: its `source` and its `at`. A trip is written once per stop, so each line is its own episode (a trip after a lift pages again); text carries the reason and `relais orchestrator start` to lift it.
- Identity: kind + subject + the UTC day of the line's `at`. A second line
  with the same identity is not paged; a held ticket of a new launch the
  same day has the same subject and is not paged again that day (the first
  page still stands; tested). Lines older than 24 h are skipped.
- A page is recorded in `paged` only after a 2xx. A 429, a 5xx or a network error keeps the cursor before the line, so the next tick tries again. A 401, 403 or 404 (the webhook is gone) stops this tick with the cursor kept. Any other 4xx (the body was refused) records that page as failed and moves on. Each failure prints one stderr line, `notify: post failed (HTTP <code>) for <kind> <subject>; <fix>`, and `notify.json` keeps `last_ok_at` and `last_error`. At most 5 pages a tick; the rest wait for the next tick.
  `paged` entries older than 2 days are dropped.
- New emitters of `session_given_up`, one structured line each, through one
  new `pub fn append_line(state_dir, &Value)` in `programme/orchestrator.rs`
  (drive's private `append_event` is replaced by it; watch has no writer today):
  - `watch`, where it says `Action::GaveUp` (already once only, through the
    stamp's `gave_up_at`): `{"kind":"session_given_up","source":"watch",
    "session":…,"programmes":[…],"reason":"resumed 3 times in 24 h"}`;
  - `drive`'s `say_given_up` (already once only, `failed_said`):
    `{"kind":"session_given_up","source":"drive","programme":…,
    "session":…,"ticket":…,"reason":"<n> event runs failed"}`.
  `actions.log` keeps its pinned format (f66) and is not parsed for pages.

### Digest

- Text: every page's first line is `<KIND> <subject> - <title or reason>`; commands go on their own lines. The digest header is `Digest for <D> (00:00-24:00 UTC)`.

- Once per completed UTC day D, at the first tick at or after 08:00 local
  time on a later day. First run: `digest_day` starts at yesterday, so
  nothing is backfilled. A tick that missed days posts only the last one.
- Spend: each notify run copies `spend.json`'s `{day, spend_micros}` into
  `notify.json`'s `spend_by_day` (2 days kept), so D's last figure survives
  the rollover. Shown as `spend (notional, lower bound): USD x.xx`, or
  `spend: not measured` when D has no snapshot.
- Sections, each from the day's lines (an absent file is an empty section,
  written `none`):
  - started: `launched <id> <session>` lines of every
    `<state>/drive/*/pass.log` (the drive now writes one per launch);
  - closed: `done <id>` lines (the drive now writes one when a DONE event
    run starts, the fold that closes the ticket);
  - held: `ticket_held` lines of `events.jsonl`;
  - given up and kill switch: their `events.jsonl` lines; budget lines
    counted by kind;
  - resumed: `resumed` lines of `<state>/watch/actions.log`;
  - relayed: `submit` lines of the clear-relay logs
    (`~/.local/state/greenbelay/clear-relay/*.jsonl`, files modified on or
    after D), counted;
  - attached sessions left waiting or idle, now: `<state>/sessions/*.state`
    whose last line is `waiting` or `idle`, entrypoint `cli`, pid alive
    (`session_state::marker`), listed by cwd's last component.
- `digest_day` is advanced only after a 2xx.

The notify pass takes `now` as a parameter so the 08:00 gate, the UTC rollover and the missed-days case are unit-tested.

### Command and wiring

- `relais programme notify [--dry-run] [--digest <YYYY-MM-DD>]`: one notify
  pass. `--dry-run` prints the exact bodies it would post to stdout (no URL) and writes nothing; every diagnostic goes to stderr. A malformed or future `--digest` day exits 2 with `expected YYYY-MM-DD, a day before today (UTC)`.
  `--digest <day>` posts that day's digest now, whatever the hour, and does
  not move `digest_day`. Exit 0 (also with no webhook file, a busy lock or nothing to page), 1 on a failed post or unreadable state, 2 on usage, 3 when the webhook file is refused (mode or shape).
- `programme tick` runs notify after the drive, whatever the watch or drive
  ended with, and also under the stop file (that is when a page matters).
  `tick --dry-run` skips it. Notify prints one summary line, `notify: N paged, digest posted|not due|off`; with a quiet flag it prints only errors. A notify failure makes the tick exit 1 only
  when watch and drive both succeeded, as watch's failure does.

## Verification

| Check | Input | Expected |
| --- | --- | --- |
| unit | fixture of 7 event lines (3 distinct identities, 1 older than 24 h, 8 pages' worth in a second case), fake poster | 3 posts; the second case posts 5 then 3 next tick; a forced failure leaves the cursor before the failed line |
| unit | fake poster: URL in no argv, no error, no Debug | assertions hold |
| unit | digest text from fixture logs, cut at 1,900 chars, empty sections `none` | golden text |
| unit | watch GaveUp and drive say_given_up append `session_given_up` once | one line each |
| pilot | a `TcpListener` on `127.0.0.1` as the webhook through the test-only constructor, the real curl, a `ticket_held` line, notify twice; then a 500 reply | one POST, then none; the 500 keeps the cursor; `--digest` one POST |
| live (person's webhook) | scratch `ticket_held`, notify twice; `--digest <day>` | one phone page, no second; one digest; recorded in the ticket |

## Phases

- [x] Phase 1 — notify, pages and digest: `crates/relais/src/programme/notify.rs`, `crates/relais/src/programme/mod.rs`, `crates/relais/src/cli/programme/notify.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/src/cli/programme/drive.rs`, `crates/relais/src/cli/programme/watch.rs`, `changes/session-notifier.md`
- [ ] Phase 2 — live proof, once the webhook file exists: `docs/programmes/fleet-orchestrator/t19-session-notifier.md`

### 🧑 Your steps

- Create a `sessions` text channel in the homelab Discord server, then its webhook (channel settings, Integrations, Webhooks, New Webhook) — because only the server owner can.
- Set that channel's notifications to "All Messages" on the phone — because a webhook post in a muted-default channel does not push.
- `install -d -m 700 ~/.config/relais && install -m 600 /dev/null ~/.config/relais/discord-sessions-webhook && pbpaste > ~/.config/relais/discord-sessions-webhook` with the webhook URL copied — because the URL is a secret the agent never holds.

## Decision log

- Identity is kind + subject + UTC day (not the event key alone): the ticket
  says "a second identical event the same day does not" page. A kill-switch
  trip carries its `at` in its subject: each trip follows a lift, so each is
  a new episode (the live file holds five on 2026-12-08, each after a lift).
- Growth past ×1.25 (1413 → about 1900 words) taken without the person, in a
  drive: every addition answers a high finding (a permanent 4xx blocking all
  pages, a torn line, the secret's charset, curl tested for real).
- Volume: at most 5 posts a tick plus 1 digest a day, far under Discord's webhook limit (about 5 requests per 2 s); an HTTP 429 counts as a failed post and keeps the cursor.
- Delivery is at-least-once: a crash or a timeout between a 2xx and the state write posts again.
- The digest's spend is snapshotted each tick: `spend.json` holds only the
  day being measured.

## Record (Phase 1, 2026-12-08)

| Check | Input | Expected | Actual |
| --- | --- | --- | --- |
| unit | `cargo test -p relais --lib notify` | green | 12 passed |
| unit + pilot | `cargo test -p relais --bins notify` (fake poster; real curl to a loopback listener through `run`) | one POST, then none; a 500 keeps the cursor; a forced `--digest` posts once and leaves `digest_day` | 12 passed |
| integration | `programme_watch`, `programme_drive` | one `session_given_up` line per give-up; `launched`/`done` in pass.log | green in the commit gate (32 checks) |
| pilot (CLI) | `relais programme notify` on a scratch state, no webhook file | `notify: off (no webhook file)`, exit 0 | as expected |
| pilot (CLI) | `--dry-run` with a held line | the page body on stdout, nothing written | as expected |
| pilot (CLI) | webhook file mode 0644 | refused, exit 3; after `chmod 600` it is read | as expected |
| pilot (CLI) | `--digest 12/07/2026` | usage error, exit 2 | as expected |
| live | the person's webhook | one phone page, no second, one digest | not run: no `sessions` webhook yet; Phase 2, recipe in the ticket |

Outcome: Phase 1 merged code; the ticket stays open (mode hitl) until the
person creates the webhook and Phase 2 records the phone proof.

## Implementation review

- Round 1 (opus implementation-review; sonnet backend, lang:rust, unix): 10 + 17 findings, all fixed in `fix(programme): notify review round 1`.
- Delta 1: approve-with-changes; the forced-digest test leg, a `value` rename, an unreadable-events test, a signal seen at close and the watch parent error were fixed in round 2.
- Delta 2 on `8a7350c15`: implementation-review, lang:rust and unix approve; backend approve-with-changes, lows only.
- Carried (low): a watch append-failure test; signal paths untested (a process-global handler); two style nits in `notify_command` (or-pattern, duplicated failure closure).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=002fe54e086e -->
