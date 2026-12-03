// Unit tests of Settings → General and Settings → About as the packaging module leaves them
// (docs/modules/10-packaging-and-release.md): the two switches "Start Redpen when I sign in" and
// "Check for updates", each saved through `settings_update`, a refusal shown and the switch left
// as it was; and the About screen's version, licence and third-party list from `about_info`.
// Tauri is faked: `invoke` answers from `answers` and records every call.

import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const fake = vi.hoisted(() => {
  const answers: Record<string, (args: Record<string, unknown>) => unknown> = {}
  const calls: { command: string; args: Record<string, unknown> }[] = []
  return { answers, calls }
})

vi.mock('@tauri-apps/api/core', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@tauri-apps/api/core')>()),
  isTauri: () => true,
  invoke: vi.fn(async (command: string, args?: Record<string, unknown>) => {
    fake.calls.push({ command, args: args ?? {} })
    const answer = fake.answers[command]
    return answer ? answer(args ?? {}) : undefined
  }),
}))

vi.mock('@tauri-apps/api/event', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@tauri-apps/api/event')>()),
  listen: vi.fn(async () => () => undefined),
}))

import Settings from './Settings'

/** `settings.json` with its defaults (docs/ARCHITECTURE.md §4). */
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
  privacy: { redaction: true, remember_answers_days: 7, sent_log: false, blocklist: [] },
  capture: { copy_timeout_ms: 400, paste_restore_delay_ms: 250 },
  plagiarism: { citation_style: 'apa7' },
  ui: { start_with_os: false, update_check: true, paused: false, welcomed: true },
}

const REFUSED = 'Redpen could not change whether it starts when you sign in. Try again.'

function updates() {
  return fake.calls.filter((c) => c.command === 'settings_update').map((c) => c.args.patch)
}

beforeEach(() => {
  for (const k of Object.keys(fake.answers)) delete fake.answers[k]
  fake.calls.length = 0
  fake.answers.provider_status = () => ({ chat: null, publik: null, balance_line: null })
  fake.answers.settings_get = () => ({ ...SETTINGS, platform: 'windows' })
})

afterEach(() => {
  cleanup()
  delete window.__REDPEN_SETTINGS_TARGET__
})

describe('Settings → General: starting and updates', () => {
  it('shows both switches as the settings have them', async () => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'general' }
    render(<Settings />)
    const start = await screen.findByLabelText('Start Redpen when I sign in')
    const check = screen.getByLabelText('Check for updates')
    expect((start as HTMLInputElement).checked).toBe(false)
    expect((check as HTMLInputElement).checked).toBe(true)
  })

  it('saves "Start Redpen when I sign in" through settings_update', async () => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'general' }
    fake.answers.settings_update = () => ({
      ...SETTINGS,
      ui: { ...SETTINGS.ui, start_with_os: true },
    })
    render(<Settings />)
    const start = await screen.findByLabelText('Start Redpen when I sign in')
    fireEvent.click(start)
    await waitFor(() => expect(updates()).toEqual([{ ui: { start_with_os: true } }]))
    await waitFor(() => expect((start as HTMLInputElement).checked).toBe(true))
  })

  it('saves "Check for updates" through settings_update', async () => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'general' }
    fake.answers.settings_update = () => ({
      ...SETTINGS,
      ui: { ...SETTINGS.ui, update_check: false },
    })
    render(<Settings />)
    const check = await screen.findByLabelText('Check for updates')
    fireEvent.click(check)
    await waitFor(() => expect(updates()).toEqual([{ ui: { update_check: false } }]))
    await waitFor(() => expect((check as HTMLInputElement).checked).toBe(false))
  })

  it('shows a refusal and leaves the switch as it was', async () => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'general' }
    fake.answers.settings_update = () => {
      throw { kind: 'Invalid', message: REFUSED, field: 'ui.start_with_os' }
    }
    render(<Settings />)
    const start = await screen.findByLabelText('Start Redpen when I sign in')
    fireEvent.click(start)
    await screen.findByText(REFUSED)
    expect((start as HTMLInputElement).checked).toBe(false)
  })
})

describe('Settings → About', () => {
  it('shows the version, the licence and the third-party list of about_info', async () => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'about' }
    fake.answers.about_info = () => ({
      version: '0.5.0',
      licence: 'MIT OR Apache-2.0',
      third_party: [
        {
          name: 'tauri',
          licence: 'Apache-2.0 OR MIT',
          used_for: 'The desktop shell',
          section: 'Rust crates (crates.io)',
        },
        {
          name: 'react, react-dom',
          licence: 'MIT',
          used_for: 'The interface',
          section: 'npm packages (registry.npmjs.org)',
        },
        {
          name: '`app/src-tauri/icons/*`',
          licence: "Project's own (MIT OR Apache-2.0)",
          used_for: 'The icons',
          section: 'Other',
        },
      ],
    })
    render(<Settings />)
    await screen.findByRole('heading', { name: 'Redpen 0.5.0' })
    expect(screen.getByText('Licence: MIT OR Apache-2.0, at your option.')).toBeTruthy()
    expect(screen.getByRole('heading', { name: 'Third-party licences' })).toBeTruthy()
    for (const title of ['Rust crates (crates.io)', 'npm packages (registry.npmjs.org)', 'Other']) {
      expect(screen.getByRole('heading', { name: title })).toBeTruthy()
    }
    expect(screen.getByText('tauri')).toBeTruthy()
    expect(screen.getByText('(Apache-2.0 OR MIT)', { exact: false })).toBeTruthy()
    expect(screen.getByText('react, react-dom')).toBeTruthy()
    // Code marks of the file are not shown.
    expect(screen.getByText('app/src-tauri/icons/*')).toBeTruthy()
    expect(screen.getAllByRole('listitem')).toHaveLength(3)
  })

  it('still names Redpen and its licence when the list cannot be read', async () => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'about' }
    fake.answers.about_info = () => {
      throw new Error('no answer')
    }
    render(<Settings />)
    await screen.findByRole('heading', { name: 'Redpen' })
    expect(screen.getByText('Licence: MIT OR Apache-2.0, at your option.')).toBeTruthy()
    expect(screen.queryAllByRole('listitem')).toHaveLength(0)
  })
})
