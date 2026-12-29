A Ctrl-C during `greenlift programme drive --all` while a `git remote get-url
origin` hangs now ends the drive within a second, with exit 130 and no `git`
left running, dry run included. Before, a real drive waited out the read's
20 s wall per hung checkout, and a dry run died at once and left that git
running.
