// Module 09 tests of the interface's state (docs/modules/09-plagiarism-check.md, Acceptance
// tests): the plagiarism reducer and its progress line (bullet 18), and the popup reducer's new
// key and view (bullets 13 and 16, the popup's half; the core half of 13, 16 and 18 is in
// crates/redpen-core/tests/09_plagiarism.rs). A test named `tNN: …` covers bullet NN, `s: …` a
// Scope bullet the numbered list leaves implicit.
//
// Expected values come from the spec: the Design notes' `PlagiarismState`, `progressLine`, the
// popup's view `search-consent` and key `7` with its effect, Scope 9 (the message after a
// cancelled consent), Scope 10 (the consent's strings and buttons, the first-run card at $0.00)
// and Scope 5 (Cancel). The fixtures are true by construction: the report is the shape of the
// Design notes' `PlagiarismReport` for a check Cancel stopped after three of eight searches.
//
// The Design notes give the states, the progress line and the popup's new effect, and leave the
// events' names open. Every event is built in `ev` below, so another name changes one line
// there and no expected value.

import { describe, expect, it } from 'vitest'
import { initial, reduce as reducePopup } from './popup'
import { progressLine, reduce } from './plagiarism'

type PlagiarismState = Parameters<typeof reduce>[0]
type PlagiarismEvent = Parameters<typeof reduce>[1]
type PopupState = Parameters<typeof reducePopup>[0]
type PopupEvent = Parameters<typeof reducePopup>[1]
type Session = Extract<PopupState, { view: 'check' }>['session']
type Searching = Extract<PlagiarismState, { phase: 'searching' }>

const ID = 'session-09'

// ---------------------------------------------------------------------------------------------
// The events, in one place. They are cast through `unknown`, so a field the interface's own
// types add or name more narrowly never stops them compiling.

const ev = {
  /** The check was sent: `total` searches planned with this provider. */
  started: (provider: 'publik' | 'own_key', total: number) =>
    ({ type: 'started', provider, total }) as unknown as PlagiarismEvent,
  /** The `plagiarism_progress` event: `done` of `total` searches have finished. */
  progress: (done: number, total: number) =>
    ({ type: 'progress', done, total }) as unknown as PlagiarismEvent,
  /** `plagiarism_check` answered with its report. */
  report: (report: unknown) => ({ type: 'report', report }) as unknown as PlagiarismEvent,
  /** `plagiarism_check` failed before any search. */
  failed: (error: unknown) => ({ type: 'failed', error }) as unknown as PlagiarismEvent,
  /** The Cancel button while searching. */
  cancel: () => ({ type: 'cancel', session_id: ID }) as unknown as PlagiarismEvent,

  /** The popup: a key press outside or inside the instruction field. */
  key: (key: string, inInstruction = false) =>
    ({ type: 'key', key, ctrl: false, shift: false, inInstruction }) as unknown as PopupEvent,
  /** The popup: `plagiarism_check` answered `NeedsSearchConsent`. */
  needsConsent: (info: unknown) =>
    ({
      type: 'plagiarism-failed',
      error: {
        kind: 'NeedsSearchConsent',
        message: 'Choose how Redpen searches the web',
        consent: info,
      },
    }) as unknown as PopupEvent,
  /** The popup: a button of the search consent. */
  choose: (choice: 'publik' | 'own_key') =>
    ({ type: 'search-consent', choice }) as unknown as PopupEvent,
  /** The popup: Cancel. */
  cancelPopup: () => ({ type: 'cancel' }) as unknown as PopupEvent,
  /** The popup: `search_choose("publik")` set publik API up; what `publik_connect` returned. */
  connected: (outcome: unknown) => ({ type: 'connected', outcome }) as unknown as PopupEvent,
}

// ---------------------------------------------------------------------------------------------
// Fixtures.

const SESSION = {
  id: ID,
  text: 'Coral reefs grow slowly in warm shallow water near the coast.',
  findings: [],
  dialect: 'american',
  english: true,
} as unknown as Session

/** A sentence of the report: searched or not, with the sources of a match. */
function sentence(index: number, searched: boolean, label: 'found' | 'similar' | null) {
  return {
    index,
    start: index * 10,
    end: index * 10 + 9,
    state: { state: 'search', query: `"phrase ${index}"` },
    label,
    searched,
    failed: null,
    sources:
      label === null
        ? []
        : [
            {
              result_id: 'p1',
              url: 'https://www.example.org/reefs/coral',
              title: 'Coral reefs of the world',
              site: 'www.example.org',
              age: '2026-09-30',
              label,
              strength_permille: 1000,
            },
          ],
  }
}

/** What `plagiarism_check` returns after Cancel stopped it at three of eight searches. */
const THREE_OF_EIGHT = {
  sentences: [0, 1, 2, 3, 4, 5, 6, 7].map((i) => sentence(i, i < 3, i === 0 ? 'found' : null)),
  summary: 'Found on the web: 1 of 3 checked sentences · Similar text: 0',
  not_checked: [],
  provider: 'publik',
  provider_line: 'Searched with publik API · 3 searches · $0.03',
  searches: 3,
  charge_micros: 30000,
  stopped_after: null,
  stop: null,
}

// Scope 10, the search consent's strings.
const TITLE = 'Choose how Redpen searches the web'
const DATA_PATH =
  'A plagiarism check sends up to eight short phrases from the text you selected, each at most twelve words, to a web search, and nothing else. It runs only when you press Plagiarism check.'
// docs/modules/03-publik.md: publik's disclosure.
const DISCLOSURE =
  "Requests go through publik's servers to a shared AI model account. publik does not train on them and keeps no request bodies beyond a 24-hour fingerprint that stops a request being charged twice. The AI provider's own abuse monitoring applies."
const COST_LINE = 'Each search uses some of your publik plan, at most 8 a check.'
// Scope 9.
const NEEDS_PROVIDER =
  'Plagiarism checks need publik API or a Brave Search API key (Settings → Providers).'

const NO_CREDENTIAL = {
  title: TITLE,
  data_path: DATA_PATH,
  disclosure: DISCLOSURE,
  cost_line: null,
}
const WITH_CREDENTIAL = {
  title: TITLE,
  data_path: DATA_PATH,
  disclosure: null,
  cost_line: COST_LINE,
}

/** `publik_connect` on a computer whose new balance is $0.00: the pending call is not sent. */
const EMPTY_BALANCE = {
  run_pending: false,
  balance_line: '$0.00 · link this computer for $0.05 of free use',
  cost_sentence: 'A rewrite costs about a fifth of a cent.',
  claim_url: 'https://publikhq.com/claim/fake-claim-token',
  claim_state: 'anonymous',
  status: { balance_micros: 0, claim_state: 'anonymous' },
}

const IDLE = { phase: 'idle' } as PlagiarismState

function calls(effects: readonly unknown[]): string[] {
  return effects.map((e) => (e as { call: string }).call)
}

/** The popup after key 7 and the answer `NeedsSearchConsent` carrying `info`. */
function consentView(info: unknown): PopupState {
  const pressed = reducePopup(initial(SESSION), ev.key('7'))
  return reducePopup(pressed.state, ev.needsConsent(info)).state
}

// ---------------------------------------------------------------------------------------------
// Bullet 18: the plagiarism reducer.

describe('the plagiarism reducer', () => {
  it('t18: the progress line names the search and the provider', () => {
    const publik = { phase: 'searching', done: 3, total: 8, provider: 'publik' } as Searching
    expect(progressLine(publik)).toBe('Searching 3 of 8… (publik API)')
    const own = { phase: 'searching', done: 3, total: 8, provider: 'own_key' } as Searching
    expect(progressLine(own)).toBe('Searching 3 of 8… (your Brave Search API key)')
    const first = { phase: 'searching', done: 0, total: 5, provider: 'publik' } as Searching
    expect(progressLine(first)).toBe('Searching 0 of 5… (publik API)')
  })

  it('t18: idle, then searching 3 of 8, then the report', () => {
    let step = reduce(IDLE, ev.started('publik', 8))
    expect(step.state).toMatchObject({ phase: 'searching', done: 0, total: 8, provider: 'publik' })

    for (const done of [1, 2, 3]) step = reduce(step.state, ev.progress(done, 8))
    expect(step.state).toMatchObject({ phase: 'searching', done: 3, total: 8, provider: 'publik' })
    expect(progressLine(step.state as Searching)).toBe('Searching 3 of 8… (publik API)')
    // Progress is only shown: it asks for nothing.
    expect(step.effects).toEqual([])

    step = reduce(step.state, ev.report(THREE_OF_EIGHT))
    expect(step.state.phase).toBe('report')
    expect(step.state).toMatchObject({ phase: 'report', report: THREE_OF_EIGHT })
    expect(step.effects).toEqual([])
  })

  it('t18: Cancel after three keeps three results and sends no fourth', () => {
    let step = reduce(IDLE, ev.started('publik', 8))
    for (const done of [1, 2, 3]) step = reduce(step.state, ev.progress(done, 8))

    // Cancel asks the shell to stop; it starts no check and no search of its own.
    step = reduce(step.state, ev.cancel())
    expect(calls(step.effects)).toEqual(['plagiarism_cancel'])
    expect(step.effects[0]).toMatchObject({ args: { session_id: ID } })

    // The check comes back with what had finished, and that is what is shown.
    step = reduce(step.state, ev.report(THREE_OF_EIGHT))
    expect(step.effects).toEqual([])
    const shown = step.state as Extract<PlagiarismState, { phase: 'report' }>
    expect(shown.phase).toBe('report')
    expect(shown.report.searches).toBe(3)
    expect(shown.report.sentences.filter((s) => s.searched)).toHaveLength(3)
    expect(shown.report.sentences[0].label).toBe('found')
    // A late progress event does not bring the searching view back.
    expect(reduce(step.state, ev.progress(4, 8)).state.phase).toBe('report')
  })

  it('s: an error before any search is shown as the error it is', () => {
    const tooFew = {
      kind: 'TooFew',
      message: 'Select at least 40 words for a plagiarism check (this selection has 23).',
    }
    const step = reduce(reduce(IDLE, ev.started('publik', 0)).state, ev.failed(tooFew))
    expect(step.state).toMatchObject({ phase: 'error', error: tooFew })
    expect(step.effects).toEqual([])
  })
})

// ---------------------------------------------------------------------------------------------
// The popup: key 7, the search consent, the first-run card.

describe('the popup reducer', () => {
  it('s: key 7 in the check view runs the plagiarism check', () => {
    const step = reducePopup(initial(SESSION), ev.key('7'))
    expect(step.effects).toEqual([{ call: 'plagiarism_check', args: { session_id: ID } }])
  })

  it('s: key 7 types a digit while an instruction is being written', () => {
    const open = reducePopup(initial(SESSION), ev.key('6')).state
    const step = reducePopup(open, ev.key('7', true))
    expect(step.effects).toEqual([])
    expect(step.state).toEqual(open)
  })

  it.each([
    ['no publik credential: the disclosure', NO_CREDENTIAL],
    ['a publik credential: the cost line', WITH_CREDENTIAL],
  ])('t16: the first press shows the search consent (%s)', (_, info) => {
    const state = consentView(info)
    expect(state.view).toBe('search-consent')
    // The strings are shown as `search_consent_info` gave them.
    expect(JSON.stringify(state)).toContain(JSON.stringify(info).slice(1, -1))
    // Nothing is searched while the question is open.
    const pressed = reducePopup(initial(SESSION), ev.key('7'))
    const asked = reducePopup(pressed.state, ev.needsConsent(info))
    expect(calls(asked.effects)).not.toContain('plagiarism_check')
  })

  it('t13: Cancel on the search consent says what a check needs and sends nothing', () => {
    const step = reducePopup(consentView(NO_CREDENTIAL), ev.cancelPopup())
    expect(step.state.view).not.toBe('search-consent')
    expect(JSON.stringify(step.state)).toContain(NEEDS_PROVIDER)
    for (const call of ['plagiarism_check', 'search_choose', 'publik_connect']) {
      expect(calls(step.effects)).not.toContain(call)
    }
  })

  it('s: the consent buttons choose publik API or open Settings at the search key', () => {
    const publik = reducePopup(consentView(WITH_CREDENTIAL), ev.choose('publik'))
    expect(calls(publik.effects)).toEqual(['search_choose'])
    expect(JSON.stringify(publik.effects[0])).toContain('"publik"')

    const own = reducePopup(consentView(WITH_CREDENTIAL), ev.choose('own_key'))
    expect(calls(own.effects)).toEqual(['open_settings'])
    expect(own.effects[0]).toMatchObject({ tab: 'providers' })
    expect(calls(own.effects)).not.toContain('plagiarism_check')
  })

  // As module 11 changed it (docs/modules/11-publik-sign-in-and-usage.md, Scope 8): the first-run
  // card is gone, so the check runs at once after Continue; a 402 explains itself with its plan
  // offer, and no amount of money is shown.
  it('t16: at $0.00 after Continue the check runs at once, with no first-run card', () => {
    const chosen = reducePopup(consentView(NO_CREDENTIAL), ev.choose('publik'))
    const step = reducePopup(chosen.state, ev.connected(EMPTY_BALANCE))
    expect(step.state.view).toBe('plagiarism')
    expect(step.effects).toEqual([{ call: 'plagiarism_check', args: { session_id: ID } }])
    expect(JSON.stringify(step.state)).not.toContain('$')
  })
})
