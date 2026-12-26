import { expect, test } from 'claude-code/testing'
import { lineOf, sessionStateWriter } from '../hooks/session-state.ts'

const SESSION = '8bb6764f-151b-4253-babc-3bdc164677a0'

test('each hook event maps to the state it reports', () => {
  expect(lineOf('UserPromptSubmit', {}, undefined)).toEqual({ state: 'working' })
  expect(lineOf('Stop', {}, 'working')).toEqual({ state: 'idle' })
  expect(lineOf('SessionEnd', {}, 'idle')).toEqual({ state: 'ended' })
  expect(lineOf('Notification', { notification_type: 'permission_prompt' }, 'working')).toEqual({
    state: 'waiting',
    kind: 'permission_prompt',
  })
  expect(lineOf('Notification', { notification_type: 'idle_prompt' }, 'idle')).toEqual({ state: 'waiting', kind: 'idle_prompt' })
  expect(lineOf('PreToolUse', { tool_name: 'AskUserQuestion' }, 'working')).toEqual({ state: 'waiting', kind: 'question' })
})

test('a tool call that is not a question writes nothing, and a returning tool writes working unless it was working', () => {
  expect(lineOf('PreToolUse', { tool_name: 'Bash' }, 'working')).toBeUndefined()
  expect(lineOf('PostToolUse', {}, 'working')).toBeUndefined()
  expect(lineOf('PostToolUse', {}, 'waiting')).toEqual({ state: 'working' })
  expect(lineOf('PostToolUse', {}, undefined)).toEqual({ state: 'working' })
})

test('the line is written by greenlift native session-state, and a failed call is the hook\'s own', async () => {
  const writer = sessionStateWriter()
  const calls: string[][] = []
  const fx = {
    session: { id: async () => SESSION },
    env: { home: async () => '/Users/p' },
    process: {
      run: async (argv: string[]) => {
        calls.push(argv)
        throw new Error('spawn greenlift ENOENT')
      },
    },
  } as any
  await writer.note(fx, 'Notification', { session_id: SESSION, notification_type: 'permission_prompt', cwd: '/w' })
  expect(calls).toEqual([
    ['greenlift', 'native', 'session-state', '--session', SESSION, '--state', 'waiting', '--kind', 'permission_prompt', '--cwd', '/w'],
  ])
})

test('a repeated PostToolUse while working spawns nothing, and a failed call is counted', async () => {
  const session = '0377d385-07f4-4f94-a907-57cb2790fd71'
  const writer = sessionStateWriter()
  const calls: string[][] = []
  let exitCode = 0
  const fx = {
    session: { id: async () => session },
    env: { home: async () => '/Users/p' },
    process: {
      run: async (argv: string[]) => {
        calls.push(argv)
        return { exitCode, stdout: '', stderr: '' }
      },
    },
  } as any
  await writer.note(fx, 'UserPromptSubmit', { session_id: session })
  await writer.note(fx, 'PostToolUse', { session_id: session })
  await writer.note(fx, 'PostToolUse', { session_id: session })
  expect(calls.length).toBe(1)
  const before = writer.failures()
  exitCode = 1
  await writer.note(fx, 'Stop', { session_id: session })
  expect(writer.failures()).toBe(before + 1)
})

test('events of one session are written in the order they came, even when the first call is slow', async () => {
  const writer = sessionStateWriter()
  const started: string[] = []
  const finished: string[] = []
  let releaseFirst: () => void = () => {}
  const firstCallGate = new Promise<void>(release => (releaseFirst = release))
  const fx = {
    session: { id: async () => SESSION },
    env: { home: async () => '/Users/p' },
    process: {
      run: async (argv: string[]) => {
        const state = argv[argv.indexOf('--state') + 1]
        started.push(state)
        if (started.length === 1) await firstCallGate
        finished.push(state)
        return { exitCode: 0, stdout: '', stderr: '' }
      },
    },
  } as any
  const first = writer.queue(fx, 'UserPromptSubmit', { session_id: SESSION })
  const second = writer.queue(fx, 'Stop', { session_id: SESSION })
  await Promise.resolve()
  await new Promise(done => setTimeout(done, 0))
  expect(started).toEqual(['working'])
  releaseFirst()
  await Promise.all([first, second])
  expect(started).toEqual(['working', 'idle'])
  expect(finished).toEqual(['working', 'idle'])
})

test('the session end waits for its line for at most two seconds, by the clock', async () => {
  const writer = sessionStateWriter()
  const timers: Array<{ ms: number; fire: () => void }> = []
  const fx = {
    session: { id: async () => SESSION },
    env: { home: async () => '/Users/p' },
    clock: { after: (ms: number, fire: () => void) => timers.push({ ms, fire }) },
    process: { run: () => new Promise(() => {}) }, // never answers
  } as any
  let released = false
  const ending = writer.onEvent(fx, 'SessionEnd', { session_id: SESSION }, (hookInput: any) => {
    released = true
    return hookInput
  })
  await new Promise(done => setTimeout(done, 0))
  expect(released).toBe(false)
  expect(timers.map(timer => timer.ms)).toEqual([2_000])
  timers[0].fire()
  expect(await ending).toEqual({ session_id: SESSION })
  expect(released).toBe(true)
})
