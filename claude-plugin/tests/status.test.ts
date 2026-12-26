import { expect, test } from 'claude-code/testing'
import { appendOutput, latestOutput, MAX_OUTPUT_LINES, formatCost, rebuildRuns, applyEvent, applyLine, reconcileStatus, emptyRun, outcomeText, statusReply } from '../hooks/timeline.ts'
import { wrapWords } from '../hooks/pane.ts'
import sevenTimeline from './fixtures/status-seven-phases.timeline.ts'
import sevenFrozen from './fixtures/status-seven-phases.frozen.ts'
import capturedTimeline from './fixtures/status-captured-run.timeline.ts'
import capturedFrozen from './fixtures/status-captured-run.frozen.ts'
import { nativeCalls, scriptedEngine, settle, spawnLine, startedRun, turn } from './support.ts'

const result = (stdout: string, exitCode = 0) => ({ exitCode, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false })

const ev = (run: string, seq: number, event: Record<string, unknown>) => ({
  greenlift: 'event',
  run,
  seq,
  at: `2026-10-06T11:00:0${seq}Z`,
  event,
})

const timelineOf = (run: string, current: Record<string, unknown> | undefined, events: unknown[] = []) => ({
  run,
  events: events.length > 0 ? events : [ev(run, 0, { kind: 'phase', state: 'running', reason: 'worker_dispatched', detail: {} })],
  ...(current ? { current } : {}),
})

const NOW = Date.parse('2026-10-06T12:00:00Z')

test('rebuildRuns with {runs:[...]} builds one model per run', () => {
  const models = rebuildRuns(
    { runs: [timelineOf('run-a', { state: 'running', session: 's1' }), timelineOf('run-b', { state: 'running', session: 's1' })] },
    NOW,
  )
  expect(Object.keys(models).sort()).toEqual(['run-a', 'run-b'])
  expect(models['run-a'].session).toBe('s1')
  expect(rebuildRuns({ runs: [] }, NOW)).toEqual({})
})

test('a terminal current.state with no outcome event is folded as ended, with its reason', () => {
  const models = rebuildRuns(
    { runs: [timelineOf('run-a', { state: 'interrupted', reason: 'run run-a interrupted: its driver (pid 7) is gone' })] },
    NOW,
  )
  expect(models['run-a'].outcome?.state).toBe('interrupted')
  expect(models['run-a'].outcome?.reason).toContain('driver (pid 7) is gone')
  expect(models['run-a'].endedAt).toBe(NOW)
})

test('a stalled current is a plain-text hint on a live run', () => {
  const models = rebuildRuns({ runs: [timelineOf('run-a', { state: 'running', stalled: true, silent_seconds: 725 })] }, NOW)
  expect(models['run-a'].stalled).toBe('no events for 12m')
})

test('statusOf never returns another session’s run unless asked by id, and then marks it foreign', async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  await $.session.start({ cwd: '/repo', surface: 'terminal', isInteractive: true })
  await settle(engine)
  engine.script.runResult = (argv: string[]) => {
    if (argv[2] !== 'status') return result('')
    if (argv[3] === '--session') {
      expect(argv[4]).toBe('session-1')
      return result(JSON.stringify({ runs: [timelineOf('run-mine', { state: 'accepted', session: 'session-1' })] }))
    }
    return result(JSON.stringify(timelineOf('run-other', { state: 'accepted', session: 'session-2' })))
  }
  const list = JSON.parse((await $.tool.call({ tool: 'mcp__greenlift__status' })).result)
  expect(list.runs.map((r: any) => r.run)).toEqual(['run-mine'])
  const asked = JSON.parse((await $.tool.call({ tool: 'mcp__greenlift__status', run: 'run-other' })).result)
  expect(asked[0].run).toBe('run-other')
  expect(asked[0].foreign).toBe(true)
  expect(asked[0].session).toBe('session-2')
  const again = JSON.parse((await $.tool.call({ tool: 'mcp__greenlift__status' })).result)
  expect(again.runs.map((r: any) => r.run)).toEqual(['run-mine'])
  expect(list.runs[0].foreign).toBeUndefined()
})

test('statusOf refreshes a live model from the ledger before it replies', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', JSON.stringify(ev('run-live', 0, { kind: 'phase', state: 'running', reason: 'x', detail: {} })) .replace('"greenlift":"event"', '"greenlift":"event"') + '\n')
  await settle(engine)
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'status' ? result(JSON.stringify(timelineOf('run-live', { state: 'interrupted', reason: 'its driver is gone' }))) : result('')
  // The list reply refreshes it first, then the reply by id shows the reason.
  const list = JSON.parse((await $.tool.call({ tool: 'mcp__greenlift__status' })).result)
  expect(list.runs[0].outcome).toBe('interrupted')
  const [run] = JSON.parse((await $.tool.call({ tool: 'mcp__greenlift__status', run: 'run-live' })).result)
  expect(run.outcome.state).toBe('interrupted')
  expect(run.outcome.reason).toBe('its driver is gone')
})

test('status refuses an offset that is not a whole number of at least 0', async ($: any, on: any) => {
  await startedRun($, on)
  for (const offset of [-1, 1.5, '10']) {
    const reply = await $.tool.call({ tool: 'mcp__greenlift__status', offset })
    expect(reply.deny).toContain('offset')
  }
})

test('the cancel tool runs native cancel with --run and --session and returns its line', async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  await $.session.start({ cwd: '/repo', surface: 'terminal', isInteractive: true })
  await settle(engine)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'cancel' ? result('run run-x cancelled\n') : result(''))
  const reply = await $.tool.call({ tool: 'mcp__greenlift__cancel', run: 'run-x' })
  const [call] = nativeCalls(engine.calls, 'cancel')
  expect(call.argv).toEqual(['greenlift', 'native', 'cancel', '--run', 'run-x', '--session', 'session-1'])
  expect(reply.result).toContain('run run-x cancelled')
  expect(reply.result).toContain('exit status: 0')
})

test('a cancelled run’s dispatches are stopped in the store: no late stopped is sent', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', JSON.stringify({ greenlift: 'event', run: 'run-c', seq: 0, at: '2026-10-06T12:00:00Z', event: { kind: 'phase', state: 'running', reason: 'x', detail: {} } }) + '\n')
  engine.stream.push('stdout', spawnLine('d1'))
  await settle(engine)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'cancel' ? result('run run-c cancelled\n') : result(''))
  await $.tool.call({ tool: 'mcp__greenlift__cancel', run: 'run-c' })
  // A turn makes the agent's end an end: without one, nothing is sent
  // either way and the test could not tell the two cases apart.
  await $.turn.complete(turn('agent-1', { input_tokens: 1, output_tokens: 1 }))
  engine.agents[0].status = 'completed'
  await engine.clock.advance(4000)
  await settle(engine)
  expect(nativeCalls(engine.calls, 'stopped').length).toBe(0)
})

test('a cancel still pending leaves the dispatches open: the driver still gets its stopped', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', JSON.stringify({ greenlift: 'event', run: 'run-c', seq: 0, at: '2026-10-06T12:00:00Z', event: { kind: 'phase', state: 'running', reason: 'x', detail: {} } }) + '\n')
  engine.stream.push('stdout', spawnLine('d1'))
  await settle(engine)
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'cancel' ? result('cancel requested; the driver has not ended yet\n') : result('')
  await $.tool.call({ tool: 'mcp__greenlift__cancel', run: 'run-c' })
  // A turn makes the agent's end an end: without one, nothing is sent
  // either way and the test could not tell the two cases apart.
  await $.turn.complete(turn('agent-1', { input_tokens: 1, output_tokens: 1 }))
  engine.agents[0].status = 'completed'
  await engine.clock.advance(4000)
  await settle(engine)
  expect(nativeCalls(engine.calls, 'stopped').length).toBe(1)
})

test('onTurn sends the dispatch’s cumulative usage to native usage', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', spawnLine('d1'))
  await settle(engine)
  await $.turn.complete(turn('agent-1', { input_tokens: 100, output_tokens: 10 }))
  await $.turn.complete(turn('agent-1', { input_tokens: 20, output_tokens: 5 }))
  await settle(engine)
  const sent = nativeCalls(engine.calls, 'usage')
  expect(sent.length).toBe(2)
  expect(sent[1].argv).toEqual(['greenlift', 'native', 'usage', '--dispatch', 'd1'])
  expect(sent[1].payload.agent).toBe('agent-1')
  expect(sent[1].payload.turns).toBe(2)
  expect(sent[1].payload.usage.input_tokens).toBe(120)
  expect(sent[1].payload.usage.output_tokens).toBe(15)
  expect(Array.isArray(sent[1].payload.message_ids)).toBe(true)
})

test('formatCost shows unpriced (<model>) when the cost event carries an unpriced reason', () => {
  const m = applyEvent(emptyRun('r', 0), { kind: 'cost', booked: null, completeness: 'unknown', unpriced_reason: 'gpt-x has no [[pricing.models]] entry' }, 1)
  expect(formatCost(m.cost)).toBe('unpriced (gpt-x)')
  const hostile = applyEvent(emptyRun('r', 0), { kind: 'cost', booked: null, completeness: 'unknown', unpriced_reason: `\u001b[31m${'m'.repeat(60)} has no entry` }, 1)
  expect(formatCost(hostile.cost)).toBe(`unpriced (${'m'.repeat(40)})`)
  expect(formatCost({ booked: null, completeness: 'unknown' })).toBe('unknown')
})

test('a long reason wraps at a word boundary within 80 columns', () => {
  const reason = 'run run-x interrupted: its driver (pid 4242) is gone; the worktree is kept, `greenlift resume --retire run-x` removes it'
  const rows = wrapWords(reason, 80, '        ')
  expect(rows.length).toBeGreaterThan(1)
  for (const row of rows) expect(row.length).toBeLessThanOrEqual(80)
  expect(rows.map(r => r.trim()).join(' ')).toBe(reason)
})

const reviewEvents = (run: string) => [
  ev(run, 0, { kind: 'phase', state: 'running', reason: 'x', detail: {} }),
  ev(run, 1, { kind: 'outcome', state: 'needs_review', receipt: null }),
]
const salvaged = { resolution: 'decision_salvaged', actor: 'orchestrator' }

test('rebuildRuns shows a decision answered after the run stopped', () => {
  const models = rebuildRuns(
    timelineOf('run-a', { state: 'accepted_by_person', decision: salvaged }, reviewEvents('run-a')),
    NOW,
  )
  const reply = statusReply(models['run-a'], NOW)
  expect(reply.phase).toBe('accepted_by_person')
  expect(reply.outcome?.state).toBe('accepted_by_person')
  expect(reply.outcome?.answer).toEqual({ resolution: 'decision_salvaged', actor: 'orchestrator' })
  expect(outcomeText(models['run-a'].outcome!)).toContain('(decided: decision_salvaged by orchestrator)')
})

test('a run whose decision is still open keeps its needs_review state', () => {
  const models = rebuildRuns(
    timelineOf('run-a', { state: 'needs_review', decision: { resolution: null, actor: null } }, reviewEvents('run-a')),
    NOW,
  )
  expect(models['run-a'].outcome?.state).toBe('needs_review')
  expect(models['run-a'].outcome?.answer).toBeUndefined()
})

const doneLine = (run: string, outcome: string) => JSON.stringify({ greenlift: 'done', run, outcome }) + '\n'

test('statusOf refreshes a model that awaits a person and replies with the answered state', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', JSON.stringify(ev('run-nr', 0, { kind: 'phase', state: 'running', reason: 'x', detail: {} })) + '\n')
  engine.stream.push('stdout', doneLine('run-nr', 'needs_review'))
  await settle(engine)
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'status'
      ? result(JSON.stringify(timelineOf('run-nr', { state: 'accepted_by_person', decision: salvaged }, reviewEvents('run-nr'))))
      : result('')
  const before = nativeCalls(engine.calls, 'status').length
  const [run] = JSON.parse((await $.tool.call({ tool: 'mcp__greenlift__status', run: 'run-nr' })).result)
  const calls = nativeCalls(engine.calls, 'status').slice(before)
  expect(calls.some((c: any) => c.argv.join(' ') === 'greenlift native status --run run-nr')).toBe(true)
  expect(run.phase).toBe('accepted_by_person')
  expect(run.outcome.state).toBe('accepted_by_person')
  expect(run.outcome.answer.resolution).toBe('decision_salvaged')
})

test('statusOf does not refresh a terminal model that awaits no person', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', JSON.stringify(ev('run-ok', 0, { kind: 'phase', state: 'running', reason: 'x', detail: {} })) + '\n')
  engine.stream.push('stdout', doneLine('run-ok', 'accepted'))
  await settle(engine)
  engine.script.runResult = () => result('')
  // The run itself is not asked about; the session-wide poll that looks for
  // successor intents is a different call.
  const aboutRuns = () => nativeCalls(engine.calls, 'status').filter(c => c.argv.includes('--run')).length
  const before = aboutRuns()
  const [run] = JSON.parse((await $.tool.call({ tool: 'mcp__greenlift__status', run: 'run-ok' })).result)
  expect(run.outcome.state).toBe('accepted')
  expect(aboutRuns()).toBe(before)
})

test('an environment_warning event is rendered as a text line', () => {
  const model = applyEvent(
    emptyRun('run-w', NOW),
    { kind: 'environment_warning', what: 'claude_code_version_unchecked', detail: '`claude --version` did not answer within 30s (machine busy?)' },
    NOW,
  )
  expect(model.events.map(e => e.text).join('\n')).toContain('warning · claude_code_version_unchecked')
  expect(model.events.map(e => e.text).join('\n')).toContain('did not answer within 30s')
})

const withCost = (run: string, revision: number, micros: number, state = 'running') => ({
  ...timelineOf(run, { state, cost_total: { micros, completeness: 'actual' } }),
  revision,
})

test('out-of-order status responses: the newer revision wins', () => {
  const base = rebuildRuns(withCost('run-a', 4, 400), NOW)['run-a']
  expect(base.cost?.booked).toBe(400)
  const stale = withCost('run-a', 2, 200)
  const model = reconcileStatus(base, stale)
  expect(model.cost?.booked).toBe(400)
  expect(model.revision).toBe(4)
  expect(reconcileStatus(base, withCost('run-a', 7, 700)).cost?.booked).toBe(700)
  expect(reconcileStatus(base, withCost('run-a', 4, 999)).cost?.booked).toBe(400)
})

test('replaying the same events twice leaves the cost equal to the ledger total', () => {
  const cost = (seq: number) => ev('run-a', seq, { kind: 'cost', booked: 100, completeness: 'actual' })
  const events = [cost(0), cost(1)]
  let models = rebuildRuns({ ...timelineOf('run-a', undefined, events) }, NOW)
  models = { ...models, ...rebuildRuns({ ...timelineOf('run-a', undefined, events) }, NOW) }
  let model = models['run-a']
  for (const line of [...events, ...events]) {
    model = applyLine({ 'run-a': model }, line, NOW)['run-a']
  }
  expect(model.cost?.booked).toBeGreaterThan(200)
  model = reconcileStatus(model, withCost('run-a', 1, 200))
  expect(model.cost?.booked).toBe(200)
  // Lines the status had read add nothing; a newer one adds on top.
  for (const line of [...events, cost(2)]) model = applyLine({ 'run-a': model }, line, NOW)['run-a']
  expect(model.cost?.booked).toBe(300)
})

test('status requests are coalesced to one in flight per run, with a 5 s timeout', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', JSON.stringify(ev('run-live', 0, { kind: 'phase', state: 'running', reason: 'x', detail: {} })) + '\n')
  await settle(engine)
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'status' ? result(JSON.stringify(withCost('run-live', 3, 300))) : result('')
  await Promise.all([
    $.tool.call({ tool: 'mcp__greenlift__status' }),
    $.tool.call({ tool: 'mcp__greenlift__status' }),
    $.tool.call({ tool: 'mcp__greenlift__status' }),
  ])
  const calls = nativeCalls(engine.calls, 'status').filter((c: any) => c.argv.includes('run-live'))
  expect(calls.length).toBe(1)
  expect(calls[0].init?.timeoutMs).toBe(5000)
})

// Twenty runs of this session: the first twelve are live, the rest accepted.
const twentyRuns = () =>
  Array.from({ length: 20 }, (_, i) => {
    const run = `run-${String(i).padStart(2, '0')}`
    const at = `2026-10-06T11:${String(i).padStart(2, '0')}:00Z`
    const events = [{ greenlift: 'event', run, seq: 0, at, event: { kind: 'phase', state: 'running', reason: 'worker_dispatched', detail: {} } }]
    return timelineOf(run, { state: i < 12 ? 'running' : 'accepted', session: 'session-1' }, events)
  })

const listTwenty = async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  await $.session.start({ cwd: '/repo', surface: 'terminal', isInteractive: true })
  await settle(engine)
  engine.script.runResult = (argv: string[]) =>
    argv[2] !== 'status'
      ? result('')
      : argv[3] === '--session'
        ? result(JSON.stringify({ runs: twentyRuns() }))
        : result(JSON.stringify(twentyRuns().find(t => t.run === argv[4]) ?? {}))
}

test('status without run is a bounded summary: 10 entries, live first, more and waiting counted', async ($: any, on: any) => {
  await listTwenty($, on)
  const text = (await $.tool.call({ tool: 'mcp__greenlift__status' })).result
  expect(new TextEncoder().encode(text).length).toBeLessThanOrEqual(6144)
  const reply = JSON.parse(text)
  expect(reply.runs.length).toBe(10)
  expect(reply.more).toBe(10)
  expect(reply.waiting).toBe(12)
  expect(reply.next_offset).toBe(10)
  expect(reply.runs.every((r: any) => r.outcome === null)).toBe(true)
  expect(Object.keys(reply.runs[0]).sort()).toEqual(['attempt', 'cost', 'outcome', 'phase', 'run'])
})

test('status pages with offset: every run once, each page bounded, next_offset absent on the last', async ($: any, on: any) => {
  await listTwenty($, on)
  const seen: string[] = []
  let offset: number | undefined = 0
  let pages = 0
  while (offset !== undefined) {
    const text = (await $.tool.call({ tool: 'mcp__greenlift__status', offset })).result
    expect(new TextEncoder().encode(text).length).toBeLessThanOrEqual(6144)
    const reply = JSON.parse(text)
    seen.push(...reply.runs.map((r: any) => r.run))
    offset = reply.next_offset
    pages += 1
    expect(pages).toBeLessThanOrEqual(2)
    if (offset === undefined) expect(reply.more).toBe(0)
  }
  expect(pages).toBe(2)
  expect(seen.length).toBe(20)
  expect(new Set(seen).size).toBe(20)
})

test('status with run still carries phases, decisions, stderr and outcome', async ($: any, on: any) => {
  await listTwenty($, on)
  const [reply] = JSON.parse((await $.tool.call({ tool: 'mcp__greenlift__status', run: 'run-15' })).result)
  expect(reply.run).toBe('run-15')
  expect(Array.isArray(reply.phases)).toBe(true)
  expect(Array.isArray(reply.decisions)).toBe(true)
  expect(Array.isArray(reply.stderr)).toBe(true)
  expect(reply.outcome.state).toBe('accepted')
})

const FROZEN_NOW = Date.parse('2026-11-09T18:00:00Z')

for (const [name, timeline, frozen] of [
  ['the fixture run (7 phases, 4 decisions, 2 stderr lines)', sevenTimeline, sevenFrozen],
  ['a captured real run', capturedTimeline, capturedFrozen],
] as const) {
  test(`the compact status reply for ${name} is at most 90% of the frozen pre-change reply`, () => {
    const [model] = Object.values(rebuildRuns(timeline as any, FROZEN_NOW))
    const compact = JSON.stringify([statusReply(model, FROZEN_NOW)])
    expect(compact.length).toBeLessThanOrEqual(frozen.length * 0.9)
    const [reply] = JSON.parse(compact)
    expect(reply.phases.length).toBe(model.steps.length)
    for (const phase of reply.phases) {
      expect(typeof phase).toBe('string')
      expect(phase.includes(' ·  · ')).toBe(false)
    }
    expect('elapsedMs' in reply).toBe(false)
    expect(typeof reply.elapsed_s).toBe('number')
    expect(reply.maxAttempts).toBe(3)
  })
}

test('maxAttempts is left out when the run has none', () => {
  const [model] = Object.values(rebuildRuns(sevenTimeline as any, FROZEN_NOW))
  const reply = statusReply({ ...model, maxAttempts: undefined } as any, FROZEN_NOW)
  expect('maxAttempts' in reply).toBe(false)
})

test('a phase is one string with empty parts dropped', () => {
  const [model] = Object.values(rebuildRuns(sevenTimeline as any, FROZEN_NOW))
  const { phases } = statusReply(model, FROZEN_NOW)
  expect(phases[0]).toBe('done: preflight · contract valid, base 3f9a2c1 · 30s')
})

// Failure-first output.

const freshCheck = () => ({
  label: 'tests',
  argv: [] as string[],
  running: true,
  exit: undefined,
  durationMs: undefined,
  output: [] as string[],
  isOpen: false,
  elidedBytes: 0,
  lastOutputAt: undefined,
  failures: [],
  trailing: 0,
  lineCount: 0,
  pendingCr: false,
})

const outputOf = (chunks: string[]) => {
  const check = chunks.reduce((c, chunk) => appendOutput(c, chunk), freshCheck() as any)
  const model: any = {
    steps: [{ checks: [check], activity: [] }],
  }
  return latestOutput(model, MAX_OUTPUT_LINES)
}

const noise = (count: number, prefix = 'ok line') => Array.from({ length: count }, (_, i) => `${prefix} ${i}`)
const plainTail = (lines: string[]) => lines.slice(-MAX_OUTPUT_LINES)

const failureTable: Array<[string, string[], string]> = [
  ['pytest', [...noise(5), 'FAILED tests/test_x.py::test_a - assert 1 == 2', ...noise(80)], 'FAILED tests/test_x.py::test_a - assert 1 == 2'],
  ['pytest assertion', [...noise(5), 'E   assert 1 == 2', ...noise(80)], 'E   assert 1 == 2'],
  ['cargo', [...noise(5), "thread 'a' panicked at src/lib.rs:3:1:", ...noise(120)], "thread 'a' panicked at src/lib.rs:3:1:"],
  ['cargo error', ['Building [' + '='.repeat(300) + ']\rerror[E0308]: mismatched types', ...noise(80)], 'error[E0308]: mismatched types'],
  ['vitest', [...noise(5), ' \u00d7 adds numbers', ...noise(80)], ' \u00d7 adds numbers'],
]

for (const [name, lines, failure] of failureTable) {
  test(`latestOutput keeps the ${name} failure that scrolled out of the tail`, () => {
    const out = outputOf([lines.join('\n') + '\n'])
    expect(out).toContain(failure)
    expect(out.length).toBeLessThanOrEqual(MAX_OUTPUT_LINES)
    expect(out[out.length - 1]).toBe(lines[lines.length - 1])
  })
}

test('latestOutput returns the plain tail for XFAIL, indented error: and fail_* names', () => {
  for (const marker of ['tests/a.py::t XFAIL', '  error: none', 'PASSED tests/a.py::fail_one']) {
    const lines = [...noise(5), marker, ...noise(80)]
    expect(outputOf([lines.join('\n') + '\n'])).toEqual(plainTail(lines))
  }
})

test('a CRLF pytest line is matched', () => {
  const lines = [...noise(5), 'FAILED x', ...noise(80)]
  expect(outputOf([lines.join('\r\n') + '\r\n'])).toContain('FAILED x')
})

test('a \\r in the second chunk of one line leaves the text after it', () => {
  const out = outputOf(['progress 50%', '\rFAILED x\n', ...noise(80).map(l => l + '\n')])
  expect(out).toContain('FAILED x')
})

test('a match split across chunks at every byte offset gives the one-chunk result', () => {
  const text = [...noise(3), 'noise', 'FAILED x\r', 'after one', 'after two', 'after three', ...noise(80)].join('\n') + '\n'
  const whole = outputOf([text])
  for (const kept of ['FAILED x', 'after one', 'after two']) expect(whole).toContain(kept)
  expect(whole).not.toContain('after three')
  // Every offset through the match and the lines after it; the noise tail past them, every 41st.
  const dense = text.indexOf('after three') + 'after three'.length + 2
  for (let at = 1; at < text.length; at += at < dense ? 1 : 41) {
    expect(outputOf([text.slice(0, at), text.slice(at)])).toEqual(whole)
  }
})

test('an empty chunk does not close the line being written', () => {
  const rest = noise(70).join('\n') + '\n'
  const whole = outputOf(['FAILED half a line\n' + rest])
  expect(whole).toContain('FAILED half a line')
  expect(outputOf(['FAILED half', '', ' a line\n' + rest])).toEqual(whole)
})

test('terminal hyperlinks (OSC) are removed from stored lines', () => {
  const link = '\u001b]8;;https://example.com/x\u0007FAILED link\u001b]8;;\u0007\n'
  expect(outputOf([link])).toContain('FAILED link')
  expect(outputOf([link]).join('\n')).not.toContain('example.com')
})

test('100 noise lines matching error: do not push out the real failure', () => {
  const lines = [...Array.from({ length: 100 }, (_, i) => `error: noise ${i}`), 'FAILED real', ...noise(50)]
  const out = outputOf([lines.join('\n') + '\n'])
  expect(out).toContain('FAILED real')
  expect(out.length).toBeLessThanOrEqual(MAX_OUTPUT_LINES)
})
