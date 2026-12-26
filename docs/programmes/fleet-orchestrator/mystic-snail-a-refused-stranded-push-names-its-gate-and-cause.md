+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A refused stranded push names its gate and cause

## Question

When `greengate land` refuses a stranded push, the pass records only the
gate's banner, not which gate refused or why. On 2026-12-25 five pushes
were refused this way (duro-app `feat/one-invitation`, greenrack
`prog/follow-ups/f456-fold`, greenspotter `prog/follow-ups/fold-inland-lake`,
homelab-preview-operator `prog/follow-ups/t114-oidc-secret-name-single-source`,
relais `docs/file-admission-ticket`), and the session the second failure
goes to starts without the cause. Filed from lemon-cave's closing answer
(PR #1399).

## Look at

- The push step of `programme::stranded` and how it captures
  `greengate land`'s output.
- What `greengate land` prints on a refusal (gate id, failing command).

## Answer looks like

- The recorded failure and the `events.jsonl` line name the refusing gate
  and the tail of its output.
- A fixture test with a fake `greengate land` that refuses on a named gate.
