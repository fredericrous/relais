+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The unreadable-checkout warning in watch no longer offers --dir

## Question

The `checkout <path> of <repo> not read` warning in
`crates/greenlift/src/cli/programme/watch.rs` (`checkout_of`) no longer offers
`--dir <its checkout>`. That misleads when the unreadable directory only shares
the repository's name. Found by nomad-cocoa's implementation review (low,
left unfixed, PR #1718).

## Answer looks like

The warning ends with "repair it, or run greenlift programme watch <slug> --dir
<its checkout>", with a test on the text.
