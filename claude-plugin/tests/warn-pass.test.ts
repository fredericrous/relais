// f167: an `amont run --stamp` whose only unstamped gates passed under `warn`
// exits 4 and greenlift counts it a pass. The event says so in
// `passed_under_warn`, and the timeline and pane read it through one
// predicate, `checkFailed`, instead of `exit !== 0`.

import { expect, test } from 'claude-code/testing'
import { applyEvent, checkFailed, emptyRun, type RunModel } from '../hooks/timeline.ts'
import { layoutPane } from '../hooks/pane.ts'

const T0 = Date.parse('2026-11-29T12:00:00Z')

const fold = (events: Record<string, unknown>[]): RunModel =>
  events.reduce((model, event) => applyEvent(model, event, T0), emptyRun('run-warn', T0))

const verifying = { kind: 'phase', state: 'verifying', reason: 'candidate_ready', detail: {} }
const started = (label: string) => ({ kind: 'check_started', label, argv: ['amont', 'run', '--stamp', label] })
const output = (label: string, text: string) => ({ kind: 'output', label, text, elided_bytes: 0 })
const ended = (label: string, exit: number, passed_under_warn?: unknown) => ({
  kind: 'check_ended',
  label,
  exit,
  duration_ms: 10,
  ...(passed_under_warn === undefined ? {} : { passed_under_warn }),
})
const accepted = { kind: 'phase', state: 'accepted', reason: 'accepted', detail: {} }
const failedOutcome = { kind: 'outcome', state: 'failed', summary: null, receipt: null }

const lastStep = (model: RunModel) => model.steps[model.steps.length - 1]
const entryTexts = (model: RunModel) => JSON.stringify(model)

test('a warn pass is no FAIL, names its gates, and its step closes done', () => {
  const model = fold([verifying, started('advice'), ended('advice', 4, ['pre-push-advice'])])
  const check = lastStep(model).checks[0]
  expect(check.passedUnderWarn).toEqual(['pre-push-advice'])
  expect(checkFailed(check)).toBe(false)
  const text = entryTexts(model)
  expect(text).toContain('advice · exit 4 · passed under warn: pre-push-advice')
  expect(text).not.toContain('FAIL advice')
  const closed = applyEvent(model, accepted, T0)
  expect(closed.steps.find(s => s.phase === 'verifying')?.state).toBe('done')
})

test('exit 4 without the field, with an empty one, or a malformed one is a FAIL and the step closes fail', () => {
  for (const field of [undefined, [], [3], 'pre-push-advice']) {
    const model = fold([verifying, started('advice'), ended('advice', 4, field)])
    const check = lastStep(model).checks[0]
    expect(check.passedUnderWarn).toBeUndefined()
    expect(checkFailed(check)).toBe(true)
    expect(entryTexts(model)).toContain('FAIL advice · exit 4')
    const closed = applyEvent(model, accepted, T0)
    expect(closed.steps.find(s => s.phase === 'verifying')?.state).toBe('fail')
  }
})

test('the field beside any exit but 4 is ignored: exit 1 stays a FAIL', () => {
  const model = fold([verifying, started('advice'), ended('advice', 1, ['pre-push-advice'])])
  const check = lastStep(model).checks[0]
  expect(check.passedUnderWarn).toBeUndefined()
  expect(checkFailed(check)).toBe(true)
  expect(entryTexts(model)).toContain('FAIL advice · exit 1')
})

test('a warn pass before a real failure: the pane shows the failing check, not the warn pass', () => {
  const model = fold([
    verifying,
    started('advice'),
    output('advice', 'advice line one\nadvice line two\nadvice line three\n'),
    ended('advice', 4, ['pre-push-advice']),
    started('unit'),
    output('unit', 'unit failed here\n'),
    ended('unit', 1),
    failedOutcome,
  ])
  const step = model.steps.find(s => s.phase === 'verifying')
  expect(step?.state).toBe('fail')
  const rows = layoutPane([model], { rows: 40, columns: 72, now: T0 })
  const errors = rows.filter((r: any) => r.color === 'error' && r.text.startsWith('  │ '))
  expect(errors.map((r: any) => r.text)).toEqual(['  │ unit failed here'])
})
