// The programme window: rows as data from the JSON greenlift answers.
// `goldenAnswer` is a copy of tests/fixtures/programme-session.golden.json, the
// file the Rust test pins `greenlift programme session --json` to. A plugin test
// cannot read a file that is not code (the runner loads .ts modules only), so
// a change to the golden file is copied here.

import { expect, test } from 'claude-code/testing'
import {
  clockText,
  launchesSummary,
  staleLaunchesSummary,
  launchRows,
  programmeLayers,
  programmeRows,
  programmeStatus,
  type LaunchesShown,
  type LaunchRow,
  type ProgrammeMap,
  type ProgrammeTicket,
} from '../hooks/map.ts'
import { extraOf, layoutPane, MIN_ROWS } from '../hooks/pane.ts'
import { decodeView } from '../hooks/programme.ts'
import { widthOf } from '../hooks/transcript.ts'

const goldenAnswer = {
  "programme": {
    "counts": {
      "blocked": 1,
      "closed": 1,
      "frontier": 1,
      "in_flight": 1,
      "open": 3,
      "out_of_scope": 1
    },
    "holder": "self",
    "kind": "work",
    "ready": [
      "t4"
    ],
    "repo": "alpha",
    "slug": "p",
    "ticket": "t2",
    "tickets": [
      {
        "blocked_by": [],
        "dependents": [
          "t2"
        ],
        "due": null,
        "held": false,
        "id": "t1",
        "name": "First",
        "open_blockers": [],
        "status": "closed"
      },
      {
        "blocked_by": [
          "t1"
        ],
        "dependents": [
          "t3"
        ],
        "due": null,
        "held": true,
        "id": "t2",
        "name": "Second",
        "open_blockers": [],
        "status": "in_flight"
      },
      {
        "blocked_by": [
          "t2"
        ],
        "dependents": [],
        "due": null,
        "held": false,
        "id": "t3",
        "name": "Third",
        "open_blockers": [
          "t2"
        ],
        "status": "blocked"
      },
      {
        "blocked_by": [],
        "dependents": [],
        "due": "2099-12-01",
        "held": false,
        "id": "t4",
        "name": "Fourth",
        "open_blockers": [],
        "status": "frontier"
      },
      {
        "blocked_by": [],
        "dependents": [],
        "due": null,
        "held": false,
        "id": "t5",
        "name": "Fifth",
        "open_blockers": [],
        "status": "out_of_scope"
      }
    ]
  }
}

const golden = (): ProgrammeMap => structuredClone(goldenAnswer.programme) as ProgrammeMap

const texts = (view: ProgrammeMap, width = 80) => programmeRows(view, width).map(r => r.text)

const ticket = (id: string, status: ProgrammeTicket['status'], extra: Partial<ProgrammeTicket> = {}): ProgrammeTicket => ({
  id,
  name: `Name ${id}`,
  status,
  blocked_by: [],
  open_blockers: [],
  dependents: [],
  due: null,
  held: false,
  ...extra,
})

test('the golden answer draws the window around the current ticket', () => {
  expect(texts(golden())).toEqual([
    'programme p · alpha',
    '✓ 1 closed',
    '✓ t1 First',
    '│',
    '▶ t2 Second ◀ you',
    '└─ · t3 Third (needs t2)',
    'ready: t4 (due 12-01)',
    '3 open · 1 ready · 1 blocked · 1 in flight · 1 out of scope',
  ])
  expect(programmeStatus(golden())).toBe('▶ p t2')
})

test('dependents carry ready, blocked and in flight glyphs; closed and out of scope never do', () => {
  const view: ProgrammeMap = {
    ...golden(),
    tickets: [
      ticket('c', 'in_flight', { dependents: ['a', 'b', 'd', 'e', 'f'] }),
      ticket('a', 'frontier', { blocked_by: ['c'] }),
      ticket('b', 'blocked', { blocked_by: ['c', 'x'], open_blockers: ['c', 'x'] }),
      ticket('d', 'in_flight', { blocked_by: ['c'] }),
      ticket('e', 'closed', { blocked_by: ['c'] }),
      ticket('f', 'out_of_scope', { blocked_by: ['c'] }),
    ],
    ticket: 'c',
    ready: [],
  }
  const rows = texts(view)
  expect(rows).toContain('├─ ○ a Name a')
  expect(rows).toContain('├─ · b Name b (needs c, x)')
  expect(rows).toContain('├─ ▶ d Name d (in flight)')
  expect(rows.find(r => r.startsWith('└─ ✓ e') || r.startsWith('├─ ✓ e'))).toBeDefined()
})

test('at most four dependents, then a +n more row', () => {
  const ids = ['a', 'b', 'c', 'd', 'e', 'f']
  const view: ProgrammeMap = {
    ...golden(),
    ticket: 'z',
    tickets: [ticket('z', 'in_flight', { dependents: ids }), ...ids.map(id => ticket(id, 'frontier', { blocked_by: ['z'] }))],
    ready: [],
  }
  const rows = texts(view)
  expect(rows.filter(r => r.startsWith('├─ ○')).length).toBe(4)
  expect(rows).toContain('└─ +2 more')
})

test('a closed or out-of-scope dependent gets neither the ready nor the active glyph', () => {
  const view: ProgrammeMap = {
    ...golden(),
    ticket: 'z',
    tickets: [
      ticket('z', 'in_flight', { dependents: ['a', 'b'] }),
      ticket('a', 'closed', { blocked_by: ['z'] }),
      ticket('b', 'out_of_scope', { blocked_by: ['z'] }),
    ],
    ready: [],
  }
  const rows = texts(view).filter(r => /^[├└]─/.test(r))
  expect(rows.length).toBe(2)
  for (const row of rows) expect(/[○▶]/.test(row)).toBe(false)
})

test('the ready list keeps greenlift order and wraps onto two rows at most', () => {
  const ids = ['t10', 't11', 't12', 't13', 't14', 't15', 't16', 't17', 't18']
  const view: ProgrammeMap = {
    ...golden(),
    ready: ids,
    tickets: [...golden().tickets, ...ids.map(id => ticket(id, 'frontier', { due: id === 't10' ? '2026-11-24' : null }))],
  }
  const rows = texts(view, 30)
  const at = rows.findIndex(r => r.startsWith('ready:'))
  expect(rows[at]).toBe('ready: t10 (due 11-24) · t11')
  expect(rows[at + 1].startsWith('       ')).toBe(true)
  expect(rows[at + 2].startsWith('       ')).toBe(false)
  expect(rows.slice(at, at + 2).every(r => widthOf(r) <= 30)).toBe(true)
})

test('an error-shape programme is one dim line', () => {
  const rows = programmeRows({ repo: 'alpha', slug: 'p', ticket: 't2', kind: 'work', error: 'repository gone' }, 60)
  expect(rows).toEqual([{ text: 'programme p · repository gone · greenlift programme session', dim: true }])
})

test('rows are cut in terminal cells, so wide text never passes the width', () => {
  const view: ProgrammeMap = {
    ...golden(),
    tickets: golden().tickets.map(t => (t.id === 't2' ? { ...t, name: '日本語の長い名前がここに続きます続きます' } : t)),
  }
  for (const width of [24, 40]) {
    for (const row of programmeRows(view, width)) expect(widthOf(row.text)).toBeLessThanOrEqual(width)
  }
  expect(texts(view, 24).find(r => r.startsWith('▶'))!.endsWith('◀ you')).toBe(true)
})

test('under pressure the window shrinks to head, current and counts, then to the current row', () => {
  const layers = programmeLayers(golden(), 80)
  expect(layers.reduced.map(r => r.text)).toEqual([
    'programme p · alpha',
    '▶ t2 Second ◀ you',
    '3 open · 1 ready · 1 blocked · 1 in flight · 1 closed · 1 out of scope',
  ])
  expect(layers.current.map(r => r.text)).toEqual(['▶ t2 Second ◀ you'])
})

// follow-ups f69: the launched tickets under the window.

const localSecs = (h: number, m: number, day = 10) => new Date(2026, 11, day, h, m).getTime() / 1000

const launched = (rows: Record<string, unknown>[], readAt = localSecs(15, 25) * 1000): LaunchesShown => ({
  slug: 'follow-ups',
  readAt,
  rows: rows.map((row, i) => ({ ticket: `f${i}`, state: 'running', heartbeat: null, launchedAt: i, ...row }) as LaunchRow),
})

test('a heartbeat shows its local clock time, with the day when it is not today', () => {
  const now = localSecs(15, 25) * 1000
  expect(clockText(localSecs(15, 20) * 1000, now)).toBe('15:20')
  expect(clockText(localSecs(13, 20, 9) * 1000, now)).toBe('12-09 13:20')
  const rows = launchRows(launched([{ heartbeat: { tool: 'Bash (Run the suite)', at: localSecs(15, 20) } }]), 72, now)
  expect(rows.map(r => r.text)).toEqual(['launches follow-ups · as of 15:25', '⇢ f0 running · Bash (Run the suite) at 15:20'])
  expect(launchesSummary(launched([{}, { state: 'done', report: 'DONE x' }, { state: 'unrecorded' }]), 72, now).text).toBe(
    'launches: 1 running · 1 unrecorded · 1 done · as of 15:25',
  )
  expect(staleLaunchesSummary(launched([{}]), 72, localSecs(0, 5, 11) * 1000).text).toBe(
    'launches: 1 running · as of 12-10 15:25 · may be stale',
  )
})

test('launch rows fit every width, wide characters included, at most four', () => {
  const shown = launched([
    { heartbeat: { tool: 'Bash (テストを実行する長い説明文です)', at: localSecs(15, 20) } },
    { state: 'held', report: 'HELD needs a secret' },
    { state: 'ended', reason: 'gone with no result; its claim is still held' },
    { state: 'unrecorded' },
    { state: 'done', report: 'DONE https://example.com/pull/1' },
  ])
  for (const width of [12, 24, 40]) {
    const rows = launchRows(shown, width, shown.readAt)
    for (const row of rows) expect(widthOf(row.text)).toBeLessThanOrEqual(width)
    expect(rows.length).toBe(1 + 4)
    expect(rows[rows.length - 1].text).toBe('+2 more')
    expect(widthOf(staleLaunchesSummary(shown, width, shown.readAt).text)).toBeLessThanOrEqual(width)
  }
})

test('launches with no view fit the pane at small rooms and keep their summary', () => {
  const now = localSecs(15, 25) * 1000
  const shown = launched([{}, { state: 'done', report: 'DONE x' }, { state: 'held', report: 'HELD y' }])
  for (const rows of [3, 6, 12]) {
    const extra = extraOf({ runs: [], now, programme: { launches: shown } }, 40)
    const drawn = layoutPane([], { rows, columns: 40, now }, undefined, extra)
    expect(drawn.length).toBeLessThanOrEqual(Math.max(rows, MIN_ROWS))
    expect(drawn.some(r => r.text.startsWith('launches: 1 running') || r.text.startsWith('launches follow-ups'))).toBe(true)
  }
})

test('a waiting ticket is decoded and drawn with its condition and check time', () => {
  const at = localSecs(15, 25)
  const wait = { condition: 'github-release:o/r>=2.0', state: 'unmet' as const, latest: 'v1.0', reason: null, checked_unix: at }
  const answer: ProgrammeMap = {
    ...golden(),
    counts: { ...golden().counts, held: 1, waiting: 1 },
    tickets: [...golden().tickets.map(t => (t.id === 't3' ? { ...t, status: 'waiting' as const, waits_on: [wait] } : t)), ticket('h', 'held')],
  }
  const view = decodeView(answer) as ProgrammeMap
  expect(view).toBeDefined()
  const rows = programmeRows(view, 100, at * 1000).map(r => r.text)
  expect(rows).toContain('└─ ◷ t3 Third (waits on o/r>=2.0, checked 15:25)')
  expect(rows[rows.length - 1]).toContain('1 held · 1 waiting')
  const two = { ...answer, tickets: answer.tickets.map(t => (t.id === 't3' ? { ...t, waits_on: [wait, wait] } : t)) }
  const narrow = programmeRows(decodeView(two) as ProgrammeMap, 30, at * 1000).map(r => r.text)
  for (const row of narrow) expect(widthOf(row)).toBeLessThanOrEqual(30)
  expect(programmeRows(decodeView(two) as ProgrammeMap, 100, at * 1000).map(r => r.text)).toContain(
    '└─ ◷ t3 Third (waits on o/r>=2.0, checked 15:25 +1)',
  )
  const unchecked = { ...wait, state: 'nonsense' }
  expect(decodeView({ ...answer, tickets: [{ ...ticket('x', 'waiting'), waits_on: [unchecked] }] })).toBeUndefined()
})
