// Module 11 interface tests (docs/modules/11-publik-sign-in-and-usage.md, Acceptance tests,
// bullets 15 to 18): the gate's screens and buttons, the 402 view with Get a plan and Use my own
// key, Settings → Privacy's "Count my use for publik", and no amount of money from publik in any
// window. Each test names its bullet; `Scope N` marks a Scope bullet the numbered list leaves
// implicit.
//
// Expected strings are the spec's, character for character (the screens' table of Scope 2, the
// 402 view of Scope 9, the Settings text of Scope 7, the footer and tooltip of Scope 10). The
// windows are driven only through the commands and events the spec names (`gate_view`,
// `gate_sign_in`, `gate_retry`, `quit_app`, `gate://view`, `open_account_link` kind `plan`,
// `usage_counting_get`, `usage_counting_set`) and the JSON shapes of its Interfaces. Tauri is
// faked: `invoke` answers from `answers`, and `listen` keeps its handlers so a test can send the
// shell's events.

import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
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

// The shell names this window `gate` (Scope 1); the app root shows the screen its label names.
vi.mock('../window-label', () => ({ windowLabel: async () => 'gate' }))

import { invoke } from '@tauri-apps/api/core'
import App from '../App'
import type { PlagiarismReport } from '../ipc'
import type { PlagiarismState } from '../state/plagiarism'
import Gate from './Gate'
import Plagiarism, { type PlagiarismActions } from './Plagiarism'
import Popup from './Popup'
import Settings from './Settings'

// ---------------------------------------------------------------------------------------------
// The spec's strings.

/** Every screen's title (Scope 2). */
const TITLE = 'Sign in with publik'
const QUIT = 'Quit Redpen'

/** The screens' bodies and buttons, in the table's order (Scope 2). */
const SCREENS = {
  checking: { body: 'Connecting to publik…', buttons: [QUIT] },
  sign_in: {
    body: 'Redpen opens once you sign in with publik. The grammar check stays free and runs on this computer.',
    buttons: ['Sign in with publik', QUIT],
  },
  signing_in: { body: 'Finish signing in in the publik window.', buttons: [QUIT] },
  unreachable: {
    body: 'publik is not reachable. Check your connection.',
    buttons: ['Retry', QUIT],
  },
} as const

/** A `failed` screen's body is the error's own message (module 03's mapping). */
const FAILED_MESSAGE = 'publik API disconnected this computer.'
const ADDRESS_REFUSED = "publik sent a sign-in address Redpen can't open. Try again later."

/** The 402 view's headings (Scope 9). */
const WHY_HEADING = 'Why you may need credit'
const FEATURES_HEADING = 'Credit powers these features:'

/** Settings → Privacy (Scope 7). */
const USAGE_LABEL = 'Count my use for publik'
const USAGE_TEXT =
  'When Redpen starts, and every 30 minutes while it runs, it tells publik that it is running: the app, its version, Windows or Linux, and a random number for this computer. Never your text. This switch is shared by every publik app on this computer.'
const USAGE_ENV_NOTE = 'Turned off by DO_NOT_TRACK or PUBLIK_TELEMETRY in your environment.'

/** The plagiarism button's tooltip and footer (Scope 10). */
const TOOLTIP = 'Up to 8 searches with publik API'
const FOOTER = 'Searched with publik API · 2 searches · 82% of your plan left'

// ---------------------------------------------------------------------------------------------
// Fake answers, every value invented (tests/cases/11-publik-sign-in-and-usage/REFERENCE.md).

const SESSION = {
  id: 's1',
  text: 'I saw teh cat.',
  findings: [],
  dialect: 'british',
  english: true,
}

/** The status object: it still carries the balance, which no window may show. */
const PUBLIK_STATUS = {
  provider: 'publik',
  claim_state: 'claimed',
  balance_micros: 14584000,
  last_charge_micros: 2100,
  last_request_id: null,
  starter_remaining_micros: 0,
  week_used_micros: 1416000,
  week_budget_micros: 8000000,
  week_resets_at: '2026-12-31T00:00:00Z',
  needs_credit: false,
  disconnected: false,
  updated_at_ms: 1790000000000,
}

const USE_LINE = '82% of your plan left · 40% prepaid left'

const PUBLIK_PROVIDER_STATUS = { chat: 'publik', publik: PUBLIK_STATUS, use_line: USE_LINE }

/** A rewrite on publik API that cost $0.0021. */
const OUTCOME = {
  result_id: 'r1',
  text: 'I saw the cat.',
  diff: [{ delete: 'teh' }, { insert: 'the' }],
  warnings: [],
  accept_default: true,
  unchanged: false,
  provider: 'publik',
  provider_line: 'publik-balanced',
  charge_micros: 2100,
  use_line: USE_LINE,
}

/** chat-402-plan.fake.json as the popup receives it: `{kind, message}` and the 402's fields. */
const PLAN_402 = {
  kind: 'NeedsCredit',
  message: 'Your publik plan is used up until it renews.',
  top_up_url: 'https://publikhq.com/account/add-credit?app=redpen',
  plan_embed_url: 'https://publikhq.com/embed/plan/fake-plan-ticket',
  embed_url: 'https://publikhq.com/embed/sign-in/fake-402-ticket',
  why: 'Rewrites and plagiarism checks use AI models and web searches, which cost money each time they run.',
  features: [
    'Rewrites: Fix grammar, Clearer, Shorter, More formal, Friendlier and Custom',
    'Plagiarism checks',
  ],
  claim_state: 'claimed',
}

/** Module 03's 402, with neither plan address. */
const ONE_LINK_402 = {
  kind: 'NeedsCredit',
  message: 'Your publik balance is used up. Add a plan or pack to keep going.',
  top_up_url: 'https://publikhq.com/account/add-credit?app=redpen',
  claim_state: 'claimed',
}

/** The consent view's strings, as `consent_info` and `NeedsConsent` carry them. */
const CONSENT = {
  title: 'Choose how Redpen uses AI',
  data_path:
    "Checking is done on this computer and needs no AI. Only the text you select and the action you choose go through publik's servers, and only when you press a rewrite button.",
  disclosure:
    "Requests go through publik's servers to a shared AI model account. publik does not train on them and keeps no request bodies beyond a 24-hour fingerprint that stops a request being charged twice. The AI provider's own abuse monitoring applies.",
  disclosure_version: 1,
}

/** What Continue with publik API answers after the gate: no balance line, the use line. */
const CONNECTED = {
  status: PUBLIK_STATUS,
  run_pending: true,
  use_line: USE_LINE,
  cost_sentence:
    "A typical rewrite costs less than one cent, paid from this computer's publik balance.",
  claim_url: 'https://publikhq.com/claim/fake-claim-token',
  claim_state: 'claimed',
}

/** `settings.json` on Windows (docs/ARCHITECTURE.md §4). */
const SETTINGS = {
  version: 1,
  hotkeys: { check: 'Ctrl+Alt+R' },
  check: { dialect: 'british', disabled_categories: [] },
  providers: {
    chat: 'publik',
    rewrite_quality: 'standard',
    search: null,
    own_key: { base_url: '', chat_model: '' },
    local: { chat_base_url: 'http://localhost:11434/v1', chat_model: null },
  },
  privacy: {
    redaction: true,
    remember_answers_days: 7,
    sent_log: false,
    blocklist: ['keepass.exe'],
  },
  capture: { copy_timeout_ms: 400, paste_restore_delay_ms: 250 },
  plagiarism: { citation_style: 'apa7' },
  ui: { start_with_os: false, update_check: true, paused: false, welcomed: true },
  platform: 'windows',
}

// ---------------------------------------------------------------------------------------------
// Helpers.

function callsTo(command: string): Record<string, unknown>[] {
  return vi
    .mocked(invoke)
    .mock.calls.filter(([c]) => c === command)
    .map(([, a]) => (a ?? {}) as Record<string, unknown>)
}

function squeeze(text: string | null | undefined): string {
  return (text ?? '').replace(/\s+/g, ' ').trim()
}

function buttonLabels(container: HTMLElement = document.body): string[] {
  return within(container)
    .queryAllByRole('button')
    .map((b) => squeeze(b.textContent))
}

/** A button, or a link, with this name. */
function control(name: string | RegExp): HTMLElement | null {
  return screen.queryByRole('button', { name }) ?? screen.queryByRole('link', { name })
}

async function findControl(name: string | RegExp): Promise<HTMLElement> {
  let found: HTMLElement | null = null
  await waitFor(() => {
    found = control(name)
    expect(found, `a button or link named ${String(name)}`).not.toBeNull()
  })
  return found as unknown as HTMLElement
}

/** Sends one of the shell's events to every listener of `name`. */
async function emit(name: string, payload: unknown) {
  await waitFor(() => expect(fake.handlers.get(name)?.length ?? 0).toBeGreaterThan(0))
  await act(async () => {
    for (const h of fake.handlers.get(name) ?? []) h({ payload })
  })
}

/** The popup with SESSION open. */
async function openPopup() {
  render(<Popup />)
  await emit('popup://open', { session_id: 's1' })
}

/** The switch of Settings → Privacy, whether it is a switch or a checkbox. */
function usageSwitch(): HTMLElement | null {
  const name = new RegExp(USAGE_LABEL)
  return screen.queryByRole('switch', { name }) ?? screen.queryByRole('checkbox', { name })
}

async function findUsageSwitch(): Promise<HTMLElement> {
  let found: HTMLElement | null = null
  await waitFor(() => {
    found = usageSwitch()
    expect(found, `the switch "${USAGE_LABEL}"`).not.toBeNull()
  })
  return found as unknown as HTMLElement
}

beforeEach(() => {
  for (const k of Object.keys(fake.answers)) delete fake.answers[k]
  fake.handlers.clear()
  vi.mocked(invoke).mockClear()
  fake.answers.session_get = () => SESSION
  fake.answers.provider_status = () => PUBLIK_PROVIDER_STATUS
  fake.answers.sent_log_list = () => []
  fake.answers.usage_month = () => ({ total_micros: 410000, calls: 312, by_feature: [] })
  fake.answers.publik_refresh = () => PUBLIK_STATUS
  fake.answers.local_models = () => []
  fake.answers.usage_counting_get = () => ({ switch: 'on', shown: true })
})

afterEach(() => {
  cleanup()
  delete window.__REDPEN_SETTINGS_TARGET__
})

// ---------------------------------------------------------------------------------------------
// Bullet 15: the gate's screens.

describe('the gate (bullet 15)', () => {
  for (const [screenName, expected] of Object.entries(SCREENS)) {
    it(`shows the ${screenName} screen with its exact title, body and buttons`, async () => {
      fake.answers.gate_view = () => ({ screen: screenName })
      render(<Gate />)
      await screen.findByText(expected.body)
      expect(screen.getByRole('heading', { name: TITLE })).toBeTruthy()
      expect(buttonLabels()).toEqual(expected.buttons)
    })
  }

  it('shows the failed screen with the error’s own message, Retry and Quit Redpen', async () => {
    fake.answers.gate_view = () => ({ screen: 'failed', message: FAILED_MESSAGE })
    render(<Gate />)
    await screen.findByText(FAILED_MESSAGE)
    expect(screen.getByRole('heading', { name: TITLE })).toBeTruthy()
    expect(buttonLabels()).toEqual(['Retry', QUIT])
  })

  it('shows the refused sign-in address as a failed screen', async () => {
    fake.answers.gate_view = () => ({ screen: 'failed', message: ADDRESS_REFUSED })
    render(<Gate />)
    await screen.findByText(ADDRESS_REFUSED)
    expect(buttonLabels()).toEqual(['Retry', QUIT])
  })

  it('Retry calls gate_retry, and nothing else is sent by itself', async () => {
    fake.answers.gate_view = () => ({ screen: 'unreachable' })
    render(<Gate />)
    fireEvent.click(await screen.findByRole('button', { name: 'Retry' }))
    await waitFor(() => expect(callsTo('gate_retry')).toHaveLength(1))
    expect(callsTo('gate_sign_in')).toEqual([])
    expect(callsTo('quit_app')).toEqual([])
  })

  it('Sign in with publik calls gate_sign_in; the window opens no address itself', async () => {
    fake.answers.gate_view = () => ({ screen: 'sign_in' })
    const open = vi.spyOn(window, 'open').mockImplementation(() => null)
    render(<Gate />)
    fireEvent.click(await screen.findByRole('button', { name: 'Sign in with publik' }))
    await waitFor(() => expect(callsTo('gate_sign_in')).toHaveLength(1))
    // The interface names no address: the shell opens the sign-in window.
    expect(callsTo('gate_sign_in')[0]).toEqual({})
    expect(open).not.toHaveBeenCalled()
    open.mockRestore()
  })

  it('Quit Redpen calls quit_app on every screen', async () => {
    fake.answers.gate_view = () => ({ screen: 'checking' })
    render(<Gate />)
    fireEvent.click(await screen.findByRole('button', { name: QUIT }))
    await waitFor(() => expect(callsTo('quit_app')).toHaveLength(1))
  })

  it('follows gate://view: each change of screen is shown', async () => {
    fake.answers.gate_view = () => ({ screen: 'checking' })
    render(<Gate />)
    await screen.findByText(SCREENS.checking.body)
    await emit('gate://view', { screen: 'unreachable' })
    await screen.findByText(SCREENS.unreachable.body)
    expect(buttonLabels()).toEqual(SCREENS.unreachable.buttons)
    await emit('gate://view', { screen: 'signing_in' })
    await screen.findByText(SCREENS.signing_in.body)
    expect(buttonLabels()).toEqual(SCREENS.signing_in.buttons)
  })

  it('is the screen of the window labelled gate (Scope 1)', async () => {
    fake.answers.gate_view = () => ({ screen: 'sign_in' })
    render(<App />)
    await screen.findByText(SCREENS.sign_in.body)
    expect(screen.getByRole('heading', { name: TITLE })).toBeTruthy()
  })
})

// ---------------------------------------------------------------------------------------------
// Bullet 16: the 402 view.

describe('the 402 view (bullet 16)', () => {
  it('shows the why and the features under their headings, Get a plan and Use my own key', async () => {
    fake.answers.rewrite = () => Promise.reject(PLAN_402)
    await openPopup()
    fireEvent.click(await screen.findByRole('button', { name: /Clearer/ }))
    await screen.findByText(PLAN_402.message)

    const why = screen.getByText(WHY_HEADING)
    const whyText = screen.getByText(PLAN_402.why)
    const featuresHeading = screen.getByText(FEATURES_HEADING)
    expect(
      why.compareDocumentPosition(whyText) & Node.DOCUMENT_POSITION_FOLLOWING,
      'the why comes under its heading',
    ).toBeTruthy()
    expect(
      whyText.compareDocumentPosition(featuresHeading) & Node.DOCUMENT_POSITION_FOLLOWING,
      'the features heading comes after the why',
    ).toBeTruthy()
    for (const feature of PLAN_402.features) {
      const item = screen.getByText(feature)
      expect(item.closest('li'), `${feature} is an item of a list`).not.toBeNull()
      expect(
        featuresHeading.compareDocumentPosition(item) & Node.DOCUMENT_POSITION_FOLLOWING,
        `${feature} comes under its heading`,
      ).toBeTruthy()
    }

    // Get a plan opens the plan address by its kind, in the sign-in window; never a URL.
    fireEvent.click(await findControl('Get a plan'))
    await waitFor(() => expect(callsTo('open_account_link')).toEqual([{ kind: 'plan' }]))

    // Use my own key: Settings → Providers, the own key section.
    fireEvent.click(await findControl('Use my own key'))
    await waitFor(() =>
      expect(callsTo('open_settings')).toEqual([{ tab: 'providers', section: 'own_key' }]),
    )
  })

  it('with a plan address shows no top-up link', async () => {
    fake.answers.rewrite = () => Promise.reject(PLAN_402)
    await openPopup()
    fireEvent.click(await screen.findByRole('button', { name: /Clearer/ }))
    await screen.findByText(PLAN_402.message)
    await findControl('Get a plan')
    expect(document.querySelector(`a[href="${PLAN_402.top_up_url}"]`)).toBeNull()
    expect(callsTo('open_account_link')).toEqual([])
  })

  it('offers Get a plan with only the sign-in address (embed_url)', async () => {
    const { plan_embed_url: _dropped, ...embedOnly } = PLAN_402
    void _dropped
    fake.answers.rewrite = () => Promise.reject(embedOnly)
    await openPopup()
    fireEvent.click(await screen.findByRole('button', { name: /Shorter/ }))
    fireEvent.click(await findControl('Get a plan'))
    await waitFor(() => expect(callsTo('open_account_link')).toEqual([{ kind: 'plan' }]))
  })

  it('shows the why only together with the features', async () => {
    const { features: _dropped, ...whyOnly } = PLAN_402
    void _dropped
    fake.answers.rewrite = () => Promise.reject(whyOnly)
    await openPopup()
    fireEvent.click(await screen.findByRole('button', { name: /Clearer/ }))
    await screen.findByText(PLAN_402.message)
    expect(screen.queryByText(WHY_HEADING)).toBeNull()
    expect(screen.queryByText(FEATURES_HEADING)).toBeNull()
    await findControl('Get a plan')
  })

  it('without a plan address keeps the single top-up link, as before', async () => {
    fake.answers.rewrite = () => Promise.reject(ONE_LINK_402)
    await openPopup()
    fireEvent.click(await screen.findByRole('button', { name: /Clearer/ }))
    await screen.findByText(ONE_LINK_402.message)
    expect(control('Get a plan')).toBeNull()
    const link = document.querySelector(`a[href="${ONE_LINK_402.top_up_url}"]`)
    expect(link, 'the one link, to the top-up address').not.toBeNull()
    // Exactly one link (docs/PUBLIK-CONTRACT.md §8).
    expect(document.querySelectorAll('a[href^="http"]')).toHaveLength(1)
    fireEvent.click(link as Element)
    await waitFor(() => expect(callsTo('open_account_link')).toEqual([{ kind: 'top_up' }]))
  })
})

// ---------------------------------------------------------------------------------------------
// Bullet 17: Settings → Privacy, Count my use for publik.

describe('Settings → Privacy, Count my use for publik (bullet 17)', () => {
  beforeEach(() => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'privacy' }
    fake.answers.settings_get = () => SETTINGS
  })

  it('shows the switch, on by default, with its text; turning it off writes usage false', async () => {
    fake.answers.usage_counting_set = () => undefined
    render(<Settings />)
    const sw = await findUsageSwitch()
    expect(sw).toBeChecked()
    expect(sw).toBeEnabled()
    expect(squeeze(document.body.textContent)).toContain(USAGE_TEXT)
    expect(screen.queryByText(USAGE_ENV_NOTE)).toBeNull()
    fireEvent.click(sw)
    await waitFor(() => expect(callsTo('usage_counting_set')).toEqual([{ on: false }]))
  })

  it('shows off when turned off in Settings, and turning it on writes usage true', async () => {
    fake.answers.usage_counting_get = () => ({ switch: 'off_by_setting', shown: true })
    fake.answers.usage_counting_set = () => undefined
    render(<Settings />)
    const sw = await findUsageSwitch()
    await waitFor(() => expect(sw).not.toBeChecked())
    expect(sw).toBeEnabled()
    fireEvent.click(sw)
    await waitFor(() => expect(callsTo('usage_counting_set')).toEqual([{ on: true }]))
  })

  it('is off and disabled, with the environment note, when off_by_environment', async () => {
    fake.answers.usage_counting_get = () => ({ switch: 'off_by_environment', shown: true })
    render(<Settings />)
    const sw = await findUsageSwitch()
    await waitFor(() => expect(sw).toBeDisabled())
    expect(sw).not.toBeChecked()
    expect(squeeze(document.body.textContent)).toContain(USAGE_ENV_NOTE)
    fireEvent.click(sw)
    expect(callsTo('usage_counting_set')).toEqual([])
  })

  it('is hidden when not shown (a build without an app token)', async () => {
    fake.answers.usage_counting_get = () => ({ switch: 'on', shown: false })
    render(<Settings />)
    await screen.findByRole('button', { name: 'Remove keepass.exe' })
    await waitFor(() => expect(callsTo('usage_counting_get').length).toBeGreaterThan(0))
    expect(usageSwitch()).toBeNull()
    expect(document.body.textContent).not.toContain(USAGE_LABEL)
    expect(squeeze(document.body.textContent)).not.toContain(USAGE_TEXT)
  })

  it('says so when the choice cannot be saved, and keeps showing the switch as it was', async () => {
    // The message the shell answers when consent.json cannot be written (the spec's Design notes).
    const notSaved = 'Redpen could not save this choice. Try again.'
    fake.answers.usage_counting_set = () => Promise.reject({ kind: 'Invalid', message: notSaved })
    render(<Settings />)
    const sw = await findUsageSwitch()
    fireEvent.click(sw)
    expect(await screen.findByText(notSaved)).toHaveAttribute('role', 'alert')
    expect(callsTo('usage_counting_set')).toEqual([{ on: false }])
    expect(sw).toBeChecked()
  })

  it('is disabled while settings are read-only', async () => {
    fake.answers.settings_get = () => ({ ...SETTINGS, read_only: true })
    render(<Settings />)
    await screen.findByText('Settings were written by a newer Redpen.')
    const sw = await findUsageSwitch()
    await waitFor(() => expect(sw).toBeDisabled())
  })
})

// ---------------------------------------------------------------------------------------------
// Bullet 18: no amount of money from publik in any window.

const REPORT: PlagiarismReport = {
  sentences: [],
  summary: 'Found on the web: 0 of 2 checked sentences',
  not_checked: [],
  provider: 'publik',
  provider_line: FOOTER,
  searches: 2,
  charge_micros: 20000,
  stopped_after: null,
  stop: null,
  claim_state: 'claimed',
}

function plagiarismActions(): PlagiarismActions {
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

describe('no dollar amount from publik (bullet 18)', () => {
  it('the plagiarism footer names the searches and the use line, and no dollar amount', () => {
    const state: PlagiarismState = { phase: 'report', report: REPORT }
    const { container } = render(
      <Plagiarism text={SESSION.text} state={state} actions={plagiarismActions()} />,
    )
    expect(screen.getByText(FOOTER)).toBeTruthy()
    expect(container.textContent).not.toContain('$')
  })

  it('the Plagiarism check tooltip carries no dollar amount', async () => {
    await openPopup()
    const button = await screen.findByRole('button', { name: /Plagiarism check/ })
    expect(button.getAttribute('title')).toBe(TOOLTIP)
  })

  it('the consent view keeps Continue with publik API first, and shows no first-run card and no amount', async () => {
    let calls = 0
    fake.answers.rewrite = () => {
      calls += 1
      return calls === 1
        ? Promise.reject({
            kind: 'NeedsConsent',
            message: 'Choose how Redpen uses AI.',
            consent: CONSENT,
          })
        : OUTCOME
    }
    fake.answers.publik_connect = () => CONNECTED
    await openPopup()
    fireEvent.click(await screen.findByRole('button', { name: /Clearer/ }))

    const consent = await screen.findByRole('region', { name: CONSENT.title })
    const first = within(consent).getAllByRole('button')[0]
    expect(squeeze(first.textContent)).toBe('Continue with publik API')
    expect(first.className).toContain('primary')
    expect(consent.textContent).not.toContain('$')

    fireEvent.click(first)
    // The pending action runs at once: no first-run card in between.
    await waitFor(() => expect(callsTo('rewrite')).toHaveLength(2))
    await screen.findByRole('button', { name: 'Accept' })
    expect(callsTo('publik_connect')).toHaveLength(1)
    expect(screen.queryByRole('button', { name: 'Sign in with publik' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Add a plan or pack' })).toBeNull()
    expect(document.body.textContent).not.toContain('Your checks keep working')
    expect(document.body.textContent).not.toContain('$')
  })

  it('a result from publik API shows no cost and no balance (Scope 10)', async () => {
    fake.answers.rewrite = () => OUTCOME
    await openPopup()
    fireEvent.click(await screen.findByRole('button', { name: /Clearer/ }))
    await screen.findByRole('button', { name: 'Accept' })
    expect(screen.getByText(/publik-balanced/)).toBeTruthy()
    expect(document.body.textContent).not.toContain('$')
  })

  it('Settings → Providers shows the use line, no amount, and Sign out of publik (Scope 10 and 11)', async () => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'providers' }
    fake.answers.settings_get = () => SETTINGS
    fake.answers.publik_disconnect = () => undefined
    render(<Settings />)
    const section = await screen.findByRole('region', { name: 'publik API' })
    await waitFor(() => expect(squeeze(section.textContent)).toContain(USE_LINE))
    expect(section.textContent).not.toContain('$')
    expect(within(section).queryByRole('button', { name: 'Disconnect' })).toBeNull()
    fireEvent.click(within(section).getByRole('button', { name: 'Sign out of publik' }))
    await waitFor(() => expect(callsTo('publik_disconnect')).toHaveLength(1))
  })
})
