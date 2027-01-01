+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# red main since ebc01d5: lint cancelled

## Question

greenlift main's status has been red since ebc01d5, where the `lint` job ended `cancelled`. Inbox line (filed by the fold of dotted-lamp, greenlift PR #1926, whose session saw it at merge time):

> 2027-01-01 9770adb6 red main since ebc01d5: lint: cancelled

## Look at
- The `lint` job runs on main at and after ebc01d5 (`gh run list --branch main --workflow <lint>`), and their `conclusion`.

## Answer looks like
The cancelled run is explained (a superseded run, a runner not acquired, or a real failure), `lint` is re-run or fixed, and main's `lint` reads `success` on its current head.
