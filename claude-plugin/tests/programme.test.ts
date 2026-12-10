// The programme read: when relais is asked, what a reply is bound to, and
// what the pane shows of the answer.

import { expect, test } from 'claude-code/testing'
import { launchTargetOf } from '../hooks/programme.ts'
import { scriptedEngine, settle, type Engine } from './support.ts'

const view = (ticket: string, extra: Record<string, unknown> = {}) => ({
  repo: 'alpha',
  slug: 'p',
  ticket,
  kind: 'work',
  holder: 'self',
  counts: { closed: 0, frontier: 0, blocked: 0, in_flight: 1, open: 1, out_of_scope: 0 },
  tickets: [
    { id: ticket, name: `Ticket ${ticket}`, status: 'in_flight', blocked_by: [], open_blockers: [], dependents: [], due: null, held: true },
  ],
  ready: [],
  ...extra,
})

const answer = (programme: unknown, exitCode = 0, stderr = '') => ({
  exitCode,
  stdout: JSON.stringify({ programme }),
  stderr,
  isStdoutTruncated: false,
  isStderrTruncated: false,
})

const failure = (exitCode: number, stderr: string) => ({ exitCode, stdout: '', stderr, isStdoutTruncated: false, isStderrTruncated: false })

const ok = { exitCode: 0, stdout: '', stderr: '', isStdoutTruncated: false, isStderrTruncated: false }

const listed = (rows: unknown[], exitCode = 0, stderr = '') => ({ exitCode, stdout: JSON.stringify(rows), stderr, isStdoutTruncated: false, isStderrTruncated: false })

// Any other command: an empty launch list for `launches`, else nothing.
const other = (argv: string[]) => (argv[2] === 'launches' ? listed([]) : ok)

const reads = (engine: Engine) => engine.calls.run.filter(c => c.argv[1] === 'programme' && c.argv[2] === 'session')

const START = { cwd: '/repo', surface: 'terminal', isInteractive: true }

async function started($: any, on: any, programme: unknown = view('t1')) {
  on('classic.SessionStart', () => ({}))
  const engine = scriptedEngine(on)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'session' ? answer(programme) : other(argv))
  await $.session.start(START)
  await settle(engine)
  return engine
}

// The pane's rows as drawn after the 100 ms tick.
const mounted = new WeakMap<object, any>()

async function paneTexts($: any, engine: Engine, bodyRows = 40) {
  await engine.clock.advance(200)
  await settle(engine)
  await mounted.get($)?.unmount()
  const ui = await $.ui.mount({
    plugin: 'relais',
    surface: 'terminal',
    component: 'Pane',
    requestId: 'relais',
    props: { title: 'relais', isFocused: false, bodyColumns: 72, placement: 'dock', scroll: { offset: 0, bodyRows }, view: {} },
    viewport: { columns: 100, rows: 40, isFullscreen: true },
  })
  mounted.set($, ui)
  const rows = (await ui.findAll({})).filter((e: any) => e.type === 'Text' || e.type === 'Button')
  return { ui, texts: rows.map((r: any) => r.text as string) }
}

test('session.start asks relais which ticket the session holds, bounded at 5 s', async ($: any, on: any) => {
  const engine = await started($, on)
  expect(reads(engine).length).toBe(1)
  expect(reads(engine)[0].argv).toEqual([
    'relais', 'programme', 'session', '--json', '--no-fetch', '--session', 'session-1', '--dir', '/repo',
  ])
  expect(reads(engine)[0].init.timeoutMs).toBe(5000)
  const { texts } = await paneTexts($, engine)
  expect(texts).toContain('programme p · alpha')
  expect(texts).toContain('▶ t1 Ticket t1 ◀ you')
  expect(engine.calls.statuses[engine.calls.statuses.length - 1]).toBe('▶ p t1')
})

test('an empty session id spawns nothing', async ($: any, on: any) => {
  on('classic.SessionStart', () => ({}))
  const engine = scriptedEngine(on)
  engine.script.sessionId = ''
  await $.session.start(START)
  await settle(engine)
  await $.classic.SessionStart({ source: 'clear' })
  await settle(engine)
  expect(reads(engine).length).toBe(0)
})

test('a main-chain relais programme claim, release or next reads again; nothing else does', async ($: any, on: any) => {
  const engine = await started($, on)
  for (const verb of ['claim p t1', 'release p t1', 'next']) {
    await $.tool.call({ tool: 'Bash', command: `relais programme ${verb}` })
    await settle(engine)
  }
  expect(reads(engine).length).toBe(4)
  await $.tool.call({ tool: 'Bash', command: 'relais programme show .' })
  await $.tool.call({ tool: 'Bash', command: 'relais programme claim p t1', agentId: 'agent-1' })
  await $.tool.call({ tool: 'Read', command: 'relais programme claim p t1' })
  await settle(engine)
  expect(reads(engine).length).toBe(4)
})

test('the first read of a session opens the pane unasked, once', async ($: any, on: any) => {
  const engine = await started($, on)
  expect(engine.calls.opened.length).toBe(1)
  await $.tool.call({ tool: 'Bash', command: 'relais programme claim p t1' })
  await settle(engine)
  expect(engine.calls.opened.length).toBe(1)
})

test('no claim draws nothing and opens nothing', async ($: any, on: any) => {
  const engine = await started($, on, null)
  expect(engine.calls.opened.length).toBe(0)
  const { texts } = await paneTexts($, engine)
  expect(texts).toEqual(['relais · waiting for the first event'])
  expect(engine.calls.statuses.filter(s => s?.includes('▶')).length).toBe(0)
})

test('a reply older than the newest spawn is dropped', async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  let release: () => void = () => {}
  const held = new Promise<void>(resolve => (release = resolve))
  let spawned = 0
  engine.script.runResult = (argv: string[]) => (argv[2] === 'session' ? answer(view(spawned++ === 0 ? 'old' : 'new')) : other(argv))
  engine.script.runGate = (argv: string[]) => (argv[2] === 'session' && spawned === 1 ? held : undefined)
  await $.session.start(START)
  await settle(engine)
  await $.tool.call({ tool: 'Bash', command: 'relais programme claim p new' })
  await settle(engine)
  release()
  await settle(engine)
  const { texts } = await paneTexts($, engine)
  expect(texts).toContain('▶ new Ticket new ◀ you')
  expect(texts.some(t => t.includes('Ticket old'))).toBe(false)
})

test('a reply for a session that has ended is dropped', async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  let release: () => void = () => {}
  const held = new Promise<void>(resolve => (release = resolve))
  engine.script.runResult = (argv: string[]) => (argv[2] === 'session' ? answer(view(argv[argv.indexOf('--session') + 1])) : other(argv))
  engine.script.runGate = (argv: string[]) => (argv.includes('session-1') ? held : undefined)
  await $.session.start(START)
  await settle(engine)
  await $.session.end({ reason: 'clear', sessionId: 'session-1' })
  engine.script.sessionId = 'session-2'
  await $.session.start(START)
  await settle(engine)
  release()
  await settle(engine)
  const { texts } = await paneTexts($, engine)
  expect(texts).toContain('▶ session-2 Ticket session-2 ◀ you')
  expect(texts.some(t => t.includes('session-1'))).toBe(false)
})

test('--previous names the session a /clear ended, for its successor only', async ($: any, on: any) => {
  const engine = await started($, on)
  await $.session.end({ reason: 'clear', sessionId: 'session-1' })
  engine.script.sessionId = 'session-2'
  await $.session.start(START)
  await settle(engine)
  const successor = reads(engine)[reads(engine).length - 1].argv
  expect(successor.slice(successor.indexOf('--session'))).toEqual(['--session', 'session-2', '--dir', '/repo', '--previous', 'session-1'])
  await $.classic.SessionStart({ source: 'resume' })
  await settle(engine)
  expect(reads(engine)[reads(engine).length - 1].argv).not.toContain('--previous')
})

for (const source of ['resume', 'fork']) {
  test(`a ${source} after a clear passes no --previous`, async ($: any, on: any) => {
    const engine = await started($, on)
    await $.session.end({ reason: 'clear', sessionId: 'session-1' })
    engine.script.sessionId = 'session-2'
    await $.classic.SessionStart({ source })
    await settle(engine)
    expect(reads(engine)[reads(engine).length - 1].argv).not.toContain('--previous')
  })
}

test('a session that ended by resume leaves no --previous behind', async ($: any, on: any) => {
  const engine = await started($, on)
  await $.session.end({ reason: 'resume', sessionId: 'session-1' })
  engine.script.sessionId = 'session-2'
  await $.session.start(START)
  await settle(engine)
  expect(reads(engine)[reads(engine).length - 1].argv).not.toContain('--previous')
})

test('an older relais is noted once in one dim row and never asked again', async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'session' ? failure(2, "error: unrecognized subcommand 'session'\n\nUsage: relais programme <COMMAND>") : other(argv)
  await $.session.start(START)
  await settle(engine)
  await $.tool.call({ tool: 'Bash', command: 'relais programme claim p t1' })
  await settle(engine)
  expect(reads(engine).length).toBe(1)
  const { texts } = await paneTexts($, engine)
  expect(texts.filter(t => t === 'programme view needs a newer relais · relais install').length).toBe(1)
})

test('any other exit 2 is retried on the next trigger', async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'session' ? failure(2, 'error: unexpected argument') : other(argv))
  await $.session.start(START)
  await settle(engine)
  await $.tool.call({ tool: 'Bash', command: 'relais programme claim p t1' })
  await settle(engine)
  expect(reads(engine).length).toBe(2)
  const { texts } = await paneTexts($, engine)
  expect(texts.some(t => t.includes('programme view needs a newer relais'))).toBe(false)
})

test('exit 1 keeps the last view and adds one dim note', async ($: any, on: any) => {
  const engine = await started($, on)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'session' ? failure(1, 'relais: claim store unreadable') : other(argv))
  await $.tool.call({ tool: 'Bash', command: 'relais programme claim p t1' })
  await settle(engine)
  const { texts } = await paneTexts($, engine)
  expect(texts).toContain('▶ t1 Ticket t1 ◀ you')
  expect(texts.filter(t => t.startsWith('programme view may be stale')).length).toBe(1)
})

test('a read past 5 s keeps the view of the same session', async ($: any, on: any) => {
  const engine = await started($, on)
  engine.script.runGate = () => new Promise<void>(() => {})
  await $.tool.call({ tool: 'Bash', command: 'relais programme claim p t1' })
  await engine.clock.advance(5000)
  await settle(engine)
  const { texts } = await paneTexts($, engine)
  expect(texts).toContain('▶ t1 Ticket t1 ◀ you')
})

test('/relais-status counts the reads, and says nothing before any programme was shown', async ($: any, on: any) => {
  await started($, on, null)
  expect((await $.command.run({ command: 'relais-status' })).text).not.toContain('programme reads')
})

test('/relais-status counts the programme reads and the tails in one line', async ($: any, on: any) => {
  await started($, on)
  const text = (await $.command.run({ command: 'relais-status' })).text as string
  expect(text).toContain('programme reads: 1 shown, 0 none, 0 failed · tails: 0 frozen, 0 non-empty, 0 hidden (0 within 60 s)')
})

const brokenReplies: [string, Record<string, unknown>][] = [
  ['a kind that is neither work nor handoff', { kind: 'other' }],
  ['a holder that is neither self nor previous', { holder: 'nobody' }],
  ['counts with fields missing', { counts: { closed: 0 } }],
  [
    'a ticket status outside the set',
    { tickets: [{ id: 't1', name: 'x', status: 'unknown', blocked_by: [], open_blockers: [], dependents: [], due: null, held: true }] },
  ],
  ['a ready list that is not a list', { ready: 't4' }],
]

for (const [what, extra] of brokenReplies) {
  test(`a reply with ${what} is unreadable: the stale note, no view`, async ($: any, on: any) => {
    const engine = await started($, on, view('t1', extra))
    const { texts } = await paneTexts($, engine)
    expect(texts.some(t => t.startsWith('programme view may be stale'))).toBe(true)
    expect(texts).not.toContain('programme p · alpha')
  })
}

test('an exit code other than 0, 1 or 2 sets the stale note', async ($: any, on: any) => {
  const engine = await started($, on)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'session' ? failure(101, 'panicked') : other(argv))
  await $.tool.call({ tool: 'Bash', command: 'relais programme claim p t1' })
  await settle(engine)
  const { texts } = await paneTexts($, engine)
  expect(texts).toContain('▶ t1 Ticket t1 ◀ you')
  expect(texts.filter(t => t.startsWith('programme view may be stale')).length).toBe(1)
})

// drive-only t14: a /clear no longer adopts the ended session's handoff; the
// successor's read still passes it as --previous, so the view can name it.

test('a clear runs no adopt; the successor reads with --previous', async ($: any, on: any) => {
  const engine = await started($, on)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'session' ? answer(view('t19')) : other(argv))
  await $.session.end({ reason: 'clear', sessionId: 'session-1' })
  engine.script.sessionId = 'session-2'
  await $.session.start(START)
  await settle(engine)
  const programme = engine.calls.run.filter(c => c.argv[1] === 'programme')
  expect(programme.some(c => c.argv[2] === 'adopt')).toBe(false)
  expect(reads(engine).length).toBe(2)
  expect(reads(engine)[1].argv).toEqual([
    'relais', 'programme', 'session', '--json', '--no-fetch', '--session', 'session-2', '--dir', '/repo', '--previous', 'session-1',
  ])
  expect(reads(engine)[1].init.timeoutMs).toBe(5000)
})

test('a relais programme adopt command reads nothing again', async ($: any, on: any) => {
  const engine = await started($, on)
  await $.tool.call({ tool: 'Bash', command: 'relais programme adopt --previous session-0 --session session-1' })
  await settle(engine)
  expect(reads(engine).length).toBe(1)
})

// follow-ups f69: the launched tickets, read on events only.

const launchReads = (engine: Engine) => engine.calls.run.filter(c => c.argv[1] === 'programme' && c.argv[2] === 'launches')

const launch = (ticket: string, state: string, extra: Record<string, unknown> = {}) => ({
  ticket,
  session: `s-${ticket}`,
  driver: 'd',
  state,
  report: null,
  reason: null,
  pid: 7,
  launched_at: 100,
  claim_held: state === 'running',
  heartbeat: null,
  ...extra,
})

test('a launch command names its programme; --all, a relative or unsafe dir names none', () => {
  expect(launchTargetOf('relais programme launch --model opus p t2 --dir=/x --detach')).toEqual({ slug: 'p', dir: '/x' })
  expect(launchTargetOf('relais programme launch --model=opus p t2')).toEqual({ slug: 'p', dir: undefined })
  expect(launchTargetOf('cd /r && relais programme drive p --dir /x && echo ok')).toEqual({ slug: 'p', dir: '/x' })
  expect(launchTargetOf('relais programme wait p t2')).toEqual({ slug: 'p', dir: undefined })
  expect(launchTargetOf('relais programme drive --all --root /maps')).toBeUndefined()
  expect(launchTargetOf('relais programme drive --all --root=/maps')).toBeUndefined()
  expect(launchTargetOf('relais programme launch p t2 --dir ../x')).toBeUndefined()
  expect(launchTargetOf('relais programme launch "$SLUG" t2')).toBeUndefined()
  expect(launchTargetOf('relais programme launches')).toBeUndefined()
  expect(launchTargetOf('relais programme launch p; ls')).toBeUndefined()
  expect(launchTargetOf('relais programme launch 2>/dev/null p t2')).toBeUndefined()
  expect(launchTargetOf('relais programme launch -- p t2')).toEqual({ slug: 'p', dir: undefined })
  expect(launchTargetOf('relais programme show p')).toBeUndefined()
})

test('a launch reads the view, then the launches of its programme, and draws a row per ticket', async ($: any, on: any) => {
  const engine = await started($, on)
  const at = new Date(2026, 11, 10, 15, 20).getTime() / 1000
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'session'
      ? answer(null)
      : argv[2] === 'launches'
        ? listed([
            launch('t1', 'done', { report: { kind: 'done', text: 'DONE https://x/pull/1' } }),
            launch('t2', 'running', { heartbeat: { tool: 'Bash (Run the suite)', at } }),
          ])
        : ok
  await $.tool.call({ tool: 'Bash', command: 'relais programme launch p t2 --dir /x --detach' })
  await settle(engine)
  expect(reads(engine).length).toBe(2)
  const last = launchReads(engine)[launchReads(engine).length - 1]
  expect(last.argv).toEqual(['relais', 'programme', 'launches', 'p', '--json', '--no-fetch', '--dir', '/x'])
  expect(last.init.timeoutMs).toBe(5000)
  const { texts } = await paneTexts($, engine)
  expect(texts.some(t => t.startsWith('launches p · as of '))).toBe(true)
  const running = texts.findIndex(t => t.startsWith('⇢ t2 running · Bash (Run the suite) at '))
  const done = texts.indexOf('⇢ t1 done · DONE https://x/pull/1')
  expect(running).toBeGreaterThan(-1)
  expect(done).toBeGreaterThan(running)
})

test('a wait, launches or drive command reads the launches alone; claim does not', async ($: any, on: any) => {
  const engine = await started($, on)
  const before = launchReads(engine).length
  for (const command of ['relais programme wait p t2', 'relais programme launches p', 'relais programme drive p']) {
    await $.tool.call({ tool: 'Bash', command })
    await settle(engine)
  }
  expect(launchReads(engine).length).toBe(before + 3)
  expect(reads(engine).length).toBe(1)
  await $.tool.call({ tool: 'Bash', command: 'relais programme wait p t2', agentId: 'agent-1' })
  await settle(engine)
  expect(launchReads(engine).length).toBe(before + 3)
})

test('drive --all keeps the remembered programme and its rows', async ($: any, on: any) => {
  const engine = await started($, on, null)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'launches' ? listed([launch('t2', 'running')]) : answer(null))
  await $.tool.call({ tool: 'Bash', command: 'relais programme launch p t2 --dir /x' })
  await settle(engine)
  await $.tool.call({ tool: 'Bash', command: 'relais programme drive --all --root /maps' })
  await settle(engine)
  const last = launchReads(engine)[launchReads(engine).length - 1]
  expect(last.argv).toEqual(['relais', 'programme', 'launches', 'p', '--json', '--no-fetch', '--dir', '/x'])
  expect(launchReads(engine).some(c => c.argv.includes('/maps'))).toBe(false)
  const { texts } = await paneTexts($, engine)
  expect(texts).toContain('⇢ t2 running')
})

test('a new programme drops the old rows, and a late reply for the old one is ignored', async ($: any, on: any) => {
  const engine = await started($, on, null)
  let releaseP: () => void = () => {}
  const heldP = new Promise<void>(resolve => (releaseP = resolve))
  let pReads = 0
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'launches' ? listed([launch(argv[3] === 'p' ? 'old-p' : 'new-q', 'running')]) : answer(null)
  engine.script.runGate = (argv: string[]) => (argv[2] === 'launches' && argv[3] === 'p' && pReads++ === 1 ? heldP : undefined)
  await $.tool.call({ tool: 'Bash', command: 'relais programme launch p t1 --dir /x' })
  await settle(engine)
  await $.tool.call({ tool: 'Bash', command: 'relais programme wait p t1 --dir /x' })
  await $.tool.call({ tool: 'Bash', command: 'relais programme launch q t1 --dir /y' })
  await settle(engine)
  releaseP()
  await settle(engine)
  const { texts } = await paneTexts($, engine)
  expect(texts).toContain('⇢ new-q running')
  expect(texts.some(t => t.includes('old-p'))).toBe(false)
})

test('the view and the launches read in flight together both land', async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  on('classic.SessionStart', () => ({}))
  let release: () => void = () => {}
  const held = new Promise<void>(resolve => (release = resolve))
  engine.script.runResult = (argv: string[]) => (argv[2] === 'session' ? answer(view('t1')) : listed([launch('t2', 'running')]))
  engine.script.runGate = (argv: string[]) => (argv[2] === 'launches' ? held : undefined)
  await $.session.start(START)
  await settle(engine)
  await $.tool.call({ tool: 'Bash', command: 'relais programme claim p t1' })
  await settle(engine)
  release()
  await settle(engine)
  const { texts } = await paneTexts($, engine)
  expect(texts).toContain('▶ t1 Ticket t1 ◀ you')
  expect(texts).toContain('⇢ t2 running')
})

test('a failed launches read keeps the rows with a stale note; an older relais is asked once', async ($: any, on: any) => {
  const engine = await started($, on, null)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'launches' ? listed([launch('t2', 'running')]) : answer(null))
  await $.tool.call({ tool: 'Bash', command: 'relais programme launch p t2 --dir /x' })
  await settle(engine)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'launches' ? failure(1, 'relais: state unreadable') : answer(null))
  await $.tool.call({ tool: 'Bash', command: 'relais programme wait p t2 --dir /x' })
  await settle(engine)
  let { texts } = await paneTexts($, engine)
  expect(texts).toContain('⇢ t2 running')
  expect(texts).toContain('launches may be stale · relais programme launches p --dir /x')
  engine.script.runResult = (argv: string[]) => (argv[2] === 'launches' ? { ...listed([]), stdout: 'not json' } : answer(null))
  await $.tool.call({ tool: 'Bash', command: 'relais programme wait p t2 --dir /x' })
  await settle(engine)
  ;({ texts } = await paneTexts($, engine))
  expect(texts).toContain('⇢ t2 running')
  engine.script.runResult = (argv: string[]) => (argv[2] === 'launches' ? failure(2, "error: unrecognized subcommand 'launches'") : answer(null))
  await $.tool.call({ tool: 'Bash', command: 'relais programme wait p t2' })
  await settle(engine)
  const asked = launchReads(engine).length
  for (let i = 0; i < 3; i++) {
    await $.tool.call({ tool: 'Bash', command: 'relais programme wait p t2' })
    await settle(engine)
  }
  expect(launchReads(engine).length).toBe(asked)
  ;({ texts } = await paneTexts($, engine))
  expect(texts.filter(t => t === 'launch rows need a newer relais · relais install').length).toBe(1)
  expect(texts.some(t => t.startsWith('⇢ '))).toBe(false)
})

test('a session end drops the rows; a /clear keeps the programme for its successor', async ($: any, on: any) => {
  const engine = await started($, on, null)
  engine.script.runResult = (argv: string[]) => (argv[2] === 'launches' ? listed([launch('t2', 'running')]) : answer(null))
  await $.tool.call({ tool: 'Bash', command: 'relais programme launch p t2 --dir /x' })
  await settle(engine)
  await $.session.end({ reason: 'clear', sessionId: 'session-1' })
  let { texts } = await paneTexts($, engine)
  expect(texts.some(t => t.startsWith('⇢ '))).toBe(false)
  engine.script.sessionId = 'session-2'
  await $.session.start(START)
  await settle(engine)
  const last = launchReads(engine)[launchReads(engine).length - 1]
  expect(last.argv).toEqual(['relais', 'programme', 'launches', 'p', '--json', '--no-fetch', '--dir', '/x'])
  ;({ texts } = await paneTexts($, engine))
  expect(texts).toContain('⇢ t2 running')
})

test('a driver holding no ticket sees its launches, and the pane opens once', async ($: any, on: any) => {
  const engine = await started($, on, null)
  expect(engine.calls.opened.length).toBe(0)
  engine.script.runResult = (argv: string[]) =>
    argv[2] === 'launches'
      ? listed([1, 2, 3, 4, 5].map(n => launch(`t${n}`, 'done', { launched_at: n, report: { kind: 'done', text: 'DONE x' } })).concat([launch('t9', 'running', { launched_at: 1 })]))
      : answer(null)
  await $.tool.call({ tool: 'Bash', command: 'relais programme launch p t9 --dir /x' })
  await settle(engine)
  await $.tool.call({ tool: 'Bash', command: 'relais programme wait p t9' })
  await settle(engine)
  expect(engine.calls.opened.length).toBe(1)
  const { texts } = await paneTexts($, engine)
  const rows = texts.filter(t => t.startsWith('⇢ '))
  expect(rows.length).toBe(3)
  expect(rows[0]).toBe('⇢ t9 running')
  expect(texts).toContain('+3 more')
})

