# greenlift command line: viewers

## greenlift slots

```
greenlift slots [--once] [--ascii] [--width N] [--height N]
```

Shows the host slot holders (repository, command, age) and the queue behind
them (`#n`, repository, command, time waited), one block per pool, as a bar
of boxes: `[#]` busy, `[ ]` free. It never waits for the admission lock
(it takes it briefly when free), takes no slot and writes nothing to the slot
directory. For a greenlift job the command column holds a name for the check, not
its command line: `holdout` for a holdout, else the command's `name` in the
profile, else the gates of an `amont run --stamp` command, else the program's
file name and at most one plain word after it, with `setup: ` before a setup
step and at most 40 characters in all.

The block's title says how many slots are running (`1 of 3 running`); a lease
of weight 2 counts two. When the admission lock was busy the title says
`state unknown` instead. A holder's age counts from its
grant; `waited` is how long it queued before that. A row too long for the
width shows the repository's last component (the home directory is otherwise
`~`), then drops `waited`, then cuts the command.

While a slot is free, one row under the title says whether it is open:

- `2 free, shut: load 490 >= 14`: under automatic sizing with a slot held, a
  further job is admitted only while the one-minute load is below `cores + 4 x
  the holders' jobs`.
- `2 free, ramp: last start 12s ago`: the last admission was 12 seconds ago and admissions are
  spaced 60 seconds apart. The ramp is for the whole pool; a sibling of a
  holder skips it, and a heavier job at the head may still wait.
- `2 free`: neither applies (fixed sizing, no slot held, or the load cannot be
  read and no ramp runs).

The row is a reading, not a promise of when a waiting job runs.

`outside slots: N cargo commands` counts the `cargo` processes that `ps` lists
with no `cargo` ancestor and that no holder's process started. The list is
read at most every 5 seconds, with a 4 second limit. The row is left out when
`ps` fails or is too slow, when a held slot has no record, when the read failed or was
incomplete, and off Unix.

`event runs: 4 of 5 running`, the first row, counts the model runs the drive started
for events (a ticket's report, an end with no report, a drained map) that are alive
now, over every programme, against the host's cap for them: the slot cap plus the
session headroom. It is the count a drive pass uses before it starts one; a run older
than 6 hours is not counted. `GREENLIFT_DRIVE_SESSION_HEADROOM` set for the drive only,
or for the viewer only, gives them different caps.
`event runs: 4 of 5 (1 map unreadable)` means that one programme's record could not be
read and is not in the count; `--once` names it on stderr, as the full-screen row says
when it is wide enough. The row is read at most every 5 seconds. It is left out, never
zero, when the count or the cap is unknown (no state directory, its `drive` directory
cannot be listed, or the slot pool cannot be read) and while the slots shown are
stale.

`ticket sessions: 4 of 5 running`, the row under it, counts the live ticket sessions of
every programme against the host session cap. It is the count `greenlift programme capacity`
uses: the live `work` claims, less those of sessions launched into a cluster actor, which
use none of the host, plus each launched session whose process still runs and that no
counted claim names. `greenlift programme holders` lists claims only; `greenlift programme
watch --all` lists the running sessions too. Above the cap it
reads `ticket sessions: 10 of 5, over the cap`. When the claims cannot be read it says
`ticket sessions: not counted`, and `--once` gives the reason on stderr. Every command
that starts a ticket session asks for a place under this cap: the drive,
`greenlift programme relaunch` and `greenlift programme launch`. With no place the last two
start nothing and exit 3.

- On a terminal at both stdin and stdout it runs full-screen and refreshes
  every second. `?` lists the keys (any key closes the list), `q` quits, any
  other key answers "no such key; ? for help". A read that fails keeps the
  last frame, marked STALE in the header.
- With `--once`, or when stdin or stdout is not a terminal, it prints one plain
  frame without escape sequences and never reads stdin.
- `--width` and `--height` apply to the plain frame (else `COLUMNS`, `LINES`,
  the terminal's size, 80x24); on a terminal they need `--once`. Below 40x8
  the frame says the terminal is too small, with its size. Width counts
  characters, so wide glyphs (CJK, emoji) are not supported.
- `--ascii`, `GREENLIFT_GRAPH_ASCII=1`, `TERM=dumb` or a non-UTF-8 locale draw
  ASCII glyphs; `NO_COLOR` (any non-empty value) is the only colour switch,
  as for `programme graph`; here it also turns off bold and dim.

The tick keeps `greenlift slots` open in herdr's `orchestrator` space, tab
`slots`, pane `slots`. A closed pane is made again on the next tick; one that
exits before the next tick (an installed binary without `greenlift slots`) is
made again at most once per 5 ticks. Nothing is done when `GREENLIFT_HERDR=off`.
A tab or pane of that space that the tick did not make is never touched.

Exit codes: 0 done, 1 the slots could not be read, 2 usage, 128+n when a
signal ended it (130 for Ctrl-C).

## A running session with no claim

A launched session takes a host place while its process lives, whatever its
ticket's status or its claim (ADR-0027). `greenlift programme watch` lists one
that no live `work` claim names as a `ticket` row of its programme, `alive`, or
`silent` once its transcript is 30 minutes old. Every text row ends with a mark
field (the sixth, the seventh under `--all`): `ticket closed` when the ticket
reads closed on origin's last fetched default ref, `no claim` when it does not
or cannot be read, and `-` on any other row. `--json` has `"mark":
"ticket_closed"` or `"no_claim"` on such a row and no `mark` key on any other.

A listing also prints, on stderr, one line per marked row:

```
unclaimed <session>: pid <pid> still runs for <slug> <ticket> and takes a host place; look: `ps -ww -o etime,command -p <pid>`; if it shows this session and it hangs, `kill <pid>` frees the place
```

The line starts with `ended` for a session that wrote its end mark, still holds a
claim and still runs.
When a ticket could not be read, a line says why its session is marked `no claim`.

The row is only listed: `--end-dead` and `--resume` never free or resume it, and
no session is stopped. A hung session keeps its place until a person ends its
process. A session `watch` resumed runs under a pid its launch record does not
hold, so only its claim counts it.

A launch record that does not read is skipped and named on stderr by a plain
`watch`, which lists the rest and exits 0. With `--end-dead` or `--resume` it
stops with exit 1. The commands that count host places skip it too, and count
its session only through a claim.

## greenlift programme drive and tick while the API is unreachable

After a ticket session or an event run ends on a connection error, `drive` and
`tick` start no Mac ticket session and no event run until a probe answers. The
exit status is unchanged. `--dry-run` reads the gate and neither probes nor
writes. A ticket cut off this way is started again from the `salvage` tier,
ahead of the others in it. `drive --json` carries in `api_held` the line saying
why the gate holds this pass; `null` means no hold was reported (the gate is
clear or off, or the pass ended before reading it).

`GREENLIFT_API_PROBE=host:port` names the probe target, and
`GREENLIFT_API_PROBE=off` disables the gate. Unset, the target is the proxy of
`HTTPS_PROXY` or `https_proxy`, else `ANTHROPIC_BASE_URL`, else
`api.anthropic.com:443`. The proxy and the base URL are read from the `env` of
Claude Code's `settings.json` first, then from the environment. A
launchd tick reads the variable only after `greenlift install --watcher
--write`.

## greenlift programme drive and tick under a shared primary

With `shared_state = "local"`, the default, nothing here applies. With a shared
primary, `drive` and `tick` start each ready ticket on one node only; the rules
are in [shared-state.md](shared-state.md#tickets-under-a-shared-primary).

The lines they add, on stderr:

| Line | Meaning |
|---|---|
| `<slug> left <id> to <node>` | a peer has a cluster seat for the ticket |
| `<slug> <id> is held on <node>` | another node's session ended held; `next: on <node>, fix what held it, then greenlift programme rearm <slug> --held --ticket <id>` (the programme's full name when several repositories share the slug, as the printing node sees them; if `rearm` calls the slug ambiguous on `<node>`, use a name it lists). The lines stay until `<node>` starts the ticket. When the only hold is the one a `DONE` report's fold left, or a dirty worktree's with no held or ended event, `rearm --held` refuses the ticket, so that command does not release it (do not run it for the other ticket its refusal suggests) |
| `<slug> <id> is on <node>` | another node's session worked it; `next: on <node>, greenlift programme drive <slug>` |
| `<slug> <id> is running on <node>` | another node's session holds it now |
| `<slug> <id> is held by <session>` | the primary holds it; `next: greenlift programme holders` |
| `lease lost <slug> <id>: the row names <session>; two sessions may be on it` | a running session's row names another holder: one with a live hold (a session, or a `task:<scope>`), with `next: greenlift programme holders`; or a session another node launched, which may hold no lease, with `next: on <node>, greenlift programme drive <slug>` (from the next tick on, when the row changed during the pass). The tick and a drive run by hand each say a `lease lost` notice and its `next:` line once per ticket, holder and named node; a drive run by hand still shows, once, a line the tick already printed, except for a session already fenced (stopped, ended, or not this user's to signal), and the tick does not repeat a line a hand drive showed |
| `shared primary unread: <error>; nothing is started, resumed or folded` | the primary did not answer; `next: check the primary, then greenlift programme holders` |
| `<slug> <id> taken over from <node> (<session>): its lease lapsed` | the claim took a tick launch's lease that lapsed (30 minutes), or a hand launch's 8 hours after its last renewal |
| `<slug> <id> was not taken over: the row still names <node> (<session>): the clear could not be finished: <error>` | the claim reached its wall after its grant and before it cleared the old session from the row, and the primary refused the drive's own clear under that grant; the pass keeps the hold, which lapses and opens the row to a takeover again (a hand-launched row 8 hours after the claim, as for any hand lease); `next: after the hold lapses, greenlift programme drive <slug>`. When the drive clears it, it says the `taken over from` line instead |
| `<resource> was not taken over from <node> (<session>): <error>; the hold is kept until it lapses` | `programme claim`: the primary refused a takeover's own clear of the old session; the hold lapses and opens the row again rather than be given back. When the clear did not answer it reads `may have been taken over from <node> (<session>): the clear did not answer: <error>; ...`, since the write may still land; a lost lease says nothing |
| `<slug> <id> may have been taken over from <node> (<session>): the clear did not answer` | as above, but the drive's clear did not answer, so it may still land; the hold is kept as above; `next: check the primary, then greenlift programme holders` |
| `<slug> <id> may have been taken over from <node> (<session>): the claim did not answer and the primary was not read` | the claim reached its wall and the row could not be read back; any hold the claim took is kept until it lapses, and only this pass's claim file is deleted; `next: check the primary, then greenlift programme holders` |
| `could not delete the claim file of <id>: <error>; it counts against the host cap, and this node cannot claim the ticket, until its hold ends, up to 8 hours` | the drive kept the hold of a takeover claim and could not delete its claim file |
| `lease lost <slug> <id>: stopped <session> (pid <pid>); <node> holds the ticket` | this node's session lost its lease to a takeover; it was sent SIGTERM once; `next: on <node>, greenlift programme drive <slug>` |
| `lease lost <slug> <id>: <session> has or may have a terminal; it was not stopped` | the same, for a session a person may be at; `next: end that session; <node> holds the ticket` |
| `lease lost <slug> <id>: <session> (pid <pid>) had already ended` | the same, when the process was gone at the signal; no signal is sent again; `next: on <node>, greenlift programme drive <slug>`, or `next: greenlift programme holders` when the row names no node |
| `lease lost <slug> <id>: <session> was not stopped; permission denied for pid <pid>` | the same, when the pid is not this user's to signal; no signal is sent again; `next: check ps -ww -o user,command -p <pid>; if it is <session>, end it; <node> holds the ticket`, ending `greenlift programme holders names the holder` when the row names no node |
| `report of <session> refused: <id> is on <node>; its commits stay unpushed on local branch prog/<slug>/<id>` | a fenced session ended, or one whose row names another node's session (the line ends `this checkout holds no local branch for it, so nothing is left unpushed here` when the checkout lacks the branch, and `this checkout could not be read (<why>), so any commits on local branch prog/<slug>/<id> may stay unpushed` when git cannot say): no event is made of it and its branch is not pushed. The tick and a drive run by hand each say it once per session, and once more when another node is first named; a drive run by hand still shows, once, a line the tick already printed, and the tick does not repeat a line a hand drive showed |
| `lease lost <slug> <id>: could not stop <session> (pid <pid>): <error>` | the signal failed for another reason; each pass tries again, but says it once per holder and named node |
| `lease lost <slug> <id>: <session> was not stopped; its fence marker could not be written: <error>` | no signal is sent without its marker; each pass tries again, but says it once per holder and named node |

`greenlift native lease-fence --session <id> --cwd <dir>` is the plugin's check
before a tool call in a session `programme launch` started. It prints nothing on
stdout; exits 26 to 28 write one stderr line. It exits 0 when the lease is renewed, the state
is local, or the session has no launch record; 26 with `lease lost: <id> is held
by <holder>; this session must stop working on it`; 27 with `lease unconfirmed:
the shared state did not answer (<why>); this tool call waits until this node
reaches it` (a tick launch only; a hand launch goes on); 28 when the lease is lost
and the session's process has a terminal, or its terminal cannot be read. A lost
tick launch whose recorded process is gone exits 26; a hand launch's, 28. Exit 0
also for a repository with no `origin` the primary keys. An unreadable launch
record or repository key is an ordinary error, which lets the call run
unconfirmed; its `greenlift: ` line may continue on the lines below it (git's
own stderr, when reading the repository's `origin` failed).

A check that fails lets the call run, and the plugin says why in one transcript
line, not sent to the model: `lease not checked: <cause>; the tool
call runs, the next one asks again` (Claude Code puts `greenlift: ` before it). The cause is another exit code with the
command's own line joined with the lines below it, a command that did not run to its end, a session whose
directory is not known, or an environment or clock that could not be read. It is
one line of at most 160 characters of that text or the error (a longer
one keeps its first 100 and last 59; in a long exit-code cause the session's directory is first written `<cwd>`,
except in a `safe.directory` command), said once per session per 30 minutes for each kind of cause; an environment or
clock that could not be read is said once per plugin load. A lost-lease warning
(exit 28) that cannot be shown is logged as `lease warning not shown: <the
warning>; the tool call runs`.

`<session>` is the first 8 characters of the holder's id, or `task:<scope>` in
full for a task's hold. With an unread primary `drive` and `tick` exit 3, unless
something else already failed. A hand `drive` prints the outage line every
time; the tick prints it once per outage.

While a real relais state directory stands beside the default greenlift one and
`GREENLIFT_STATE_DIR` is not set, `drive` and `tick`, `--dry-run` included, exit 3
and write nothing, except that `tick` without `--dry-run` empties a
`watch/launchd.err` over 1 MiB. Run `greenlift migrate --dry-run`.

`--dry-run` reads the primary and prints the same lines, and writes nothing.
