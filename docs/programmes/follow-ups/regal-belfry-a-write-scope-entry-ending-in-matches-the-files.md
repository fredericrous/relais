+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a write_scope entry ending in / matches the files under it

## Question


A relais contract `write_scope` entry ending in `/` (`changes/`,
`crates/greenlift/src/cli/programme/drive/`) matched none of the files under it,
so run `run-663db88c8a0f8-163e` stopped on `scope_exceeded`. An entry ending in
`/` should match the directory and every file under it, or the contract should be
refused with that reason before the run starts.
(From sheer-grove's leftovers.)

## Look at

- the write-scope matcher and the contract check that reads `write_scope`.

## Answer looks like

A contract with `write_scope = ["changes/"]` lets a run write `changes/x.md`
without `scope_exceeded`, with a test that fails without the change; or the
contract is refused up front with a reason naming the entry.
