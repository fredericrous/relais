import { expect, test } from 'claude-code/testing'
import { startedRun } from './support.ts'

// f28: a registered MCP tool's `tool.call` hook that throws answers the
// caller with its `.catch`, unlike the SendMessage/TaskStop guard (f25),
// whose call reached the tool whatever the `.catch` answered.
const CONSENT_FAILED = 'declined: relais could not ask the person (internal error). Nothing was written or allowed.'

async function engineThatThrows($: any, on: any) {
  const engine = await startedRun($, on)
  engine.script.runResult = () => {
    throw new Error('process.run failed')
  }
  return engine
}

for (const tool of ['onboard', 'trust', 'trust_holdouts']) {
  test(`a thrown mcp__relais__${tool} hook answers the caller with its CONSENT_FAILED catch`, async ($: any, on: any) => {
    await engineThatThrows($, on)
    const answer = await $.tool.call({ tool: `mcp__relais__${tool}`, cwd: '/repo' })
    expect(answer.deny).toBe(undefined)
    expect(typeof answer.result).toBe('string')
    expect(answer.result).toBe(CONSENT_FAILED)
  })
}

test('a thrown mcp__relais__decide hook answers the caller with its internal-error catch', async ($: any, on: any) => {
  await engineThatThrows($, on)
  const answer = await $.tool.call({ tool: 'mcp__relais__decide', run: 'run-1', answer: 'approve' })
  expect(answer.result).toContain('relais decide failed inside the plugin (internal error)')
})

test('a thrown mcp__relais__feedback hook answers the caller with its internal-error catch', async ($: any, on: any) => {
  await engineThatThrows($, on)
  const answer = await $.tool.call({ tool: 'mcp__relais__feedback', run: 'run-1', outcome: 'reverted' })
  expect(answer.result).toContain('relais feedback failed inside the plugin (internal error)')
})
