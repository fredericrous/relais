+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Require the `lint` check on main in branch protection

## Question

f153 found `main` unprotected. Add a branch protection rule (or ruleset) that requires `lint (fmt, clippy -D warnings)`, and decide whether `test`, `msrv` and the `programmes` job (f161: duplicate ticket ids, `scripts/check-programmes.sh`) join it; without that a red `programmes` run does not block a merge. The setting is the person's to apply: it changes who can merge.

## Look at

- `gh api repos/fredericrous/relais/branches/main/protection` (404 today).
- Job names in `.github/workflows/ci.yaml`; the push guards that refuse pushes to `main`.

## Answer looks like

A rule requiring the chosen checks, read back with the same `gh api` call; or a written reason to keep merge-when-green as the only gate.
