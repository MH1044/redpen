// Unit tests of publik's plan offer after a 402 (docs/modules/11-publik-sign-in-and-usage.md,
// Scope 9) where the module's own tests leave it implicit: the offer itself, the plagiarism stop
// of a search 402 and Settings → Providers while a 402 stands. Tauri is faked: `invoke` answers
// from `answers`. Every address is invented.

import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const fake = vi.hoisted(() => {
  const answers: Record<string, (args: Record<string, unknown>) => unknown> = {}
  return { answers }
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
  listen: vi.fn(async () => () => undefined),
}))

import { invoke } from '@tauri-apps/api/core'
import type { PlagiarismReport } from '../ipc'
import Plagiarism, { type PlagiarismActions } from './Plagiarism'
import PlanOffer from './PlanOffer'
import Settings from './Settings'

const OFFER = {
  kind: 'NeedsCredit',
  message: 'Your publik plan is used up until it renews.',
  top_up_url: 'https://publikhq.com/account/add-credit?app=redpen',
  plan_embed_url: 'https://publikhq.com/embed/plan/invented',
  why: 'Searches cost money each time they run.',
  features: ['Plagiarism checks', 'Rewrites'],
}

function callsTo(command: string): Record<string, unknown>[] {
  return vi
    .mocked(invoke)
    .mock.calls.filter(([c]) => c === command)
    .map(([, a]) => (a ?? {}) as Record<string, unknown>)
}

function actions(more: Partial<PlagiarismActions> = {}): PlagiarismActions {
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
    ...more,
  }
}

function stopped(credit?: Record<string, unknown>): PlagiarismReport {
  return {
    sentences: [],
    summary: 'Found on the web: 0 of 1 checked sentence',
    not_checked: [],
    provider: 'publik',
    provider_line: 'Searched with publik API · 1 search',
    searches: 1,
    charge_micros: null,
    stopped_after: 1,
    stop: { message: OFFER.message, link: OFFER.top_up_url, action: null },
    claim_state: 'claimed',
    ...(credit ? { credit: credit as PlagiarismReport['credit'] } : {}),
  }
}

beforeEach(() => {
  for (const k of Object.keys(fake.answers)) delete fake.answers[k]
  vi.mocked(invoke).mockClear()
})

afterEach(() => {
  cleanup()
  delete window.__REDPEN_SETTINGS_TARGET__
})

describe('PlanOffer', () => {
  it('lists the features under their heading, and offers Try again only after the plan window', () => {
    const onTryAgain = vi.fn()
    const { rerender } = render(
      <PlanOffer offer={OFFER} onGetPlan={vi.fn()} onOwnKey={vi.fn()} onTryAgain={onTryAgain} />,
    )
    expect(screen.getByText('Why you may need credit')).toBeTruthy()
    expect(screen.getAllByRole('listitem').map((li) => li.textContent)).toEqual(OFFER.features)
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
    rerender(
      <PlanOffer
        offer={OFFER}
        onGetPlan={vi.fn()}
        onOwnKey={vi.fn()}
        onTryAgain={onTryAgain}
        closed
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onTryAgain).toHaveBeenCalledTimes(1)
  })

  it('leaves the reasons out when the features are empty', () => {
    render(<PlanOffer offer={{ ...OFFER, features: [] }} onGetPlan={vi.fn()} onOwnKey={vi.fn()} />)
    expect(screen.queryByText('Why you may need credit')).toBeNull()
    expect(screen.getByRole('button', { name: 'Get a plan' })).toBeTruthy()
  })
})

describe('the plagiarism stop of a search 402', () => {
  it('offers the plan, then Try again once the plan window has closed', async () => {
    const onGetPlan = vi.fn(() => Promise.resolve())
    const onOwnKey = vi.fn()
    const onTryAgain = vi.fn()
    render(
      <Plagiarism
        text="Some text."
        state={{ phase: 'report', report: stopped(OFFER) }}
        actions={actions({ onGetPlan, onOwnKey, onTryAgain })}
      />,
    )
    const stop = screen.getByRole('alert')
    expect(within(stop).getByText(OFFER.message)).toBeTruthy()
    // With a plan address, the one top-up link is not shown.
    expect(document.querySelector('a[href]')).toBeNull()
    fireEvent.click(within(stop).getByRole('button', { name: 'Use my own key' }))
    expect(onOwnKey).toHaveBeenCalledTimes(1)
    fireEvent.click(within(stop).getByRole('button', { name: 'Get a plan' }))
    expect(onGetPlan).toHaveBeenCalledTimes(1)
    fireEvent.click(await within(stop).findByRole('button', { name: 'Try again' }))
    expect(onTryAgain).toHaveBeenCalledTimes(1)
  })

  it('keeps the one top-up link without a plan address', () => {
    const onTopUp = vi.fn()
    const { plan_embed_url: _dropped, ...noPlan } = OFFER
    void _dropped
    render(
      <Plagiarism
        text="Some text."
        state={{ phase: 'report', report: stopped(noPlan) }}
        actions={actions({ onTopUp, onGetPlan: vi.fn(() => Promise.resolve()) })}
      />,
    )
    expect(screen.queryByRole('button', { name: 'Get a plan' })).toBeNull()
    const links = document.querySelectorAll('a[href]')
    expect(links).toHaveLength(1)
    fireEvent.click(links[0])
    expect(onTopUp).toHaveBeenCalledTimes(1)
  })
})

describe('Settings → Providers while a 402 stands', () => {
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
    privacy: { redaction: true, remember_answers_days: 7, sent_log: false, blocklist: [] },
    capture: { copy_timeout_ms: 400, paste_restore_delay_ms: 250 },
    plagiarism: { citation_style: 'apa7' },
    ui: { start_with_os: false, update_check: true, paused: false, welcomed: true },
  }
  const STATUS = {
    provider: 'publik',
    claim_state: 'claimed',
    needs_credit: true,
    disconnected: false,
    use_line: '0% of your plan left',
    updated_at_ms: 0,
  }

  it('shows the plan offer: Get a plan by its kind, Use my own key opens the own key section', async () => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'providers' }
    fake.answers.settings_get = () => SETTINGS
    fake.answers.provider_status = () => ({
      chat: 'publik',
      publik: STATUS,
      use_line: STATUS.use_line,
      credit: OFFER,
    })
    fake.answers.publik_refresh = () => STATUS
    fake.answers.usage_month = () => ({ calls: 3, by_feature: [] })
    fake.answers.set_providers = () => ({
      ...SETTINGS,
      providers: { ...SETTINGS.providers, chat: 'own_key' },
    })
    render(<Settings />)
    const section = await screen.findByRole('region', { name: 'publik API' })
    await within(section).findByText(OFFER.message)
    expect(section.textContent).not.toContain('$')
    fireEvent.click(within(section).getByRole('button', { name: 'Get a plan' }))
    await waitFor(() => expect(callsTo('open_account_link')).toEqual([{ kind: 'plan' }]))
    expect(JSON.stringify(vi.mocked(invoke).mock.calls)).not.toContain(OFFER.plan_embed_url)
    fireEvent.click(within(section).getByRole('button', { name: 'Use my own key' }))
    await screen.findByRole('region', { name: 'Your own key' })
  })
})
