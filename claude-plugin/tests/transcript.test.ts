// transcriptRows: the pure layout of an agent's messages at the pane's width.

import { expect, test } from 'claude-code/testing'
import { refreshTranscript, tailRows, transcriptRows, widthOf } from '../hooks/transcript.ts'
import { createStore } from '../hooks/store.ts'

const lines = (n: number, prefix = 'line') => Array.from({ length: n }, (_, i) => `${prefix} ${i + 1}`).join('\n')
const user = (text: string) => ({ role: 'user', text, toolUses: [] })
const agent = (text: string, toolUses: any[] = []) => ({ role: 'assistant', text, toolUses })

test('rows come in message order, a bar on each, the speaker on the first row', () => {
  const rows = transcriptRows(
    [
      user('Migrate to pnpm'),
      agent('I will start by reading package.json.', [
        { tool: 'Read', input: { file_path: 'package.json' }, text: '{"name":"x"}' },
      ]),
    ],
    72,
    400,
  )
  expect(rows.map(r => r.text)).toEqual([
    'person │ Migrate to pnpm',
    'agent  │ I will start by reading package.json.',
    '▸ Read package.json',
    '  │ {"name":"x"}',
  ])
  expect(rows[3].dim).toBe(true)
})

test('no row is over 72 cells, and a long message wraps behind a bar', () => {
  const rows = transcriptRows([agent('word '.repeat(60)), agent('x'.repeat(500))], 72, 400)
  expect(rows.length).toBeGreaterThan(2)
  for (const row of rows) expect(widthOf(row.text)).toBeLessThanOrEqual(72)
  expect(rows[1].text.startsWith('       │ ')).toBe(true)
})

test('wide text is measured in cells: a CJK or emoji message wraps within 72 cells', () => {
  const cjk = '日本語のテキストは一文字が二つのセルを使います。'.repeat(6)
  const emoji = '🚀✅🔥'.repeat(40)
  const rows = transcriptRows([agent(cjk), agent(emoji)], 72, 400)
  expect(rows.length).toBeGreaterThan(4)
  for (const row of rows) expect(widthOf(row.text)).toBeLessThanOrEqual(72)
  // Nothing was cut: every character of the CJK message is in its rows.
  const drawn = rows.map(r => r.text.replace(/^(agent  |       )│ /, '')).join('')
  expect(drawn.includes(cjk)).toBe(true)
})

test('cells: a combining mark takes none, a CJK character two, a letter one', () => {
  expect(widthOf('é')).toBe(1)
  expect(widthOf('日本')).toBe(4)
  expect(widthOf('abc')).toBe(3)
  expect(widthOf('🚀')).toBe(2)
})

test('an emoji selector widens a narrow pictograph to two cells', () => {
  expect(widthOf('\u203C')).toBe(1)
  expect(widthOf('\u203C\uFE0F')).toBe(2)
  expect(widthOf('\u00A9\uFE0F')).toBe(2)
  // A selector after a letter, or after a wide emoji, adds nothing.
  expect(widthOf('a\uFE0F')).toBe(1)
  expect(widthOf('\u{1F680}\uFE0F')).toBe(2)
})

test('a 30-line message is 12 rows then the count of the rest', () => {
  const rows = transcriptRows([user(lines(30))], 72, 400)
  expect(rows.length).toBe(13)
  expect(rows[12].text).toContain('… 18 more rows')
  expect(rows[12].dim).toBe(true)
})

test('a 10-line result is 3 rows then the count of the rest', () => {
  const rows = transcriptRows([agent('', [{ tool: 'Bash', input: { command: 'ls' }, text: lines(10, 'out') }])], 72, 400)
  expect(rows.map(r => r.text)).toEqual([
    '▸ Bash ls',
    '  │ out 1',
    '  │ out 2',
    '  │ out 3',
    '  │ … 7 more rows',
  ])
})

test('a long tool row wraps onto a second row, which ends in … when more is left', () => {
  const rows = transcriptRows([agent('', [{ tool: 'Bash', input: { command: 'echo ' + 'a'.repeat(300) }, text: 'ok' }])], 72, 400)
  expect(rows[0].text.startsWith('▸ Bash echo')).toBe(true)
  expect(rows[0].text.endsWith('…')).toBe(false)
  expect(rows[1].text.startsWith('  ')).toBe(true)
  expect(rows[1].text.endsWith('…')).toBe(true)
  for (const row of rows.slice(0, 2)) expect(widthOf(row.text)).toBeLessThanOrEqual(72)
  expect(rows[2].text).toBe('  │ ok')
})

test('a tool row that fits two rows is wrapped at a space, not cut', () => {
  // 'Bash ' and the command take 105 cells, more than one 70-cell row.
  const command = 'echo ' + 'word '.repeat(19).trim()
  const rows = transcriptRows([agent('', [{ tool: 'Bash', input: { command }, text: 'ok' }])], 72, 400)
  expect(rows.slice(0, 2).some(r => r.text.includes('…'))).toBe(false)
  expect(rows.slice(0, 2).map(r => r.text.slice(2)).join(' ')).toBe('Bash ' + command)
  expect(rows[2].text).toBe('  │ ok')
})

test('a long result line wraps before the rows are counted', () => {
  const rows = transcriptRows(
    [agent('', [{ tool: 'Bash', input: { command: 'ls' }, text: 'x'.repeat(100) + '\nsecond\nthird' }])],
    72,
    400,
  )
  expect(rows.map(r => r.text)).toEqual([
    '▸ Bash ls',
    '  │ ' + 'x'.repeat(68),
    '  │ ' + 'x'.repeat(32),
    '  │ second',
    '  │ … 1 more rows',
  ])
})

test('a running tool call keeps … running at the end of a wrapped row', () => {
  const rows = transcriptRows([agent('', [{ tool: 'Bash', input: { command: 'pnpm ' + 'c'.repeat(200) } }])], 72, 400)
  expect(rows.length).toBe(2)
  expect(rows[1].text.endsWith('… running')).toBe(true)
  for (const row of rows) expect(widthOf(row.text)).toBeLessThanOrEqual(72)
})

test('an error result starts FAIL in the error colour', () => {
  const rows = transcriptRows(
    [agent('', [{ tool: 'Bash', input: { command: 'false' }, text: 'boom\nmore', isError: true }])],
    72,
    400,
  )
  expect(rows[1].text.startsWith('FAIL ')).toBe(true)
  expect(rows[1].color).toBe('error')
  expect(rows[2].text).toBe('  │ more')
})

test('a tool use with no text yet is still running', () => {
  const rows = transcriptRows([agent('', [{ tool: 'Bash', input: { command: 'pnpm install' } }])], 72, 400)
  expect(rows.length).toBe(1)
  expect(rows[0].text.startsWith('▸ Bash pnpm install')).toBe(true)
  expect(rows[0].text.endsWith('… running')).toBe(true)
})

test('a message with no text and no tool use is skipped', () => {
  expect(transcriptRows([agent(''), user('  ')], 72, 400)).toEqual([])
})

test('escape sequences, carriage returns and tabs leave no byte under 0x20', () => {
  const rows = transcriptRows(
    [user('\u001b[31mred\u001b[0m\rtext\twith tab'), agent('', [{ tool: 'Bash', input: { command: 'a\tb\u001b[1m' }, text: 'x\ty\r' }])],
    72,
    400,
  )
  for (const row of rows) {
    for (const byte of new TextEncoder().encode(row.text)) expect(byte).toBeGreaterThanOrEqual(0x20)
  }
})

test('4096 messages give the newest 400 rows', () => {
  const messages = Array.from({ length: 4096 }, (_, i) => user(`message ${i}`))
  const rows = transcriptRows(messages, 72, 400)
  expect(rows.length).toBe(400)
  expect(rows[399].text).toContain('message 4095')
  expect(rows[0].text).toContain('message 3696')
})

const stateBytes = (rows: unknown[]) =>
  new TextEncoder().encode(
    JSON.stringify({ runs: [], now: 0, shown: { kind: 'agent', agentId: 'a', run: 'r', transcript: { kind: 'rows', rows } } }),
  ).length

// A quarter of the 400-row cap, with a quarter of its byte limit (325 bytes a row): the same bound per row, a quarter of the layout work.
test('1-cell 3-byte characters at 100 columns stay under the byte limit', () => {
  const messages = Array.from({ length: 60 }, () => agent('€'.repeat(400)))
  const rows = transcriptRows(messages, 100, 100)
  expect(rows.length).toBe(100)
  expect(stateBytes(rows)).toBeLessThanOrEqual(32_500)
})

test('letters each followed by three combining marks stay under the byte limit', () => {
  const messages = Array.from({ length: 60 }, () => agent('é̂̃'.repeat(300)))
  const rows = transcriptRows(messages, 100, 100)
  expect(stateBytes(rows)).toBeLessThanOrEqual(32_500)
})

test('all-dim rows stay under 35 000 bytes', () => {
  const messages = Array.from({ length: 60 }, () =>
    agent('', [{ tool: 'Bash', input: { command: 'ls' }, text: Array.from({ length: 6 }, () => '€'.repeat(120)).join('\n') }]),
  )
  const rows = transcriptRows(messages, 100, 100)
  expect(rows.every(r => r.dim === true || r.text.startsWith('▸'))).toBe(true)
  expect(stateBytes(rows)).toBeLessThanOrEqual(35_000)
})

// Two pumps that overlap (the second starts while the first awaits the
// clock) make one read, not two.
test('two overlapping refreshes make one read', async () => {
  const store = createStore()
  store.shown = {
    kind: 'agent',
    agentId: 'agent-1',
    run: 'run-1',
    transcript: { kind: 'loading' },
    generation: 1,
    columns: 72,
    refreshedAt: 0,
    hasLanded: false,
    status: undefined,
  }
  let reads = 0
  let releaseClock: (value: number) => void = () => undefined
  const clock = new Promise<number>(resolve => {
    releaseClock = resolve
  })
  const never = new Promise(() => undefined)
  const fx: any = {
    clock: { now: () => clock, after: () => ({ cancel: () => undefined }), every: () => ({ cancel: () => undefined }) },
    session: { messages: () => ((reads += 1), never) },
    pane: { read: async () => ({ value: undefined }), write: async () => undefined },
    ui: { status: () => undefined },
  }
  const first = refreshTranscript(fx, store)
  const second = refreshTranscript(fx, store)
  releaseClock(1000)
  await Promise.all([first, second])
  expect(reads).toBe(1)
})

// The pre-clear tail: every row, no 12-row or 240-character cut, still sanitised.
const words = Array.from({ length: 400 }, (_, n) => `w${n}`).join(' ')

test('tailRows lays out a 2000-character answer on one line whole, its last row ending with the last word', () => {
  const answer = words.slice(0, 2000)
  const rows = tailRows([{ role: 'assistant', text: answer }], 40)
  expect(rows.length).toBeGreaterThanOrEqual(50)
  const body = rows.map(r => r.text.slice('agent  │ '.length)).join(' ')
  expect(body).toBe(answer)
  expect(rows[rows.length - 1].text.endsWith(answer.split(' ').pop()!)).toBe(true)
  expect(rows.every(r => widthOf(r.text) <= 40)).toBe(true)
})

test('tailRows keeps no escape sequence and no control character', () => {
  const esc = String.fromCharCode(27)
  const bel = String.fromCharCode(7)
  const rows = tailRows([{ role: 'user', text: `red ${esc}[31mtext${esc}[0m and a bell${bel}` }], 40)
  expect(rows.map(r => r.text)).toEqual(['person │ red text and a bell'])
  expect(rows.some(r => r.text.includes(esc) || r.text.includes(bel))).toBe(false)
})

test('tailRows draws every row of a long message: no `more rows` cut', () => {
  const text = Array.from({ length: 40 }, (_, n) => `line ${n}`).join('\n')
  const rows = tailRows([{ role: 'assistant', text }], 40)
  expect(rows.length).toBe(40)
  expect(rows[0].text).toBe('agent  │ line 0')
  expect(rows[39].text).toBe('       │ line 39')
  // The agent view keeps its 12-row cap.
  expect(transcriptRows([{ role: 'assistant', text }], 40, 400).some(r => r.text.includes('more rows'))).toBe(true)
})
