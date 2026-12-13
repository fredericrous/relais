+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greengate"]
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

## Resolution

Closed 2026-11-30: [greenharness/greengate#586](https://github.com/greenharness/greengate/pull/586),
merged as `e544b796e`.

- ADR-0014's line "relais's own coordinator cap stays" is kept and annotated
  as amended, and a new `## Amendment, 2026-11-30` section follows the
  2026-11-07 one. relais keeps no count cap: with slots on, the host slots are
  the only cap; with `greengate.hostSlots 0` there is no queue.
- It names the accepted consequence: slots off involuntarily (an unsupported
  platform, an unsafe slot directory) leaves relais heavy work unqueued, so
  relais must fail loudly there (t12). The `HeavyLocal` request stays.
- `greentopo resolve hooks.host-concurrency --scope hook-binary` returns
  ADR-0022 `active` before and after. Without `--scope` it says `undecided`
  on main too: the key is scoped to `hook-binary`. CI's "architecture
  decisions resolve" passed.
- ADR-0021 lines 26 and 35 still mention the cap as history and as what
  `logical_cores()` serves; t11 updates that note when the code goes.
- Done by hand, not through relais: a relais run on it waited 600 s on a full
  disk, and its candidate named the old key `amont.hostSlots`.
