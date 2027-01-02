+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a real greenlift programme drive run checks the refused-report wording

## Question

The steely-cocoon fix (greenlift PR #1894) is covered by unit tests only. Does a
real `greenlift programme drive` pass print each of the three refused-report
wordings (branch present, branch absent, checkout unread) as the fix states?

## Look at

- The unit test `a_refused_report_names_the_local_branch_only_when_the_checkout_holds_it`.
- Run `greenlift programme drive <slug> --dry-run` on a map with a refused
  report, as the drive's own dry run does; a dry run says the refused line each time.

## Answer looks like

The Resolution quotes the refused-report line of each of the three cases from a
real run, with the command and its time, and names any case that does not print
its wording.

## Resolution

gist: a real drive prints all three refused-report wordings, but a branch whose ref file cannot be read is reported as absent

Run on 2027-01-02 with greenlift 0.129.0 built from `bc7ebfe92d`, on a scratch
map `p` with its own state and config directories. The session of
`t01-scratch` was launched by `greenlift programme launch` with a stand-in
launcher and ended with no report. Its report was refused through a
`fenced-<session>` marker written by hand: this build links no shared-state
client, so no second node exists and the line says `on another holder`, not a
node's name.

Command of the three cases: `greenlift programme drive p --dir . --dry-run`.
`<s>` is `dd270bae-ef95-43a4-bdd1-af7587965000`.

- Branch absent, 08:57:07Z:
  `greenlift: would refuse report of <s>: t01-scratch is on another holder; this checkout holds no local branch for it, so nothing is left unpushed here`
- Branch present, 08:57:08Z:
  `greenlift: would refuse report of <s>: t01-scratch is on another holder; its commits stay unpushed on local branch prog/p/t01-scratch`
- Checkout unread, 08:57:09Z:
  `greenlift: would refuse report of <s>: t01-scratch is on another holder; this checkout could not be read (git rev-parse exit 128), so any commits on local branch prog/p/t01-scratch may stay unpushed`

The unread case was forced with a `git` shim on `PATH` that exits 128 for
`rev-parse --verify -q refs/heads/prog/*` and passes every other call to git.

The same command without `--dry-run` printed the same three clauses after
`report of <s> refused:` (present 08:57:10Z, absent 08:57:11Z, unread
08:57:12Z, the said markers removed between them), and a fourth pass
(08:57:13Z) did not repeat the line.

All three print their wording. One case does not hold what the fix states, that
a checkout that cannot be read never reads as "none": with the branch present
and its loose ref file at mode 000 (08:57:22Z, dry run, no shim), the line said
`this checkout holds no local branch for it, so nothing is left unpushed here`.
`git rev-parse --verify -q` exits 1 for a ref it cannot read, as it does for a
missing one; a ref file holding garbage also exits 1.
