import { expect, test } from 'claude-code/testing'
import { failures, lineOf, noteState } from '../hooks/session-state.ts'

const S = '8bb6764f-151b-4253-babc-3bdc164677a0'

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

test('the line is written by relais native session-state, and a failed call is the hook\'s own', async () => {
  const calls: string[][] = []
  const fx = {
    session: { id: async () => S },
    env: { home: async () => '/Users/p' },
    process: {
      run: async (argv: string[]) => {
        calls.push(argv)
        throw new Error('spawn relais ENOENT')
      },
    },
  } as any
  await noteState(fx, 'Notification', { session_id: S, notification_type: 'permission_prompt', cwd: '/w' })
  expect(calls).toEqual([
    ['relais', 'native', 'session-state', '--session', S, '--state', 'waiting', '--kind', 'permission_prompt', '--cwd', '/w'],
  ])
})

test('a repeated PostToolUse while working spawns nothing, and a failed call is counted', async () => {
  const session = '0377d385-07f4-4f94-a907-57cb2790fd71'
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
  await noteState(fx, 'UserPromptSubmit', { session_id: session })
  await noteState(fx, 'PostToolUse', { session_id: session })
  await noteState(fx, 'PostToolUse', { session_id: session })
  expect(calls.length).toBe(1)
  const before = failures
  exitCode = 1
  await noteState(fx, 'Stop', { session_id: session })
  expect(failures).toBe(before + 1)
})
