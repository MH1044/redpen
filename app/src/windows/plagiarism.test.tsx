// Unit tests of the plagiarism views: the report's marks, sources and buttons, the stop card with
// its one link, the search consent's two forms, and the popup running a check from key 7 to the
// report. Tauri is faked: `invoke` answers from `answers`, and `listen` keeps its handlers so a
// test can send the shell's events.

import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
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
import type { PlagiarismReport } from '../ipc'
import { DISCLAIMER, type PlagiarismState } from '../state/plagiarism'
import Plagiarism, { type PlagiarismActions } from './Plagiarism'
import Popup from './Popup'
import SearchConsent from './SearchConsent'

const TEXT = 'Coral reefs grow slowly. Storms break branches. A third one.'

const SOURCE = {
  result_id: 'p1',
  url: 'https://www.example.org/reefs/coral',
  title: 'Coral reefs of the world',
  site: 'www.example.org',
  age: '2026-09-30',
  label: 'found' as const,
  strength_permille: 1000,
}

const REPORT: PlagiarismReport = {
  sentences: [
    {
      index: 0,
      start: 0,
      end: 24,
      state: { state: 'search', query: '"Coral reefs grow slowly"' },
      label: 'found',
      searched: true,
      failed: null,
      sources: [SOURCE],
    },
    {
      index: 1,
      start: 25,
      end: 47,
      state: { state: 'search', query: '"Storms break branches"' },
      label: 'similar',
      searched: true,
      failed: null,
      sources: [{ ...SOURCE, result_id: 'p2', label: 'similar', age: '3 days ago' }],
    },
    {
      index: 2,
      start: 48,
      end: 60,
      state: { state: 'too_short' },
      label: null,
      searched: false,
      failed: null,
      sources: [],
    },
  ],
  summary: 'Found on the web: 1 of 2 checked sentences · Similar text: 1',
  not_checked: ['1 sentence too short to check (fewer than 8 words)'],
  provider: 'publik',
  provider_line: 'Searched with publik API · 2 searches · $0.02 · $3.04 of publik balance',
  searches: 2,
  charge_micros: 20000,
  stopped_after: null,
  stop: null,
  citation_style: 'mla9',
}

function actions(): PlagiarismActions {
  return {
    onCancel: vi.fn(),
    onBack: vi.fn(),
    onSelect: vi.fn(),
    onOpen: vi.fn(),
    onCopyLink: vi.fn(),
    onCopyCitation: vi.fn(),
    onRetryFailed: vi.fn(),
    onTryAgain: vi.fn(),
    onReconnect: vi.fn(),
    onTopUp: vi.fn(),
  }
}

function shown(report: PlagiarismReport, selected?: number): PlagiarismState {
  return selected === undefined
    ? { phase: 'report', report }
    : { phase: 'report', report, selected }
}

beforeEach(() => {
  for (const k of Object.keys(fake.answers)) delete fake.answers[k]
  fake.handlers.clear()
  vi.mocked(invoke).mockClear()
})

afterEach(() => cleanup())

describe('the plagiarism view', () => {
  it('shows the progress line with Cancel while it searches', () => {
    const a = actions()
    const { rerender } = render(<Plagiarism text={TEXT} state={{ phase: 'idle' }} actions={a} />)
    expect(screen.getByRole('status').textContent).toBe('Searching…')
    rerender(
      <Plagiarism
        text={TEXT}
        state={{ phase: 'searching', done: 3, total: 8, provider: 'own_key' }}
        actions={a}
      />,
    )
    expect(screen.getByRole('status').textContent).toBe(
      'Searching 3 of 8… (your Brave Search API key)',
    )
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(a.onCancel).toHaveBeenCalledTimes(1)
  })

  it('marks the searched sentences and lists the chosen one with its buttons', () => {
    const a = actions()
    const { container } = render(<Plagiarism text={TEXT} state={shown(REPORT, 0)} actions={a} />)
    expect(screen.getByText(REPORT.summary)).toBeTruthy()
    expect(screen.getByText('1 sentence too short to check (fewer than 8 words)')).toBeTruthy()
    expect(screen.getByText(REPORT.provider_line)).toBeTruthy()
    expect(screen.getByText(DISCLAIMER)).toBeTruthy()

    const marked = container.querySelectorAll('.report-text .sentence')
    expect(Array.from(marked).map((m) => [m.textContent, m.className])).toEqual([
      ['Coral reefs grow slowly.', 'sentence found selected'],
      ['Storms break branches.', 'sentence similar'],
      ['A third one.', 'sentence'],
    ])
    expect(container.querySelector('.report-text')?.textContent).toBe(TEXT)

    // The chosen sentence's source: title, site, date, label.
    expect(screen.getByText('Coral reefs of the world')).toBeTruthy()
    expect(screen.getByText('www.example.org · 2026-09-30 · Found on the web')).toBeTruthy()
    // The remembered style is the menu's, and the buttons name the result, never an address.
    const menu = screen.getByLabelText('Citation style') as HTMLSelectElement
    expect(menu.value).toBe('mla9')
    fireEvent.click(screen.getByRole('button', { name: 'Open' }))
    fireEvent.click(screen.getByRole('button', { name: 'Copy link' }))
    fireEvent.click(screen.getByRole('button', { name: 'Copy citation' }))
    expect(a.onOpen).toHaveBeenCalledWith('p1')
    expect(a.onCopyLink).toHaveBeenCalledWith('p1')
    expect(a.onCopyCitation).toHaveBeenCalledWith('p1', 'mla9')
    fireEvent.change(menu, { target: { value: 'chicago18' } })
    fireEvent.click(screen.getByRole('button', { name: 'Copy citation' }))
    expect(a.onCopyCitation).toHaveBeenLastCalledWith('p1', 'chicago18')

    // Another marked sentence is chosen by a click or the keyboard.
    fireEvent.click(screen.getByText('Storms break branches.'))
    fireEvent.keyDown(screen.getByText('Storms break branches.'), { key: 'Enter' })
    expect(a.onSelect).toHaveBeenCalledTimes(2)
    expect(a.onSelect).toHaveBeenCalledWith(1)
    // The window never links to a result itself.
    expect(container.querySelector('a')).toBeNull()
  })

  it('a source without an ISO date shows none, and the disclaimer stays with no sources', () => {
    render(<Plagiarism text={TEXT} state={shown(REPORT, 1)} actions={actions()} />)
    expect(screen.getByText('www.example.org · Similar text')).toBeTruthy()
    cleanup()
    render(<Plagiarism text={TEXT} state={shown(REPORT)} actions={actions()} />)
    expect(screen.queryByRole('button', { name: 'Open' })).toBeNull()
    expect(screen.getByText(DISCLAIMER)).toBeTruthy()
  })

  it('a 402 stop shows its message and exactly one link', () => {
    const a = actions()
    const stopped: PlagiarismReport = {
      ...REPORT,
      summary:
        'Stopped after 2 of 8 searches · Found on the web: 1 of 2 checked sentences · Similar text: 1',
      stopped_after: 2,
      stop: {
        message: 'Your publik balance is $0.00. Or use your own search key in Settings.',
        link: 'https://publikhq.com/claim/fake-claim-token',
        action: null,
      },
      claim_state: 'anonymous',
    }
    const { container } = render(<Plagiarism text={TEXT} state={shown(stopped)} actions={a} />)
    expect(
      screen.getByText('Your publik balance is $0.00. Or use your own search key in Settings.'),
    ).toBeTruthy()
    const links = container.querySelectorAll('a')
    expect(links).toHaveLength(1)
    expect(links[0].textContent).toBe('Sign in with publik')
    // The shell opens it, as the top-up link; the window does not navigate.
    fireEvent.click(links[0])
    expect(a.onTopUp).toHaveBeenCalledTimes(1)
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Reconnect' })).toBeNull()
  })

  it('offers Reconnect, or Try again, as the stop says; and Try again for a failed sentence', () => {
    const a = actions()
    const gone: PlagiarismReport = {
      ...REPORT,
      stop: { message: 'publik API disconnected this computer.', link: null, action: 'reconnect' },
    }
    render(<Plagiarism text={TEXT} state={shown(gone)} actions={a} />)
    fireEvent.click(screen.getByRole('button', { name: 'Reconnect' }))
    expect(a.onReconnect).toHaveBeenCalledTimes(1)
    cleanup()

    const busy: PlagiarismReport = {
      ...REPORT,
      stop: {
        message: 'publik API is busy; try again in a moment',
        link: null,
        action: 'try_again',
      },
    }
    render(<Plagiarism text={TEXT} state={shown(busy)} actions={a} />)
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(a.onTryAgain).toHaveBeenCalledTimes(1)
    cleanup()

    const failed: PlagiarismReport = {
      ...REPORT,
      can_retry_failed: true,
      sentences: REPORT.sentences.map((s) =>
        s.index === 1
          ? {
              ...s,
              searched: false,
              label: null,
              sources: [],
              failed: 'The search provider failed for this sentence; nothing was charged.',
            }
          : s,
      ),
    }
    render(<Plagiarism text={TEXT} state={shown(failed)} actions={a} />)
    expect(
      screen.getByText(/The search provider failed for this sentence; nothing was charged\./),
    ).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(a.onRetryFailed).toHaveBeenCalledTimes(1)
  })

  it('an error before any search is its message, with Back', () => {
    const a = actions()
    const error = {
      kind: 'TooFew',
      message: 'Select at least 40 words for a plagiarism check (this selection has 23).',
    }
    render(<Plagiarism text={TEXT} state={{ phase: 'error', error }} actions={a} />)
    expect(screen.getByRole('alert').textContent).toBe(error.message)
    fireEvent.click(screen.getByRole('button', { name: 'Back' }))
    expect(a.onBack).toHaveBeenCalledTimes(1)
  })
})

describe('the search consent', () => {
  const TITLE = 'Choose how Redpen searches the web'
  const DATA_PATH =
    'A plagiarism check sends up to eight short phrases from the text you selected, each at most twelve words, to a web search, and nothing else. It runs only when you press Plagiarism check.'

  it('with no credential: the disclosure and Continue with publik API', () => {
    const onChoose = vi.fn()
    const onCancel = vi.fn()
    const info = { title: TITLE, data_path: DATA_PATH, disclosure: 'DISCLOSURE', cost_line: null }
    render(<SearchConsent info={info} onChoose={onChoose} onCancel={onCancel} />)
    expect(screen.getByRole('heading', { name: TITLE })).toBeTruthy()
    expect(screen.getByText(DATA_PATH)).toBeTruthy()
    expect(screen.getByText('DISCLOSURE')).toBeTruthy()
    expect(screen.getAllByRole('button').map((b) => b.textContent)).toEqual([
      'Continue with publik API',
      'Use my own search key',
      'Cancel',
    ])
    fireEvent.click(screen.getByRole('button', { name: 'Continue with publik API' }))
    fireEvent.click(screen.getByRole('button', { name: 'Use my own search key' }))
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(onChoose.mock.calls).toEqual([['publik'], ['own_key']])
    expect(onCancel).toHaveBeenCalledTimes(1)
  })

  it('with a credential: the cost line and Use publik API', () => {
    const cost = 'publik API charges one cent a search, at most $0.08 a check.'
    const info = { title: TITLE, data_path: DATA_PATH, disclosure: null, cost_line: cost }
    render(<SearchConsent info={info} onChoose={vi.fn()} onCancel={vi.fn()} />)
    expect(screen.getByText(cost)).toBeTruthy()
    expect(screen.getAllByRole('button').map((b) => b.textContent)).toEqual([
      'Use publik API',
      'Use my own search key',
      'Cancel',
    ])
  })

  it('offers nothing without its strings', () => {
    const { container } = render(
      <SearchConsent info={null} onChoose={vi.fn()} onCancel={vi.fn()} />,
    )
    expect(container.textContent).toBe('')
  })
})

describe('the popup', () => {
  const SESSION = { id: 's1', text: TEXT, findings: [], dialect: 'british', english: true }

  function callsTo(command: string): Record<string, unknown>[] {
    return vi
      .mocked(invoke)
      .mock.calls.filter(([c]) => c === command)
      .map(([, a]) => (a ?? {}) as Record<string, unknown>)
  }

  async function open() {
    fake.answers.session_get = () => SESSION
    fake.answers.provider_status = () => ({ chat: null, publik: null, balance_line: null })
    render(<Popup />)
    await waitFor(() => expect(fake.handlers.get('popup://open')?.length ?? 0).toBeGreaterThan(0))
    await act(async () => {
      for (const h of fake.handlers.get('popup://open') ?? []) {
        h({ payload: { session_id: 's1', can_undo: false } })
      }
    })
    await screen.findByRole('button', { name: /Plagiarism check/ })
  }

  it('the button has its tooltip, and nothing is searched until it is pressed', async () => {
    await open()
    const button = screen.getByRole('button', { name: /Plagiarism check/ })
    expect(button.getAttribute('title')).toBe('Up to 8 searches · up to $0.08 with publik API')
    expect(callsTo('plagiarism_check')).toEqual([])
  })

  it('key 7 runs the check, shows its progress, then the report; a result opens by its id', async () => {
    let finish: (report: PlagiarismReport) => void = () => undefined
    fake.answers.plagiarism_check = () =>
      new Promise<PlagiarismReport>((resolve) => {
        finish = resolve
      })
    await open()
    fireEvent.keyDown(window, { key: '7' })
    await waitFor(() => expect(callsTo('plagiarism_check')).toEqual([{ session_id: 's1' }]))
    expect(screen.getByRole('status').textContent).toBe('Searching…')
    await act(async () => {
      for (const done of [0, 1, 2, 3]) {
        for (const h of fake.handlers.get('plagiarism_progress') ?? []) {
          h({ payload: { session_id: 's1', done, total: 8, provider: 'publik' } })
        }
      }
    })
    expect(screen.getByRole('status').textContent).toBe('Searching 3 of 8… (publik API)')
    // Another session's progress is not this one's.
    await act(async () => {
      for (const h of fake.handlers.get('plagiarism_progress') ?? []) {
        h({ payload: { session_id: 's9', done: 7, total: 8, provider: 'publik' } })
      }
    })
    expect(screen.getByRole('status').textContent).toBe('Searching 3 of 8… (publik API)')

    await act(async () => finish(REPORT))
    expect(await screen.findByText(REPORT.summary)).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Open' }))
    await waitFor(() =>
      expect(callsTo('open_result')).toEqual([{ session_id: 's1', result_id: 'p1' }]),
    )
    fireEvent.click(screen.getByRole('button', { name: 'Copy citation' }))
    await waitFor(() =>
      expect(callsTo('copy_citation')).toEqual([
        { session_id: 's1', result_id: 'p1', style: 'mla9' },
      ]),
    )
    expect(await screen.findByText('Copied.')).toBeTruthy()
  })

  it('Cancel while searching asks the shell to stop and keeps waiting for what finished', async () => {
    fake.answers.plagiarism_check = () => new Promise(() => undefined)
    await open()
    fireEvent.click(screen.getByRole('button', { name: /Plagiarism check/ }))
    await waitFor(() => expect(callsTo('plagiarism_check')).toHaveLength(1))
    await act(async () => {
      for (const h of fake.handlers.get('plagiarism_progress') ?? []) {
        h({ payload: { session_id: 's1', done: 3, total: 8, provider: 'publik' } })
      }
    })
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(callsTo('plagiarism_cancel')).toEqual([{ session_id: 's1' }]))
    expect(callsTo('plagiarism_check')).toHaveLength(1)
  })

  it('the first press with no web search shows the consent; Cancel says what a check needs', async () => {
    const consent = {
      title: 'Choose how Redpen searches the web',
      data_path: 'A plagiarism check sends up to eight short phrases…',
      disclosure: 'DISCLOSURE',
      cost_line: null,
    }
    fake.answers.plagiarism_check = () =>
      Promise.reject({ kind: 'NeedsSearchConsent', message: consent.title, consent })
    await open()
    fireEvent.click(screen.getByRole('button', { name: /Plagiarism check/ }))
    expect(await screen.findByRole('heading', { name: consent.title })).toBeTruthy()
    expect(screen.getByText('DISCLOSURE')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(
      await screen.findByText(
        'Plagiarism checks need publik API or a Brave Search API key (Settings → Providers).',
      ),
    ).toBeTruthy()
    for (const command of ['search_choose', 'publik_connect']) {
      expect(callsTo(command)).toEqual([])
    }
    expect(callsTo('plagiarism_check')).toHaveLength(1)
    // The way out is Settings → Providers → Web search.
    fireEvent.click(screen.getByRole('button', { name: 'Open Settings' }))
    await waitFor(() =>
      expect(callsTo('open_settings')).toEqual([{ tab: 'providers', section: 'search' }]),
    )
  })

  it('Continue at $0.00 shows the first-run card with the own search key, and Try again checks', async () => {
    const consent = { title: 'T', data_path: 'D', disclosure: 'DISCLOSURE', cost_line: null }
    let answered = 0
    fake.answers.plagiarism_check = () => {
      answered += 1
      return answered === 1
        ? Promise.reject({ kind: 'NeedsSearchConsent', message: 'T', consent })
        : Promise.resolve(REPORT)
    }
    fake.answers.search_choose = () => ({
      run_pending: false,
      balance_line: '$0.00 · link this computer for $0.05 of free use',
      cost_sentence: 'A rewrite costs about a fifth of a cent.',
      claim_url: 'https://publikhq.com/claim/fake-claim-token',
      claim_state: 'anonymous',
      status: { balance_micros: 0, claim_state: 'anonymous' },
    })
    await open()
    fireEvent.click(screen.getByRole('button', { name: /Plagiarism check/ }))
    fireEvent.click(await screen.findByRole('button', { name: 'Continue with publik API' }))
    expect(await screen.findByText('$0.00 · link this computer for $0.05 of free use')).toBeTruthy()
    expect(callsTo('search_choose')).toEqual([{ choice: 'publik' }])
    // The check is not sent, and a local model is not offered: it cannot search.
    expect(callsTo('plagiarism_check')).toHaveLength(1)
    expect(screen.getByRole('button', { name: 'Use my own search key' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Use a local model' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText(REPORT.summary)).toBeTruthy()
    expect(callsTo('plagiarism_check')).toHaveLength(2)
  })
})
