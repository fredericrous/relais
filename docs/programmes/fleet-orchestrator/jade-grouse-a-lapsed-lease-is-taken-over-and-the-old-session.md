+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["homey-quill-each-tick-claims-a-ticket-on-the-primary-before"]
repos = ["relais"]
+++
# A lapsed lease is taken over and the old session is fenced

## Question

A tick-launched lease that lapses (30 minutes without a renewal) may be taken
over: a peer that can run the ticket claims it at a higher epoch and starts a
session from `origin/prog/<slug>/<id>`, or from the base when nothing was
pushed. A hand claim is left alone for 8 hours after its last renewal, as
today. Fence the old session four ways: the first thing a pass does is resume
its own rows and SIGTERM a session answered `lease_lost`; the relais
`PreToolUse` hook, for a tick-launched session whose last confirmed renewal is
30 minutes old by the wall clock, resumes the lease first and denies the tool
call on `lease_lost` or an unreachable primary; a report written under the old
epoch is refused; and no step force-pushes a `prog/` branch. A session with a
terminal attached is only warned.

## Look at

- lanky-bay's Resolution (point 3), homelab an-t11's Resolution.
- the relais hook's claim pass, `shared_state/node.rs` (`refresh_session`).

## Answer looks like

`cargo test -p relais --test fleet_takeover` passes with an injected clock: a
lapsed lease is taken over once; the old holder's next tool call is denied, its
report refused; with no taker, the old holder resumes and goes on.

## Resolution

gist: a lapsed tick lease is taken over once at a higher epoch, and the old session is fenced by the pass, the plugin hook, a refused report and no prog/ force-push.

- **Takeover** (`shared_state/tick.rs`, `node.rs`): a row is open when it names
  another node's running session whose hold expired (tick launch) or was last
  renewed 8 h ago (hand launch), judged on the row read before the claim. The
  claim clears the old session from the row and says `<slug> <id> taken over
  from <node> (<session>): its lease lapsed`.
- **Fence, four ways**: the pass renews first and marks then SIGTERMs a lost
  session's own process once (a terminal is only warned); the plugin's
  `tool.call` hook runs `greenlift native lease-fence` every 30 min of wall clock
  and denies on exit 26/27 (28 warns); a fenced or taken-over session's report is
  refused and its branch not pushed, by the drive and the stranded pass; the
  stranded pass no longer rebases a `prog/` branch under a shared primary.
- Verified: `cargo test -p greenlift --test fleet_takeover` (6 tests, FakeState
  clock), drive/hold/lease-fence/stranded unit tests, the plugin suite (658), and
  a piloted `greenlift native lease-fence` on this Mac (exit 0, no output).
- Plan: `docs/plans/2026-12-29-lapsed-lease-takeover.md`.
- Decided: the hand-run `launch` is fenced too (decided-by: agent (ADR-0080)).
