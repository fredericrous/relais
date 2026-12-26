+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Recognise shell test files in the added-test check

## Question


Filed 2026-12-26 by the fold of avian-poppy (homelab PR 2571).

relais's added-test check does not recognise shell test files, so a change
that adds one is read as adding no test.

## Look at

- The added-test check's file-name patterns.

## Answer looks like

A diff that adds a shell test file counts as adding a test.
