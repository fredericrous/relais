+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Launch hands greenbelay's owner record to the ticket session

## Question

Since f41 (#785), `relais programme claim` runs `greenbelay owner claim
--ticket <repo>/<slug>/<id>` for the calling session. `relais programme
launch` then hands relais's claim from the driver to a fresh ticket session,
but greenbelay's owner record still names the driver, which is alive. Each
claim the ticket session makes at a commit then gets exit 3 from greenbelay
and prints one warning. Should `launch` run `greenbelay owner release --ticket
<repo>/<slug>/<id>` for the driver when it hands the claim over, so that the
ticket session's first claim takes the record?

## Look at

- `f41-claim-calls-owner-claim.md`, Resolution: the follow-up and the pilot
- the claim handoff in `relais programme launch` (`src/programme/`), and
  where f41 calls `greenbelay owner claim`
- `greenbelay owner release --help`: whether it takes `--ticket` and a
  session to release for

## Answer looks like

A merged change: after a launch, `greenbelay owner show --ticket
<repo>/<slug>/<id>` names the ticket session once it has claimed, and the
ticket session's claims print no greenbelay warning. There is a test with a
stub greenbelay that records the release call. Without greenbelay, launch is
silent, as f41's claim is.
