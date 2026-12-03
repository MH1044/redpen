// Unit tests of the plagiarism state's own helpers: cutting the text at the report's byte spans,
// the choice of a sentence, the style menu's values, and the popup reducer's paths around the
// plagiarism view that the module's acceptance tests leave implicit.

import { describe, expect, it } from 'vitest'
import type { PlagiarismReport, ReportSentence, Session } from '../ipc'
import {
  CITATION_STYLES,
  DISCLAIMER,
  IDLE,
  PLAGIARISM_TOOLTIP,
  citationStyleOf,
  reduce,
  reportSegments,
  sentenceNote,
  sourceDate,
  stopLinkLabel,
  utf16Offsets,
} from './plagiarism'
import { initial, reduce as reducePopup, wayOut, type PopupState } from './popup'
import { settingsTarget, webSearchLine } from './settings'

function sentence(
  index: number,
  start: number,
  end: number,
  over: Partial<ReportSentence> = {},
): ReportSentence {
  return {
    index,
    start,
    end,
    state: { state: 'search', query: '"q"' },
    label: null,
    searched: true,
    failed: null,
    sources: [],
    ...over,
  }
}

const SOURCE = {
  result_id: 'p1',
  url: 'https://www.example.org/reefs/coral',
  title: 'Coral reefs of the world',
  site: 'www.example.org',
  age: '2026-09-30',
  label: 'found' as const,
  strength_permille: 1000,
}

function report(sentences: ReportSentence[]): PlagiarismReport {
  return {
    sentences,
    summary: 'Found on the web: 1 of 2 checked sentences · Similar text: 0',
    not_checked: [],
    provider: 'publik',
    provider_line: 'Searched with publik API · 2 searches · $0.02',
    searches: 2,
    charge_micros: 20000,
    stopped_after: null,
    stop: null,
  }
}

describe('byte spans in a JavaScript string', () => {
  it('counts UTF-8 bytes against UTF-16 units', () => {
    // é is 2 bytes and 1 unit; the emoji is 4 bytes and 2 units; 語 is 3 bytes and 1 unit.
    const text = 'aé😀語b'
    expect(utf16Offsets(text, [0, 1, 3, 7, 10, 11])).toEqual([0, 1, 2, 4, 5, 6])
    // Offsets past the end stop at the end.
    expect(utf16Offsets('ab', [5])).toEqual([2])
    expect(utf16Offsets('', [0])).toEqual([0])
  })

  it('cuts the text at the sentences and keeps what lies between', () => {
    const text = 'Café reefs grow. Second one here.'
    // "Café reefs grow." is 17 bytes (é is two); the space after it belongs to no sentence.
    const sentences = [
      sentence(0, 0, 17, { label: 'found', sources: [SOURCE] }),
      sentence(1, 18, 34, { label: 'similar' }),
    ]
    expect(reportSegments(text, sentences)).toEqual([
      { text: 'Café reefs grow.', index: 0, mark: 'found', hasSources: true },
      { text: ' ' },
      { text: 'Second one here.', index: 1, mark: 'similar' },
    ])
    // Together the runs are the text.
    expect(
      reportSegments(text, sentences)
        .map((s) => s.text)
        .join(''),
    ).toBe(text)
  })

  it('says why a sentence was not searched', () => {
    const quoted = sentence(0, 0, 4, { state: { state: 'quoted' }, searched: false })
    const hidden = sentence(1, 5, 9, { state: { state: 'private_details' }, searched: false })
    const failed = sentence(2, 10, 14, {
      searched: false,
      failed: 'The search provider failed for this sentence; nothing was charged.',
    })
    expect(sentenceNote(quoted)).toBe('Quoted, not checked')
    expect(sentenceNote(hidden)).toBe('Not checked: contains private details')
    expect(sentenceNote(failed)).toBe(
      'The search provider failed for this sentence; nothing was charged.',
    )
    expect(sentenceNote(sentence(3, 15, 19))).toBeNull()
    expect(reportSegments('Aaaa Bbbb', [quoted, hidden])[0]).toMatchObject({
      note: 'Quoted, not checked',
    })
  })
})

describe('the report', () => {
  it('opens on the first sentence with sources, and a click chooses another', () => {
    const r = report([
      sentence(0, 0, 4),
      sentence(1, 5, 9, { label: 'found', sources: [SOURCE] }),
      sentence(2, 10, 14, { label: 'similar', sources: [{ ...SOURCE, result_id: 'p2' }] }),
    ])
    const shown = reduce(IDLE, { type: 'report', report: r }).state
    expect(shown).toMatchObject({ phase: 'report', selected: 1 })
    expect(reduce(shown, { type: 'select', index: 2 }).state).toMatchObject({ selected: 2 })
    // Nothing matched: nothing is chosen.
    const empty = reduce(IDLE, { type: 'report', report: report([sentence(0, 0, 4)]) }).state
    expect(empty).toEqual({ phase: 'report', report: report([sentence(0, 0, 4)]) })
    expect(reduce(shown, { type: 'reset' }).state).toEqual(IDLE)
  })

  it('Cancel asks for nothing unless searches are running', () => {
    expect(reduce(IDLE, { type: 'cancel', session_id: 's1' }).effects).toEqual([])
    const r = reduce(IDLE, { type: 'report', report: report([]) }).state
    expect(reduce(r, { type: 'cancel', session_id: 's1' }).effects).toEqual([])
  })

  it('names its styles, dates and strings as the spec does', () => {
    expect(CITATION_STYLES.map((s) => s.label)).toEqual(['APA 7', 'MLA 9', 'Chicago 18'])
    expect(citationStyleOf('mla9')).toBe('mla9')
    expect(citationStyleOf('harvard')).toBe('apa7')
    expect(citationStyleOf(undefined)).toBe('apa7')
    expect(sourceDate('2026-09-30')).toBe('2026-09-30')
    expect(sourceDate('3 days ago')).toBeNull()
    expect(sourceDate(null)).toBeNull()
    expect(PLAGIARISM_TOOLTIP).toBe('Up to 8 searches · up to $0.08 with publik API')
    expect(DISCLAIMER).toBe(
      'Redpen compares your text with search result snippets and does not open the pages. A match means the words appear on the web, not that they were copied. Check a citation against the page before you use it.',
    )
    expect(stopLinkLabel('claimed')).toBe('Add a plan or pack')
    expect(stopLinkLabel('anonymous')).toBe('Sign in with publik')
    expect(stopLinkLabel(null)).toBe('Sign in with publik')
  })
})

describe('the popup around the plagiarism view', () => {
  const SESSION = {
    id: 's1',
    text: 'Coral reefs grow slowly.',
    findings: [],
    dialect: 'british',
    english: true,
  } as unknown as Session
  const key = (k: string) =>
    ({ type: 'key', key: k, ctrl: false, shift: false, inInstruction: false }) as const
  const CHECK = { call: 'plagiarism_check', args: { session_id: 's1' } }
  const CANCEL = { call: 'plagiarism_cancel', args: { session_id: 's1' } }

  it('the button and key 7 open the plagiarism view; Back and Escape cancel what runs', () => {
    const pressed = reducePopup(initial(SESSION), { type: 'plagiarism' })
    expect(pressed.state.view).toBe('plagiarism')
    expect(pressed.effects).toEqual([CHECK])
    expect(reducePopup(initial(SESSION), key('7')).state.view).toBe('plagiarism')
    // The rewrite keys and a second 7 do nothing there.
    for (const k of ['1', '6', '7']) {
      expect(reducePopup(pressed.state, key(k))).toEqual({ state: pressed.state, effects: [] })
    }
    for (const leave of [key('Escape'), { type: 'back' } as const]) {
      const left = reducePopup(pressed.state, leave)
      expect(left.state).toEqual({ view: 'check', session: SESSION })
      expect(left.effects).toEqual([CANCEL])
    }
  })

  it('an error that is not the consent stays in the plagiarism view', () => {
    const pressed = reducePopup(initial(SESSION), { type: 'plagiarism' }).state
    const error = { kind: 'TooFew', message: 'Select at least 40 words…' }
    expect(reducePopup(pressed, { type: 'plagiarism-failed', error }).state).toBe(pressed)
  })

  it('publik API already set up: the check runs as soon as it is chosen', () => {
    const pressed = reducePopup(initial(SESSION), { type: 'plagiarism' }).state
    const consent = reducePopup(pressed, {
      type: 'plagiarism-failed',
      error: { kind: 'NeedsSearchConsent', message: 'm', consent: null },
    }).state
    expect(consent).toEqual({ view: 'search-consent', session: SESSION, info: null })
    const chosen = reducePopup(consent, { type: 'search-chosen' })
    expect(chosen.state.view).toBe('plagiarism')
    expect(chosen.effects).toEqual([CHECK])
    // Set up just now with a balance: the same.
    const funded = reducePopup(consent, {
      type: 'connected',
      outcome: { run_pending: true } as never,
    })
    expect(funded.effects).toEqual([CHECK])
    // Setting up failed: the error, and nothing is searched.
    const failed = reducePopup(consent, {
      type: 'connect-failed',
      error: { kind: 'NoAppToken', message: 'This build has no publik API app token.' },
    })
    expect(failed.state.view).toBe('error')
    expect(failed.effects).toEqual([])
  })

  it('the first-run card of a pending check offers the own search key, not a local model', () => {
    const card = { run_pending: false, claim_state: 'anonymous' } as never
    const state: PopupState = { view: 'first-run', session: SESSION, pending: 'plagiarism', card }
    const own = reducePopup(state, { type: 'search-consent', choice: 'own_key' })
    expect(own.effects).toEqual([{ call: 'open_settings', tab: 'providers', section: 'search' }])
    // The computer is set up already: Continue has nothing to do there.
    expect(reducePopup(state, { type: 'search-consent', choice: 'publik' }).effects).toEqual([])
    expect(reducePopup(state, { type: 'account' }).effects).toEqual([
      { call: 'open_account_link', kind: 'claim' },
    ])
  })

  it('the message after a cancelled consent points at Settings → Providers → Web search', () => {
    const error = {
      kind: 'NeedsSearchProvider',
      message:
        'Plagiarism checks need publik API or a Brave Search API key (Settings → Providers).',
    }
    expect(wayOut(error, false)).toEqual({ kind: 'settings', section: 'search' })
  })
})

describe('Settings → Providers → Web search', () => {
  it('opens at the section and says what a check searches with', () => {
    expect(settingsTarget({ tab: 'providers', section: 'search' })).toEqual({
      tab: 'providers',
      section: 'search',
    })
    expect(webSearchLine(true, 'publik', true)).toBe(
      'Plagiarism checks search with your Brave Search API key.',
    )
    expect(webSearchLine(false, 'publik', true)).toBe(
      'Plagiarism checks search with publik API: one cent a search, at most $0.08 a check.',
    )
    for (const [search, ready] of [
      [null, true],
      ['publik', false],
      ['own_key', true],
    ] as const) {
      expect(webSearchLine(false, search, ready)).toBe(
        'Not set up yet: the first press of Plagiarism check asks how to search.',
      )
    }
  })
})
