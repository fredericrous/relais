import { expect, test } from 'claude-code/testing'
import { event, line, settle, startedRun, startQueued } from './support.ts'
import { DECIDE_STEP, FEEDBACK_STEP, NEXT_STEP } from '../hooks/runs.ts'

const RUN = 'run-65d322006dd13-c35c'

const phase = (seq: number, state: string) => event(RUN, seq, { kind: 'phase', state, reason: 'ok', detail: {} })
// The shape greenlift writes: the summary is an object, `trial` only for a replay.
const done = (outcome = 'accepted', extra: Record<string, unknown> = {}) =>
  line({
    greenlift: 'done',
    run: RUN,
    outcome,
    receipt: '/runs/r1/receipt.json',
    summary: { files_changed: 1, insertions: 3, deletions: 1 },
    ...extra,
  })

const lastStatus = (engine: any) => engine.calls.statuses[engine.calls.statuses.length - 1]

const tick = async (engine: any, ms = 200) => {
  await engine.clock.advance(ms)
  await settle(engine)
}

test('while a run is live the status line carries the count, phase, attempt, elapsed time and the command', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push(
    'stdout',
    phase(0, 'running') +
      event(RUN, 1, { kind: 'dispatch_started', dispatch: 'd1', agent_kind: 'worker', attempt: 2, model: 'sonnet', effort: null }),
  )
  await settle(engine)
  await tick(engine, 5000)
  const status = lastStatus(engine)
  expect(status).toContain('1 run')
  expect(status).toContain('running')
  expect(status).toContain('attempt 2')
  expect(/0:0[45]/.test(status)).toBe(true)
  expect(status).toContain('/greenlift-status')
})

test('done toasts the outcome, tells the model, and the status line keeps the outcome', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', phase(0, 'running') + phase(1, 'accepted') + done())
  await settle(engine)
  await tick(engine)
  expect(engine.calls.toasts.some((t: string) => t.includes('accepted') && t.includes('receipt.json'))).toBe(true)
  expect(engine.calls.prompts.length).toBe(1)
  const text = engine.calls.prompts[0].text
  expect(text).not.toContain('mcp__greenlift__decide')
  expect(text).toContain('accepted')
  expect(text).toContain('/runs/r1/receipt.json')
  expect(text).toContain(`greenlift run ${RUN} finished: accepted.`)
  expect(text).toContain('Changed: 1 file, +3 -1')
  expect(text).not.toContain('Replay trial')
  expect(text.split('\n').pop()).toBe(FEEDBACK_STEP)
  expect(lastStatus(engine)).toContain('accepted')
  // It stays: nothing wipes it while time passes. Ten seconds outlasts
  // the 3 s toast merge and a 2 s poll; a full minute of 100 ms flushes
  // costs seconds of real time and proves nothing more.
  await tick(engine, 10000)
  expect(lastStatus(engine)).toContain('accepted')
})

test('a replay\'s done names the replay and its trial', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', phase(0, 'running') + done('accepted', { trial: 'trial-65d3-r' }))
  await settle(engine)
  await tick(engine)
  const text = engine.calls.prompts[0].text
  expect(text).toContain(`greenlift replay ${RUN} finished: accepted.`)
  expect(text).toContain('Replay trial: trial-65d3-r')
})

test('a verdict whose submit fails stays queued and is sent on the next tick', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.script.submitFailures = 2
  engine.stream.push('stdout', phase(0, 'running') + done())
  await settle(engine)
  await tick(engine)
  await tick(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
  expect(engine.calls.prompts[0].text).toContain('finished: accepted')
  // The failed attempt was said, once, in the run's timeline.
  const reply = await $.tool.call({ tool: 'mcp__greenlift__status', run: RUN })
  // Two failed ticks, one line: said once per streak.
  expect(reply.result.split('the outcome message could not be sent yet').length - 1).toBe(1)
})

test('a verdict whose submit is still pending is not submitted again on the next tick', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  let release: () => void = () => {}
  engine.script.submitHold = new Promise<void>(resolve => {
    release = resolve
  })
  engine.stream.push('stdout', phase(0, 'running') + done())
  await settle(engine)
  await tick(engine)
  await tick(engine)
  await tick(engine)
  // The engine holds the prompt until the session is idle; the pump waits
  // on it rather than queueing the same verdict once more per tick.
  expect(engine.calls.prompts.length).toBe(1)
  release()
  await settle(engine)
  await tick(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
  expect(engine.calls.prompts[0].text).toContain('finished: accepted')
  const reply = await $.tool.call({ tool: 'mcp__greenlift__status', run: RUN })
  expect(reply.result).not.toContain('could not be sent yet')
})

test('a status greenlift cannot give says why instead of "no run"', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'status'
      ? { exitCode: 3, stdout: '', stderr: 'no such run', isStdoutTruncated: false, isStderrTruncated: false }
      : { exitCode: 0, stdout: '', stderr: '', isStdoutTruncated: false, isStderrTruncated: false }
  const reply = await $.tool.call({ tool: 'mcp__greenlift__status', run: 'run-missing' })
  expect(reply.result).toContain('could not be read')
  expect(reply.result).toContain('no such run')
})

test('the kept outcome goes when the pane is opened', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', phase(0, 'running') + done())
  await settle(engine)
  await tick(engine)
  expect(lastStatus(engine)).toContain('accepted')
  await $.command.run({ command: 'greenlift-status' })
  await tick(engine)
  expect(lastStatus(engine)).toBe(undefined)
})

test('the kept outcome goes when the next run starts', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', phase(0, 'running') + done())
  await settle(engine)
  await tick(engine)
  expect(lastStatus(engine)).toContain('accepted')
  await $.tool.call({ tool: 'mcp__greenlift__run', task: 'next.json', cwd: '/repo' })
  await startQueued(engine)
  await tick(engine)
  expect(lastStatus(engine)).not.toContain('accepted')
  expect(lastStatus(engine)).toContain('1 run')
})

test('escalations are toasted, and decisions within 3 s merge into one toast', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  const decision = (seq: number, what: string, reason: string) => event(RUN, seq, { kind: 'decision', what, reason })
  engine.stream.push(
    'stdout',
    decision(0, 'repair', 'checks_failed') + decision(1, 'escalate', 'tier_too_low') + decision(2, 'escalate', 'still_red'),
  )
  await settle(engine)
  const before = engine.calls.toasts.length
  await tick(engine, 1000)
  expect(engine.calls.toasts.length).toBe(before)
  await tick(engine, 2500)
  const merged = engine.calls.toasts.slice(before)
  expect(merged.length).toBe(1)
  expect(merged[0]).toContain('tier_too_low')
  expect(merged[0]).toContain('still_red')
  expect(merged[0]).not.toContain('checks_failed')
})

test('after /clear the timeline is reloaded from greenlift native status', async ($: any, on: any) => {
  on('classic.SessionStart', () => ({}))
  const engine = await startedRun($, on)
  // The shape `greenlift native status` prints: the summary, and the event
  // lines themselves (as `events.jsonl` holds them) to rebuild from.
  const ev = (seq: number, event: Record<string, unknown>) => ({
    greenlift: 'event',
    run: 'run-old',
    seq,
    at: `2026-10-06T11:00:0${seq}Z`,
    event,
  })
  const timeline = {
    run: 'run-old',
    phases: [{ at: '2026-10-06T11:00:01Z', state: 'running', reason: 'worker_dispatched' }],
    decisions: [{ at: '2026-10-06T11:00:05Z', what: 'repair', reason: 'checks_failed' }],
    cost: [],
    outcome: null,
    output: [],
    events: [
      ev(0, { kind: 'step', name: 'preflight', detail: 'route implementation · sonnet@medium', max_attempts: 3 }),
      ev(1, { kind: 'phase', state: 'running', reason: 'worker_dispatched', detail: {} }),
      ev(2, { kind: 'dispatch_started', dispatch: 'd1', agent_kind: 'worker', attempt: 1, model: 'sonnet', effort: 'medium' }),
      ev(3, { kind: 'dispatch_ended', dispatch: 'd1', agent: 'agent-x', outcome: 'exit 0', usage: null, cost: null }),
      ev(5, { kind: 'decision', what: 'repair', reason: 'checks_failed' }),
    ],
  }
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'status'
      ? { exitCode: 0, stdout: JSON.stringify(timeline), stderr: '', isStdoutTruncated: false, isStderrTruncated: false }
      : { exitCode: 0, stdout: '', stderr: '', isStdoutTruncated: false, isStderrTruncated: false }
  await $.classic.SessionStart({ source: 'clear' })
  await settle(engine)
  const reply = await $.tool.call({ tool: 'mcp__greenlift__status', run: 'run-old' })
  const [run] = JSON.parse(reply.result)
  expect(run.run).toBe('run-old')
  expect(run.decisions).toEqual(['repair · checks_failed'])
  expect(run.phases.length).toBe(2)
  expect(/^[a-z_]+: preflight/.test(run.phases[0])).toBe(true)
  expect(/^[a-z_]+: attempt 1 · worker/.test(run.phases[1])).toBe(true)
  expect(run.phases.every((phase: string) => typeof phase === 'string' && !phase.includes(' ·  · '))).toBe(true)
  expect(run.maxAttempts).toBe(3)
  expect(engine.calls.run.some((c: any) => c.argv.join(' ') === 'greenlift native status --session session-1')).toBe(true)
})

test('a child that exits with its run unfinished ends that run as interrupted', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', phase(0, 'running'))
  await settle(engine)
  engine.stream.end(137)
  await settle(engine)
  await tick(engine)
  const reply = await $.tool.call({ tool: 'mcp__greenlift__status', run: RUN })
  const [run] = JSON.parse(reply.result)
  expect(run.outcome.state).toBe('interrupted')
})

test('a run refused before it started names why and the tool that fixes it', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push(
    'stdout',
    line({ greenlift: 'done', run: null, outcome: 'blocked', receipt: null, summary: null, code: 'no_policy', detail: 'no greenlift.toml in the repository at /repo' }),
  )
  engine.stream.end(2)
  await settle(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
  const text = engine.calls.prompts[0].text
  expect(text).toContain('greenlift run blocked (no_policy): no greenlift.toml in the repository at /repo. Nothing ran.')
  expect(text).toContain('mcp__greenlift__onboard')
  expect(text).not.toContain('starting-')
})

test('a missing trust grant points the model at the trust tool', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push(
    'stdout',
    phase(0, 'running') + done('blocked', { receipt: null, summary: null, code: 'missing_trust_grant', detail: 'no trust grant for this execution declaration' }),
  )
  engine.stream.end(3)
  await settle(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
  const text = engine.calls.prompts[0].text
  expect(text).toContain(`greenlift run ${RUN} finished: blocked (missing_trust_grant): no trust grant`)
  expect(text).toContain('mcp__greenlift__trust')
})

test('a child that exits without a done line still tells the model, once, with its last output', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stderr', 'one\ntwo\nthree\nfour\nfive\nsix\nthread main panicked at src/main.rs:1\n')
  engine.stream.end(101)
  await settle(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
  const text = engine.calls.prompts[0].text
  expect(text).toContain('greenlift exited with code 101 without an outcome')
  expect(text).toContain('thread main panicked')
  expect(text).not.toContain('one\n')
})

test('a done line followed by the exit sends exactly one message', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', phase(0, 'running') + phase(1, 'accepted') + done())
  engine.stream.end(0)
  await settle(engine)
  await tick(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
})

// Outcomes that wait on a person are checked just before the pump submits
// them (`freshen`): a decision answered while the message waited in the
// queue is said, not asked again.

const ok = (stdout = '') => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false })

// `greenlift native status --run <run>` with its `current` key.
const statusWith = (run: string, current: unknown) =>
  ok(JSON.stringify({ run, phases: [], decisions: [], cost: [], outcome: null, output: [], events: [], ...(current === undefined ? {} : { current }) }))

const answered = {
  state: 'accepted',
  decision: {
    raised_state: 'needs_decision',
    raised_reason: 'verification_inputs_changed',
    resolution: 'decision_approved',
    actor: 'person',
    resolved_at: '2026-10-09T11:34:19Z',
  },
}

const stillOpen = {
  state: 'needs_decision',
  decision: { ...answered.decision, resolution: null, actor: null, resolved_at: null },
}

const statusCalls = (engine: any, run = RUN) =>
  engine.calls.run.filter((c: any) => c.argv.join(' ') === `greenlift native status --run ${run}`)

const needsDecision = (extra: Record<string, unknown> = {}) =>
  done('needs_decision', {
    code: 'verification_inputs_changed',
    detail: 'the checks changed under the run. This is yours to decide',
    ...extra,
  })

const paneNotes = async ($: any, run = RUN) => {
  const reply = await $.tool.call({ tool: 'mcp__greenlift__status', run })
  return reply.result as string
}

// The incident (2026-10-09): outcome A goes out and the engine holds it
// while the session is busy; outcome B queues behind it in the plugin, and
// a person approves B's run before A is released.
const incident = async ($: any, on: any, code: string | null) => {
  const engine = await startedRun($, on)
  let current: unknown = stillOpen
  engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? statusWith(argv[4], current) : ok())
  let release: () => void = () => {}
  engine.script.submitHold = new Promise<void>(resolve => {
    release = resolve
  })
  engine.stream.push('stdout', done('accepted', { run: 'run-a' }))
  await settle(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
  engine.stream.push('stdout', phase(0, 'running') + needsDecision({ code }))
  await settle(engine)
  await tick(engine)
  current = answered
  release()
  await settle(engine)
  await tick(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(2)
  expect(statusCalls(engine).length).toBe(1)
  return { engine, text: engine.calls.prompts[1].text as string }
}

test('an outcome answered while it waited behind a held one says so, not "yours to decide"', async ($: any, on: any) => {
  const { text } = await incident($, on, 'verification_inputs_changed')
  expect(text).toContain(
    `greenlift run ${RUN} finished: needs_decision (verification_inputs_changed). ` +
      'Since then: decision_approved by person at 2026-10-09T11:34:19Z; the run is now accepted. ' +
      'Nothing is waiting on you for this run.',
  )
  expect(text).not.toContain('yours to decide')
  expect(text).toContain('Receipt: /runs/r1/receipt.json')
  expect(text).toContain('Changed: 1 file, +3 -1')
  expect(await paneNotes($)).toContain('answered since it ended (decision_approved)')
})

test('an answered outcome without a code has no empty parenthesis', async ($: any, on: any) => {
  const { text } = await incident($, on, null)
  expect(text).toContain(`finished: needs_decision. Since then: decision_approved`)
  expect(text).not.toContain('()')
})

test('an identical outcome later is checked again: nothing of the first was kept', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  let current: unknown = answered
  engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? statusWith(argv[4], current) : ok())
  engine.stream.push('stdout', phase(0, 'running') + needsDecision())
  await settle(engine)
  await tick(engine)
  expect(engine.calls.prompts[0].text).toContain('Since then: decision_approved')
  expect(engine.calls.prompts[0].text).not.toContain('mcp__greenlift__decide')
  current = stillOpen
  engine.stream.push('stdout', needsDecision())
  await settle(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(2)
  expect(statusCalls(engine).length).toBe(2)
  expect(engine.calls.prompts[1].text).toContain('This is yours to decide')
})

test('an outcome whose decision is still open goes out byte for byte', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? statusWith(argv[4], stillOpen) : ok())
  engine.stream.push('stdout', phase(0, 'running') + needsDecision())
  await settle(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
  expect(engine.calls.prompts[0].text).toBe(
    [
      `greenlift run ${RUN} finished: needs_decision (verification_inputs_changed): the checks changed under the run. This is yours to decide.`,
      'Receipt: /runs/r1/receipt.json',
      'Changed: 1 file, +3 -1',
      DECIDE_STEP,
    ].join('\n'),
  )
  expect(statusCalls(engine).length).toBe(1)
  // The check has its own timeout, not the status tool's ten seconds.
  expect(statusCalls(engine)[0].init.timeoutMs).toBe(1000)
})

test('a scope_exceeded outcome asks the orchestrator to judge before it decides', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? statusWith(argv[4], stillOpen) : ok())
  engine.stream.push(
    'stdout',
    phase(0, 'running') + needsDecision({ code: 'scope_exceeded', detail: 'the diff leaves the contract scope: src/other.rs (+40 -2)' }),
  )
  await settle(engine)
  await tick(engine)
  const text = engine.calls.prompts[0].text as string
  expect(text).toContain(NEXT_STEP.scope_exceeded)
  expect(text).toContain('Judge it, do not widen by reflex')
  // The judgment comes before the generic closing line, which still follows.
  expect(text.indexOf(NEXT_STEP.scope_exceeded)).toBeLessThan(text.indexOf(DECIDE_STEP))
})

const failOpen = (name: string, reply: (argv: string[]) => any) =>
  test(`a status that ${name} sends the outcome as it was, with one note`, async ($: any, on: any) => {
    const engine = await startedRun($, on)
    engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? reply(argv) : ok())
    engine.stream.push('stdout', phase(0, 'running') + needsDecision())
    await settle(engine)
    await tick(engine)
    expect(engine.calls.prompts.length).toBe(1)
    expect(engine.calls.prompts[0].text).toContain('This is yours to decide')
    const said = await paneNotes($)
    expect(said.split('could not check the outcome is still current').length - 1).toBe(1)
  })

failOpen('exits non-zero', () => ({ exitCode: 1, stdout: '', stderr: 'ledger busy', isStdoutTruncated: false, isStderrTruncated: false }))
failOpen('times out', () => {
  throw new Error('timed out after 1000 ms')
})
failOpen('answers with no JSON', () => ok('not json'))
failOpen('answers in a shape it does not read', (argv: string[]) =>
  statusWith(argv[4], { state: 7, decision: { ...answered.decision, resolution: { what: 'approved' } } }),
)

test('a check that failed first and found an answer on a retry says both, once each', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  let isDown = true
  engine.script.runResult = (argv: string[]) =>
    argv[2] !== 'status'
      ? ok()
      : isDown
        ? { exitCode: 1, stdout: '', stderr: 'ledger busy', isStdoutTruncated: false, isStderrTruncated: false }
        : statusWith(argv[4], answered)
  engine.script.submitFailures = 1
  engine.stream.push('stdout', phase(0, 'running') + needsDecision())
  await settle(engine)
  await tick(engine, 100)
  expect(engine.calls.prompts.length).toBe(0)
  isDown = false
  await tick(engine, 100)
  expect(engine.calls.prompts.length).toBe(1)
  expect(engine.calls.prompts[0].text).toContain('Since then: decision_approved')
  const said = await paneNotes($)
  expect(said.split('could not check the outcome is still current').length - 1).toBe(1)
  expect(said.split('answered since it ended').length - 1).toBe(1)
})

test('an outcome whose submit keeps failing is checked every retry and noted once', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'status' ? { exitCode: 1, stdout: '', stderr: 'ledger busy', isStdoutTruncated: false, isStderrTruncated: false } : ok()
  engine.script.submitFailures = 3
  engine.stream.push('stdout', phase(0, 'running') + needsDecision())
  await settle(engine)
  for (let i = 0; i < 5; i++) await tick(engine, 100)
  expect(engine.calls.prompts.length).toBe(1)
  expect(statusCalls(engine).length).toBe(4)
  const said = await paneNotes($)
  expect(said.split('could not check the outcome is still current').length - 1).toBe(1)
})

test('a greenlift without `current` is said once per session, not once per outcome', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? statusWith(argv[4], undefined) : ok())
  engine.stream.push(
    'stdout',
    phase(0, 'running') + needsDecision() + done('needs_review', { code: 'review_findings', detail: 'see the findings' }),
  )
  await settle(engine)
  await tick(engine)
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(2)
  expect(engine.calls.prompts[0].text).toContain('This is yours to decide')
  expect(engine.calls.prompts[1].text).toContain('see the findings')
  expect(statusCalls(engine).length).toBe(2)
  const said = await paneNotes($)
  expect(said.split('gives no current state').length - 1).toBe(1)
})

for (const outcome of ['accepted', 'blocked', 'failed']) {
  test(`a ${outcome} outcome, which waits on nobody, is not checked`, async ($: any, on: any) => {
    const engine = await startedRun($, on)
    engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? statusWith(argv[4], answered) : ok())
    engine.stream.push('stdout', phase(0, 'running') + done(outcome))
    await settle(engine)
    await tick(engine)
    expect(engine.calls.prompts.length).toBe(1)
    expect(engine.calls.prompts[0].text).toContain(`finished: ${outcome}`)
    expect(engine.calls.prompts[0].text.includes(FEEDBACK_STEP)).toBe(outcome === 'accepted')
    expect(statusCalls(engine).length).toBe(0)
  })
}

test('a retried outcome is checked again, and the retry carries the fresh text', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  let current: unknown = stillOpen
  engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? statusWith(argv[4], current) : ok())
  engine.script.submitFailures = 1
  engine.stream.push('stdout', phase(0, 'running') + needsDecision())
  await settle(engine)
  await tick(engine, 100)
  expect(engine.calls.prompts.length).toBe(0)
  // Answered between the failed submit and its retry.
  current = answered
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
  expect(engine.calls.prompts[0].text).toContain('Since then: decision_approved')
  expect(engine.calls.prompts[0].text).not.toContain('yours to decide')
  expect(statusCalls(engine).length).toBe(2)
})

const whyRun = async ($: any, on: any, outcome: string, extra: Record<string, unknown>, stderr: string) => {
  const engine = await startedRun($, on)
  engine.stream.push('stderr', stderr)
  engine.stream.push('stdout', phase(0, 'running') + done(outcome, extra))
  await settle(engine)
  await tick(engine)
  return engine.calls.prompts[0].text as string
}

test('an unaccepted outcome without detail quotes the last two runner stderr lines right after the headline', async ($: any, on: any) => {
  const text = await whyRun($, on, 'needs_review', {}, 'old\nfirst \u001b[31mred\u001b[0m\r\nsecond\tline\r\n')
  const lines = text.split('\n')
  expect(lines[1]).toBe('Last runner stderr (quoted): "first red" "second line"')
  expect(text).not.toContain('"old"')
  expect(text).not.toContain('\u001b')
  expect(text).not.toContain('\r')
})

test('the quoted stderr line keeps only the last frame of a \\r progress bar', async ($: any, on: any) => {
  const text = await whyRun($, on, 'needs_review', {}, 'downloading 10%\rdownloading 90%\rerror: boom\r\n')
  expect(text.split('\n')[1]).toBe('Last runner stderr (quoted): "error: boom"')
})

test('a stderr line made only of escape codes is not quoted, and does not take a slot', async ($: any, on: any) => {
  const text = await whyRun($, on, 'needs_review', {}, 'a\nreal\n\u001b[0m\n')
  expect(text.split('\n')[1]).toBe('Last runner stderr (quoted): "a" "real"')
})

test('no Why line on an accepted outcome', async ($: any, on: any) => {
  expect(await whyRun($, on, 'accepted', {}, 'boom\n')).not.toContain('Last runner stderr')
})

test('no Why line when detail is set', async ($: any, on: any) => {
  expect(await whyRun($, on, 'blocked', { code: 'no_policy', detail: 'no policy' }, 'boom\n')).not.toContain('Last runner stderr')
})

test('review_unavailable keeps its detail and still gets a Why line', async ($: any, on: any) => {
  const text = await whyRun($, on, 'needs_review', { code: 'review_unavailable', detail: 'reviewer gone' }, 'quota exhausted\n')
  expect(text).toContain('Last runner stderr (quoted): "quota exhausted"')
})

test('a stderr line contained in detail is skipped', async ($: any, on: any) => {
  const text = await whyRun($, on, 'needs_review', { code: 'review_unavailable', detail: 'reviewer gone: quota exhausted' }, 'quota exhausted\nother\n')
  expect(text).toContain('Last runner stderr (quoted): "other"')
  expect(text).not.toContain('"quota exhausted"')
})

test('a run: null refusal carries the Why line', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stderr', 'config exploded\n')
  engine.stream.push('stdout', line({ greenlift: 'done', run: null, outcome: 'blocked', receipt: null, summary: null }))
  engine.stream.end(2)
  await settle(engine)
  await tick(engine)
  expect(engine.calls.prompts[0].text.split('\n')[1]).toBe('Last runner stderr (quoted): "config exploded"')
})

test('an answered run\'s rewrite carries no Why line', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  let current: unknown = stillOpen
  engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? statusWith(argv[4], current) : ok())
  engine.script.submitFailures = 1
  engine.stream.push('stderr', 'stale reason\n')
  engine.stream.push('stdout', phase(0, 'running') + done('needs_decision', { code: 'verification_inputs_changed' }))
  await settle(engine)
  await tick(engine, 100)
  expect(engine.calls.prompts.length).toBe(0)
  current = answered
  await tick(engine)
  expect(engine.calls.prompts.length).toBe(1)
  expect(engine.calls.prompts[0].text).toContain('Since then: decision_approved')
  expect(engine.calls.prompts[0].text).not.toContain('Last runner stderr')
})

test('a stderr line over 160 characters is quoted cut to 160, ending in an ellipsis', async ($: any, on: any) => {
  const text = await whyRun($, on, 'needs_review', {}, `${'x'.repeat(300)}\n`)
  expect(text.split('\n')[1]).toBe(`Last runner stderr (quoted): ${JSON.stringify(`${'x'.repeat(159)}…`)}`)
})

test('an open needs_decision outcome without detail carries the Why line it later loses on rewrite', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'status' ? statusWith(argv[4], stillOpen) : ok())
  engine.stream.push('stderr', 'stale reason\n')
  engine.stream.push('stdout', phase(0, 'running') + done('needs_decision', { code: 'verification_inputs_changed' }))
  await settle(engine)
  await tick(engine)
  expect(engine.calls.prompts[0].text.split('\n')[1]).toBe('Last runner stderr (quoted): "stale reason"')
})
