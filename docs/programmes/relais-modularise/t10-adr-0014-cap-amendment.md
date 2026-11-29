+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["amont"]
+++
# Amend ADR-0014 so relais has no coordinator count cap

## Question

t06 decided that the `HeavyLocal` count cap is removed and that slots off
means no queue. ADR-0014 (`adr/0014-every-heavy-job-shares-one-queue.md`,
lines 77-78) says "relais's own coordinator cap stays". Write the amendment
that changes that line, in amont's own corpus, so the code story (t11) rests
on a decided record.

## Look at

- `adr/0014-every-heavy-job-shares-one-queue.md` (its amendment at lines
  92-98 shows the shape of an earlier change) and `docs/host-slots.md`.
- `docs/programmes/relais-modularise/t06-slots-off-meaning.md` in relais: the
  decision and its checked facts.
- How amont records an amendment (an `## Amendment` section or a new ADR
  that supersedes the line): follow its own convention.

## Answer looks like

- A merged amont pull request: the ADR amended, `greentopo`/adr checks green,
  and the decision's key still resolves (`greentopo resolve hooks.host-concurrency`).
- The amendment names the one consequence the person accepted: a slot
  directory that is unsafe or unsupported leaves relais heavy work unqueued,
  so relais must fail loudly there (t12).
- The Resolution links the merged PR.
