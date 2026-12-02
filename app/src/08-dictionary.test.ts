// Module 08 tests of the interface (docs/modules/08-dictionary-styles-and-languages.md,
// Acceptance tests): bullet 8, the style selector of the result view, in the popup's reducer; the
// interface halves of bullet 2 (Add to dictionary) and bullet 7 (the English-only notice); and
// the Settings → Dictionary tab's list. A test named `tNN: …` covers bullet NN, `s: …` a Scope
// bullet the numbered list leaves implicit, `e: …` an error path.
//
// Expected values come from the spec's Design notes (the events, the effects, the commands and
// their arguments, the sentences) and the fixtures below, which are true by construction: the
// sessions hold Harper's reference findings (tests/cases/08-dictionary-styles-and-languages/
// REFERENCE.md and module 01's), and each outcome's diff joins back into both texts.
//
// `reduce(s, e)` is pure and returns the effects to run, so its tests need no Tauri. For the
// components Tauri is faked: `invoke` answers from `answers`, and `listen` keeps its handlers so
// a test can send `popup://open`.

import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { createElement } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const fake = vi.hoisted(() => {
  const handlers = new Map<string, Array<(event: unknown) => void>>()
  const answers: Record<string, (args: Record<string, unknown>) => unknown> = {}
  return { handlers, answers }
})

vi.mock('@tauri-apps/api/core', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@tauri-apps/api/core')>()),
  isTauri: () => true,
  invoke: vi.fn(async (command: string, args?: Record<string, unknown>) => {
    const answer = fake.answers[command]
    return answer ? answer(args ?? {}) : undefined
  }),
}))

vi.mock('@tauri-apps/api/event', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@tauri-apps/api/event')>()),
  listen: vi.fn(async (name: string, handler: (event: unknown) => void) => {
    fake.handlers.set(name, [...(fake.handlers.get(name) ?? []), handler])
    return () => undefined
  }),
}))

import { invoke } from '@tauri-apps/api/core'
import { COMMANDS } from './ipc'
import { initial, reduce } from './state/popup'
import Popup from './windows/Popup'
import Settings from './windows/Settings'

type PopupState = Parameters<typeof reduce>[0]
type PopupEvent = Parameters<typeof reduce>[1]
type Effect = ReturnType<typeof reduce>['effects'][number]
type Session = Extract<PopupState, { view: 'check' }>['session']
type RewriteOutcome = Extract<PopupState, { view: 'result' }>['outcome']
type Action = Extract<PopupEvent, { type: 'action' }>['action']
type UiError = Extract<PopupEvent, { type: 'rewrite-failed' }>['error']
type View = PopupState['view']
/** The presets by the names the cache and `settings.json` hold (Design notes, Styles). */
type Style = 'own' | 'plain_english' | 'academic' | 'business'

// ---------------------------------------------------------------------------------------------
// Fixtures, in the shapes of docs/ARCHITECTURE.md §5. They are cast through `unknown`, so a field
// the interface's own types add or name more narrowly never stops them compiling.

/** Bullet 1's sentence in American English: Harper's reference finding, which has no fix. */
const UNKNOWN_WORD = {
  id: 'session-08',
  text: 'Zorbleflax is here.',
  findings: [
    {
      id: '0-10-spelling-c84c1a8f',
      category: 'spelling',
      harper_kind: 'Spelling',
      message: 'Did you mean to spell `Zorbleflax` this way?',
      span: { chars: [0, 10], bytes: [0, 10], utf16: [0, 10] },
      suggestions: [],
    },
  ],
  dialect: 'american',
  english: true,
} as unknown as Session

/** The same session once `Zorbleflax` is in the dictionary. */
const KNOWN_WORD = { ...UNKNOWN_WORD, findings: [] } as unknown as Session

/** Module 01's case b06-m01-enabled: one Spelling finding and one Grammar finding. */
const TWO_KINDS = {
  id: 'session-08',
  text: 'She will recieve an book tomorrow.',
  findings: [
    {
      id: '9-16-spelling-02f6c95a',
      category: 'spelling',
      harper_kind: 'Spelling',
      message: 'Did you mean to spell `recieve` this way?',
      span: { chars: [9, 16], bytes: [9, 16], utf16: [9, 16] },
      suggestions: [
        { kind: 'replace', text: 'receive' },
        { kind: 'replace', text: 'relieve' },
        { kind: 'replace', text: 'recipe' },
      ],
    },
    {
      id: '17-19-grammar-ea325d76',
      category: 'grammar',
      harper_kind: 'Miscellaneous',
      message: 'Incorrect indefinite article.',
      span: { chars: [17, 19], bytes: [17, 19], utf16: [17, 19] },
      suggestions: [{ kind: 'replace', text: 'a' }],
    },
  ],
  dialect: 'american',
  english: true,
} as unknown as Session

const ENGLISH_ONLY = "Checks are available for English only. Rewrites work in your text's language."

/** Bullet 7's paragraph as its session arrives: no findings, and the notice in their place. */
const FRENCH = {
  id: 'session-08',
  text: "Le marché du village se tient chaque samedi matin sur la place de l'église. Les habitants y achètent des légumes, du fromage et du pain frais, puis prennent un café ensemble avant de rentrer chez eux.",
  findings: [],
  dialect: 'british',
  english: false,
  check_notice: ENGLISH_ONLY,
} as unknown as Session

const ID = UNKNOWN_WORD.id

function outcome(fields: Record<string, unknown>): RewriteOutcome {
  return {
    warnings: [],
    accept_default: true,
    unchanged: false,
    ...fields,
  } as unknown as RewriteOutcome
}

/** Clearer on publik API in the author's own style. */
const CLEARER = outcome({
  result_id: 'result-clearer',
  text: 'Zorbleflax is here now.',
  diff: [{ equal: 'Zorbleflax is here' }, { insert: ' now' }, { equal: '.' }],
  provider_line: 'publik-balanced',
  charge_micros: 2100,
  style: 'own',
})

/** The same action again in Business. */
const CLEARER_BUSINESS = outcome({
  result_id: 'result-clearer-business',
  text: 'Zorbleflax has arrived.',
  diff: [
    { equal: 'Zorbleflax ' },
    { delete: 'is here' },
    { insert: 'has arrived' },
    { equal: '.' },
  ],
  provider_line: 'publik-balanced',
  charge_micros: 2100,
  style: 'business',
})

/** Fix grammar, which takes no style. */
const FIX_GRAMMAR = outcome({
  result_id: 'result-fix',
  text: 'Zorbleflax is here.',
  diff: [{ equal: 'Zorbleflax is here.' }],
  unchanged: true,
  provider_line: 'publik-fast',
  charge_micros: 210,
  style: 'own',
})

const INVALID_ANSWER = {
  kind: 'InvalidAnswer',
  message: 'The AI answer could not be used.',
} as UiError

// ---------------------------------------------------------------------------------------------
// Helpers.

/** The result view's selector chose `style` (Design notes, The default style). */
function styleEvent(style: Style): PopupEvent {
  return { type: 'style', style } as unknown as PopupEvent
}

/** Add to dictionary was pressed on a finding (Design notes, The popup). */
function addEvent(findingId: string): PopupEvent {
  return { type: 'add-to-dictionary', finding_id: findingId } as unknown as PopupEvent
}

/** The `rewrite` effect; without `style` the core uses the default of Settings → General. */
function rewrite(action: Action, variant: number, more: Record<string, unknown> = {}): Effect {
  return {
    call: 'rewrite',
    args: { session_id: ID, action, variant, ...more },
  } as unknown as Effect
}

function inView<V extends View>(s: PopupState, view: V): Extract<PopupState, { view: V }> {
  expect(s.view).toBe(view)
  return s as Extract<PopupState, { view: V }>
}

/** Runs `events` from `s` and returns the last state and every effect, in order. */
function run(s: PopupState, ...events: PopupEvent[]): { state: PopupState; effects: Effect[] } {
  let state = s
  const effects: Effect[] = []
  for (const event of events) {
    const next = reduce(state, event)
    state = next.state
    effects.push(...next.effects)
  }
  return { state, effects }
}

const CHECK = initial(UNKNOWN_WORD)

/** The result view of `action`, reached the way the popup reaches it. */
function resultOf(action: Action, o: RewriteOutcome, instruction?: string): PopupState {
  const pressed: PopupEvent =
    instruction === undefined ? { type: 'action', action } : { type: 'action', action, instruction }
  return run(CHECK, pressed, { type: 'rewrite-done', outcome: o }).state
}

function copy<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T
}

function deepFreeze<T>(value: T): T {
  if (value !== null && typeof value === 'object' && !Object.isFrozen(value)) {
    Object.freeze(value)
    for (const inner of Object.values(value)) deepFreeze(inner)
  }
  return value
}

function callsTo(command: string): Record<string, unknown>[] {
  return vi
    .mocked(invoke)
    .mock.calls.filter(([c]) => c === command)
    .map(([, a]) => (a ?? {}) as Record<string, unknown>)
}

/** Shows the popup for the session `session_get` answers with. */
async function openPopup(session: Session) {
  fake.answers.session_get = () => session
  render(createElement(Popup))
  await waitFor(() => expect(fake.handlers.get('popup://open')?.length ?? 0).toBeGreaterThan(0))
  await act(async () => {
    for (const h of fake.handlers.get('popup://open') ?? []) h({ payload: { session_id: ID } })
  })
}

beforeEach(() => {
  for (const k of Object.keys(fake.answers)) delete fake.answers[k]
  fake.handlers.clear()
  vi.mocked(invoke).mockClear()
  fake.answers.provider_status = () => ({ chat: 'local', publik: null, balance_line: null })
})

afterEach(() => {
  cleanup()
  delete window.__REDPEN_SETTINGS_TARGET__
})

// ---------------------------------------------------------------------------------------------
// Bullet 8: the style selector in the result view re-runs the action with the chosen preset.

describe('t08: the style selector of the result view', () => {
  it('t08: choosing a preset runs the same action again with that style, as variant 0', () => {
    const result = resultOf('clearer', CLEARER)
    const step = reduce(result, styleEvent('business'))
    expect(step.effects).toEqual([rewrite('clearer', 0, { style: 'business' })])
    const loading = inView(step.state, 'loading')
    expect(loading.action).toBe('clearer')
    expect(loading.session).toEqual(UNKNOWN_WORD)
  })

  it.each<Style>(['own', 'plain_english', 'academic', 'business'])(
    't08: the preset %s is sent by its name',
    (style) => {
      const { effects } = run(resultOf('shorter', CLEARER), styleEvent(style))
      expect(effects).toEqual([rewrite('shorter', 0, { style })])
    },
  )

  it.each<Action>(['clearer', 'shorter', 'more-formal', 'friendlier'])(
    't08: %s takes a preset',
    (action) => {
      const { effects } = run(resultOf(action, CLEARER), styleEvent('academic'))
      expect(effects).toEqual([rewrite(action, 0, { style: 'academic' })])
    },
  )

  it('t08: Custom keeps its instruction when the preset changes', () => {
    const result = resultOf('custom', CLEARER, 'make it warmer')
    const { effects } = run(result, styleEvent('plain_english'))
    expect(effects).toEqual([
      rewrite('custom', 0, { instruction: 'make it warmer', style: 'plain_english' }),
    ])
  })

  it('t08: a preset chosen after Another version starts again at variant 0', () => {
    const second = run(
      resultOf('clearer', CLEARER),
      { type: 'another-version' },
      { type: 'rewrite-done', outcome: CLEARER },
    )
    expect(second.effects).toEqual([rewrite('clearer', 1)])
    const { effects } = run(second.state, styleEvent('business'))
    expect(effects).toEqual([rewrite('clearer', 0, { style: 'business' })])
  })

  it('t08: Another version keeps the chosen style', () => {
    const styled = run(resultOf('clearer', CLEARER), styleEvent('business'), {
      type: 'rewrite-done',
      outcome: CLEARER_BUSINESS,
    })
    expect(inView(styled.state, 'result').outcome).toEqual(CLEARER_BUSINESS)
    const again = run(
      styled.state,
      { type: 'another-version' },
      { type: 'rewrite-done', outcome: CLEARER_BUSINESS },
      { type: 'another-version' },
    )
    expect(again.effects).toEqual([
      rewrite('clearer', 1, { style: 'business' }),
      rewrite('clearer', 2, { style: 'business' }),
    ])
  })

  it('t08: Try again after a failed styled rewrite sends the same style', () => {
    const failed = run(resultOf('clearer', CLEARER), styleEvent('academic'), {
      type: 'rewrite-failed',
      error: INVALID_ANSWER,
    })
    inView(failed.state, 'error')
    const { effects } = run(failed.state, { type: 'try-again' })
    expect(effects).toEqual([rewrite('clearer', 0, { style: 'academic' })])
  })

  it('t08: a first press names no style, so the default of Settings applies', () => {
    const { effects } = run(CHECK, { type: 'action', action: 'clearer' })
    expect(effects).toEqual([rewrite('clearer', 0)])
  })

  it('t08: after Fix grammar the event does nothing', () => {
    const result = resultOf('fix-grammar', FIX_GRAMMAR)
    const step = reduce(result, styleEvent('business'))
    expect(step.effects).toEqual([])
    expect(step.state).toEqual(result)
  })

  it('s: outside the result view the event does nothing', () => {
    const loading = run(CHECK, { type: 'action', action: 'clearer' }).state
    for (const state of [CHECK, loading]) {
      const step = reduce(state, styleEvent('business'))
      expect(step.effects).toEqual([])
      expect(step.state).toEqual(state)
    }
  })

  it('s: reduce never changes the state it is given', () => {
    const result = deepFreeze(copy(resultOf('clearer', CLEARER)))
    expect(() => reduce(result, styleEvent('business'))).not.toThrow()
    const check = deepFreeze(copy(CHECK))
    expect(() => reduce(check, addEvent('0-10-spelling-c84c1a8f'))).not.toThrow()
  })
})

// ---------------------------------------------------------------------------------------------
// Bullet 2, the interface half: Add to dictionary.

describe('t02: Add to dictionary', () => {
  it('t02: the event calls add_to_dictionary with the session and the finding', () => {
    const step = reduce(CHECK, addEvent('0-10-spelling-c84c1a8f'))
    expect(step.effects).toEqual([
      {
        call: 'add_to_dictionary',
        args: { session_id: ID, finding_id: '0-10-spelling-c84c1a8f' },
      },
    ])
    expect(step.state).toEqual(CHECK)
  })

  it('t02: its answer comes back as fix-applied, and the finding is gone', () => {
    const { state } = run(CHECK, addEvent('0-10-spelling-c84c1a8f'), {
      type: 'fix-applied',
      session: KNOWN_WORD,
    })
    const check = inView(state, 'check')
    expect(check.session).toEqual(KNOWN_WORD)
    expect(check.session.findings).toEqual([])
  })

  it('e: a refused add shows its error, with the session kept', () => {
    const error = {
      kind: 'Newer',
      message: 'The dictionary was written by a newer Redpen.',
    } as UiError
    const { state } = run(CHECK, addEvent('0-10-spelling-c84c1a8f'), {
      type: 'command-failed',
      error,
    })
    const failed = inView(state, 'error')
    expect(failed.error).toEqual(error)
    expect(failed.session).toEqual(UNKNOWN_WORD)
  })

  it('t02: the button on a Spelling finding adds its word and shows the re-check', async () => {
    fake.answers.add_to_dictionary = () => KNOWN_WORD
    await openPopup(UNKNOWN_WORD)
    // The finding has no fix to offer; Add to dictionary is offered all the same.
    fireEvent.click(await screen.findByRole('button', { name: 'Add to dictionary' }))
    await waitFor(() =>
      expect(callsTo('add_to_dictionary')).toEqual([
        { session_id: ID, finding_id: '0-10-spelling-c84c1a8f' },
      ]),
    )
    await screen.findByText('No issues found.')
    expect(screen.queryByRole('button', { name: 'Add to dictionary' })).toBeNull()
    expect(callsTo('rewrite')).toEqual([])
  })

  it('t02: the button shows on Spelling findings only', async () => {
    await openPopup(TWO_KINDS)
    const buttons = await screen.findAllByRole('button', { name: 'Add to dictionary' })
    expect(buttons).toHaveLength(1)
    // It sits with the Spelling finding, not with the Grammar one.
    const spelling = screen.getByText('Did you mean to spell `recieve` this way?').closest('li')
    const grammar = screen.getByText('Incorrect indefinite article.').closest('li')
    expect(spelling).not.toBeNull()
    expect(grammar).not.toBeNull()
    expect(within(spelling as HTMLElement).getByRole('button', { name: 'Add to dictionary' })).toBe(
      buttons[0],
    )
    expect(
      within(grammar as HTMLElement).queryByRole('button', { name: 'Add to dictionary' }),
    ).toBeNull()
  })
})

// ---------------------------------------------------------------------------------------------
// Bullet 7, the interface half: the English-only notice in place of the findings list.

describe('t07: text in another language', () => {
  it('t07: the popup shows the notice instead of the findings list', async () => {
    await openPopup(FRENCH)
    await screen.findByText(ENGLISH_ONLY)
    expect(screen.queryByText('No issues found.')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Add to dictionary' })).toBeNull()
    // Rewrites stay on offer: they work in the text's language.
    expect(screen.getByRole('button', { name: /Clearer/ })).toBeTruthy()
  })

  it('t07: an English session shows no notice', async () => {
    await openPopup(KNOWN_WORD)
    await screen.findByText('No issues found.')
    expect(screen.queryByText(ENGLISH_ONLY)).toBeNull()
    expect(screen.queryByText(/English only/)).toBeNull()
  })
})

// ---------------------------------------------------------------------------------------------
// Scope: the commands, and the Settings → Dictionary tab.

/** `settings.json` with this module's setting (docs/ARCHITECTURE.md §4, Design notes). */
const SETTINGS = {
  version: 1,
  hotkeys: { check: 'Ctrl+Alt+R' },
  check: { dialect: 'british', disabled_categories: [] },
  rewrite: { default_style: 'own' },
  providers: {
    chat: null,
    rewrite_quality: 'standard',
    search: null,
    own_key: { base_url: '', chat_model: '' },
    local: { chat_base_url: '', chat_model: null },
  },
  privacy: {
    redaction: true,
    remember_answers_days: 7,
    sent_log: false,
    blocklist: ['keepass.exe'],
  },
  capture: { copy_timeout_ms: 400, paste_restore_delay_ms: 250 },
  plagiarism: { citation_style: 'apa' },
  ui: { start_with_os: false, update_check: false, paused: false, welcomed: true },
  platform: 'windows',
}

describe('s: the dictionary in Settings', () => {
  it('s: the interface knows the six commands of this module', () => {
    for (const command of [
      'dictionary_list',
      'dictionary_add',
      'dictionary_remove',
      'dictionary_import',
      'dictionary_export',
      'add_to_dictionary',
    ]) {
      expect(COMMANDS as readonly string[]).toContain(command)
    }
  })

  it('s: the Dictionary tab lists the words dictionary_list returns', async () => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'dictionary' }
    fake.answers.settings_get = () => SETTINGS
    fake.answers.sent_log_list = () => []
    // docs/ARCHITECTURE.md §4's example entries, and bullet 1's word.
    fake.answers.dictionary_list = () => [
      { term: 'Redpen', added: '2026-09-29' },
      { term: 'Siobhán', added: '2026-09-29' },
      { term: 'Zorbleflax', added: '2026-09-30' },
    ]
    render(createElement(Settings))
    expect(await screen.findByRole('tab', { name: 'Dictionary' })).toBeTruthy()
    for (const term of ['Redpen', 'Siobhán', 'Zorbleflax']) {
      expect(await screen.findByText(term)).toBeTruthy()
    }
    expect(callsTo('dictionary_list').length).toBeGreaterThan(0)
  })
})
