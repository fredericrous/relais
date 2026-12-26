import { expect, test } from 'claude-code/testing'
import { event, nativeCalls, scriptedEngine, settle, spawnLine, startedRun, startQueued } from './support.ts'

test('the run tool starts greenlift with the protocol flag, the host and the session', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  const [child] = engine.calls.spawn
  expect(child.argv).toEqual(['greenlift', 'run', '--task', 'fix-it.json', '--protocol'])
  expect(child.cwd).toBe('/repo')
  expect(child.env).toEqual({ GREENLIFT_HOST: 'claude-code-mod', GREENLIFT_SESSION_ID: 'session-1' })
})

const spawnEnvIn = async ($: any, on: any, mode: string | undefined) => {
  const engine = scriptedEngine(on)
  on('classic.SessionStart', () => ({}))
  await $.session.start({ cwd: '/repo', surface: 'terminal', isInteractive: true })
  await settle(engine)
  if (mode) await $.classic.SessionStart({ source: 'startup', permission_mode: mode })
  await $.tool.call({ tool: 'mcp__greenlift__run', task: 'fix-it.json', cwd: '/repo' })
  await startQueued(engine)
  return engine.calls.spawn[0].env
}

test('a bypass session passes GREENLIFT_PERMISSION_MODE to the run', async ($: any, on: any) => {
  expect(await spawnEnvIn($, on, 'bypassPermissions')).toEqual({
    GREENLIFT_HOST: 'claude-code-mod',
    GREENLIFT_SESSION_ID: 'session-1',
    GREENLIFT_PERMISSION_MODE: 'bypassPermissions',
  })
})

test('acceptEdits adds no GREENLIFT_PERMISSION_MODE', async ($: any, on: any) => {
  expect(await spawnEnvIn($, on, 'acceptEdits')).toEqual({ GREENLIFT_HOST: 'claude-code-mod', GREENLIFT_SESSION_ID: 'session-1' })
})

test('an unset permission mode adds no GREENLIFT_PERMISSION_MODE', async ($: any, on: any) => {
  expect(await spawnEnvIn($, on, undefined)).toEqual({ GREENLIFT_HOST: 'claude-code-mod', GREENLIFT_SESSION_ID: 'session-1' })
})

// f26: a worker's `pkill -f greenlift-wt-f21` matched its own driver, whose
// argv held the contract's absolute path inside the worktree. The run tool
// asks greenlift for the path relative to the cwd and starts the driver with it.
test('the run tool asks greenlift for a relative contract path and starts the driver with it', async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  await $.session.start({ cwd: '/wt/greenlift-wt-x', surface: 'terminal', isInteractive: true })
  await settle(engine)
  const previous = engine.script.runResult
  engine.script.runResult = (argv: string[], init: any) =>
    argv[2] === 'contract'
      ? { exitCode: 0, stdout: '.greenlift/tasks/a.json\n', stderr: '', isStdoutTruncated: false, isStderrTruncated: false }
      : previous(argv, init)
  const contract = { schema_version: 1, kind: 'change', objective: 'x' }
  const reply = await $.tool.call({ tool: 'mcp__greenlift__run', task: contract, cwd: '/wt/greenlift-wt-x' })
  expect(reply.result).toContain('Started greenlift run for: .greenlift/tasks/a.json (in /wt/greenlift-wt-x)')
  await startQueued(engine)
  const saved = nativeCalls(engine.calls, 'contract')
  expect(saved.map(call => call.argv)).toEqual([['greenlift', 'native', 'contract', '--relative']])
  expect(saved[0].init.cwd).toBe('/wt/greenlift-wt-x')
  const [child] = engine.calls.spawn
  expect(child.argv).toEqual(['greenlift', 'run', '--task', '.greenlift/tasks/a.json', '--protocol'])
  expect(child.cwd).toBe('/wt/greenlift-wt-x')
  expect(child.argv.some((arg: string) => arg.includes('greenlift-wt-x'))).toBe(false)
})

test('the run tool returns at once with what it started', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  const reply = await $.tool.call({ tool: 'mcp__greenlift__run', task: 'other.json', cwd: '/repo' })
  expect(reply.result).toContain('Started greenlift run for: other.json')
  await startQueued(engine)
  expect(engine.calls.spawn.length).toBe(2)
})

test('the run tool passes the requested workspace to greenlift and names it in what it returns', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  const reply = await $.tool.call({ tool: 'mcp__greenlift__run', task: 'next.json', cwd: '/repo', workspace: 'in-place' })
  expect(reply.result).toContain('(workspace: in-place)')
  await startQueued(engine)
  const argvs = engine.calls.spawn.map((child: any) => child.argv)
  expect(argvs[1]).toEqual(['greenlift', 'run', '--task', 'next.json', '--workspace', 'in-place', '--protocol'])
})

test('the run tool refuses a workspace that is not one of the four', async ($: any, on: any) => {
  await startedRun($, on)
  const reply = await $.tool.call({ tool: 'mcp__greenlift__run', task: 'next.json', cwd: '/repo', workspace: 'everywhere' })
  expect(reply.deny).toContain('auto, fork, in-place, isolated')
})

test('a spawn line spawns an agent in the hook-chosen cwd, then binds it', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', spawnLine('d1'))
  await settle(engine)
  expect(engine.calls.spawned.length).toBe(1)
  const spawned = engine.calls.spawned[0]
  expect(spawned.cwd).toBe('/work/d1')
  expect(spawned.description).toBe('greenlift d1')
  expect(spawned.subagent_type).toBe('greenlift:greenlift-worker-sonnet-medium')
  const bound = nativeCalls(engine.calls, 'bound')
  expect(bound.length).toBe(1)
  expect(bound[0].argv).toEqual(['greenlift', 'native', 'bound', '--dispatch', 'd1', '--agent', 'agent-1'])
})

test('two spawns in flight each get their own cwd', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', spawnLine('d1', { cwd: '/work/attempt-1' }) + spawnLine('d2', { cwd: '/work/review' }))
  await settle(engine)
  const cwds = engine.calls.spawned.map((s: any) => [s.description, s.cwd])
  expect(cwds).toEqual([
    ['greenlift d1', '/work/attempt-1'],
    ['greenlift d2', '/work/review'],
  ])
})

test("a spawn that is not the plugin's own or names no pending dispatch keeps its cwd", async ($: any, on: any) => {
  const engine = await startedRun($, on)
  await $.agent.spawn({ prompt: 'p', description: 'greenlift d9', subagentType: 'Explore', cwd: '/elsewhere' })
  await $.agent.spawn({ prompt: 'p', description: 'plain task', subagentType: 'Explore' })
  const [first, second] = engine.calls.spawned
  expect(first.cwd).toBe('/elsewhere')
  expect(second.cwd).toBe(undefined)
})

test('a stop line stops the agent through TaskStop', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', spawnLine('d1'))
  await settle(engine)
  engine.stream.push('stdout', JSON.stringify({ greenlift: 'stop', dispatch: 'd1', agent: 'agent-1' }) + '\n')
  await settle(engine)
  const stops = engine.calls.tool.filter((t: any) => t.tool === 'TaskStop')
  expect(stops.length).toBe(1)
  expect(stops[0].task_id).toBe('agent-1')
})

// relais#408: a dispatch greenlift reads as lost (its plugin said no hello) may
// have no agent bound on greenlift's side, because the `bound` call was what
// failed. greenlift then names only the dispatch, and the plugin stops the agent
// it spawned for it.
test('a stop line that names only the dispatch stops the agent spawned for it', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', spawnLine('d1'))
  await settle(engine)
  engine.stream.push('stdout', JSON.stringify({ greenlift: 'stop', dispatch: 'd1' }) + '\n')
  await settle(engine)
  const stops = engine.calls.tool.filter((t: any) => t.tool === 'TaskStop')
  expect(stops.length).toBe(1)
  expect(stops[0].task_id).toBe('agent-1')
})

test('a stop queued behind its spawn stops the agent once the spawn returns', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  let release = () => {}
  engine.script.spawnHold = new Promise<void>(resolve => (release = resolve))
  engine.stream.push('stdout', spawnLine('d1'))
  await settle(engine)
  engine.stream.push('stdout', JSON.stringify({ greenlift: 'stop', dispatch: 'd1' }) + '\n')
  await settle(engine)
  // A child's lines are handled in order: the stop waits for the spawn.
  expect(engine.calls.tool.filter((t: any) => t.tool === 'TaskStop').length).toBe(0)
  release()
  await settle(engine)
  const stops = engine.calls.tool.filter((t: any) => t.tool === 'TaskStop')
  expect(stops.length).toBe(1)
  expect(stops[0].task_id).toBe('agent-1')
})

test('a TaskStop that fails is said in the run\'s timeline, not dropped', async ($: any, on: any) => {
  const engine = await startedRun($, on)
  engine.stream.push('stdout', event('run-1', 0, { kind: 'phase', state: 'running', reason: 'ok', detail: {} }) + spawnLine('d1'))
  await settle(engine)
  engine.script.toolResult = (e: any) => {
    if (e.tool === 'TaskStop') throw new Error('no such task')
    return { result: 'ok', text: 'ok' }
  }
  engine.stream.push('stdout', JSON.stringify({ greenlift: 'stop', run: 'run-1', dispatch: 'd1', agent: 'agent-1' }) + '\n')
  await settle(engine)
  const reply = await $.tool.call({ tool: 'mcp__greenlift__status', run: 'run-1' })
  // The reason is whatever answered the call (here the guard hook, which
  // fails closed around the engine's error); that it failed is what counts.
  expect(reply.result).toContain('greenlift plugin: TaskStop of agent agent-1 failed')
})

const REPLAY = { tool: 'mcp__greenlift__replay', task: 'fix it', recipe: '/tmp/candidate.toml', cwd: '/repo' }

async function startedReplay($: any, on: any, extra: Record<string, unknown> = {}) {
  const engine = scriptedEngine(on)
  await $.session.start({ cwd: '/repo', surface: 'terminal', isInteractive: true })
  await settle(engine)
  await $.tool.call({ ...REPLAY, ...extra })
  await startQueued(engine)
  return engine
}

test('the replay tool starts greenlift dataset replay with the protocol flag, the host and the session', async ($: any, on: any) => {
  const engine = await startedReplay($, on)
  const [child] = engine.calls.spawn
  expect(child.argv).toEqual(['greenlift', 'dataset', 'replay', '--task', 'fix it', '--recipe', '/tmp/candidate.toml', '--protocol'])
  expect(child.cwd).toBe('/repo')
  expect(child.env).toEqual({ GREENLIFT_HOST: 'claude-code-mod', GREENLIFT_SESSION_ID: 'session-1' })
})

test('a replay with a design passes --design before the protocol flag', async ($: any, on: any) => {
  const engine = await startedReplay($, on, { design: '/tmp/design.md' })
  expect(engine.calls.spawn[0].argv).toEqual([
    'greenlift', 'dataset', 'replay', '--task', 'fix it', '--recipe', '/tmp/candidate.toml', '--design', '/tmp/design.md', '--protocol',
  ])
})

test('a replay with an empty design passes no --design', async ($: any, on: any) => {
  const engine = await startedReplay($, on, { design: '' })
  expect(engine.calls.spawn[0].argv).not.toContain('--design')
})

test("a replay's spawn line spawns an agent in the hook-chosen cwd like a run's", async ($: any, on: any) => {
  const engine = await startedReplay($, on)
  engine.feed('fix it').push('stdout', spawnLine('d1', { cwd: '/scratch/replay-1' }))
  await settle(engine)
  expect(engine.calls.spawned.length).toBe(1)
  expect(engine.calls.spawned[0].cwd).toBe('/scratch/replay-1')
  expect(engine.calls.spawned[0].description).toBe('greenlift d1')
})

test('a replay without a recipe is denied and starts nothing', async ($: any, on: any) => {
  const engine = scriptedEngine(on)
  await $.session.start({ cwd: '/repo', surface: 'terminal', isInteractive: true })
  await settle(engine)
  const { recipe: _recipe, ...withoutRecipe } = REPLAY
  const reply = await $.tool.call(withoutRecipe)
  expect(reply.deny).toContain('needs a task, a recipe and a cwd')
  await startQueued(engine)
  expect(engine.calls.spawn.length).toBe(0)
})

// f297: every reader of the quiet watcher's events draws, so a session that
// draws nowhere at start (`claude -p`) starts no watcher until a surface
// attaches; an interactive one starts it at once, and only once.
const watcherIn = async ($: any, on: any, start: Record<string, unknown>, attach?: Record<string, unknown>) => {
  const engine = scriptedEngine(on)
  await $.session.start({ cwd: '/repo', ...start })
  await settle(engine)
  if (attach) {
    await $.session.attach(attach)
    await settle(engine)
  }
  return engine.calls.quiet.length
}

test('a headless session starts no quiet watcher', async ($: any, on: any) => {
  expect(await watcherIn($, on, { surface: null, isInteractive: false })).toBe(0)
})

test('a headless session starts the quiet watcher once a surface attaches', async ($: any, on: any) => {
  const phone = { surface: 'mobile', clientId: 'mobile:default' }
  expect(await watcherIn($, on, { surface: null, isInteractive: false }, phone)).toBe(1)
})

test('a terminal session starts the quiet watcher at start', async ($: any, on: any) => {
  expect(await watcherIn($, on, { surface: 'terminal', isInteractive: true })).toBe(1)
})

test('an attach on top of a terminal starts no second quiet watcher', async ($: any, on: any) => {
  const phone = { surface: 'mobile', clientId: 'mobile:default' }
  expect(await watcherIn($, on, { surface: 'terminal', isInteractive: true }, phone)).toBe(1)
})

test('an engine that names no surface at start still starts the quiet watcher', async ($: any, on: any) => {
  expect(await watcherIn($, on, {})).toBe(1)
})
