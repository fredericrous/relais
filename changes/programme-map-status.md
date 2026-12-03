A programme map may open with a TOML front matter block (`+++`, `status`,
`approved`) whose `status` is `proposed`, `approved`, `standing`, `abandoned`
or `done`, and only an approved, standing or legacy (no front matter) map is
selected and claimed (ADR-0095). `relais programme next` and the session-start
listing skip any other map, and the listing names the proposed ones as
awaiting approval; `next --from <repo>:<slug>` on one exits 22 with
`<slug> is <status>: <next step>` on stderr, and `--from` naming a map with invalid front
matter exits 2 (any other invalid map is reported on stderr, marks the
ready-elsewhere list partial and leaves the exit at 22) with a line naming `relais programme check <map dir>`. `relais programme claim` and `adopt` check the
map first: `claim` on a proposed or abandoned map, or one with invalid
metadata, exits 8 with an empty stdout and the reason on stderr, and `adopt`
skips such tickets with the same line, which ends with a hint to
`git fetch origin` when the map was read from a ref; a done map is a record and still
claims. `relais programme list` ends each row with the status (`legacy` when
there is no block, `invalid` when it is unreadable) and adds `status` to its
JSON. `relais programme check` exits 2 with `path:line` for invalid front
matter and warns about a map with no status and a done map with open tickets.
No caller in `crates/relais/src` reads `programme claim` exit 8 as anything
else. The `programme` skill charts a map as `proposed` and asks the person to approve it in a new Approve step before the drive starts.
