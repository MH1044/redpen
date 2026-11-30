// Unit tests of Settings → Privacy on Linux (docs/modules/07-capture-linux.md, Acceptance test 6):
// the password note that `settings_get` carries is shown above the blocklist, and only when it is
// carried. Tauri is faked: `invoke` answers from `answers`.

import { cleanup, render, screen, waitFor } from '@testing-library/react'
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

import Settings from './Settings'

/** The note of the module's Scope, character for character. */
const NOTE =
  "On Linux, Redpen can't always detect password fields. Keep your password manager in the blocklist."

/** `settings.json` as a Linux desktop first writes it (docs/ARCHITECTURE.md §4). */
const SETTINGS = {
  version: 1,
  hotkeys: { check: 'Ctrl+Alt+R' },
  check: { dialect: 'british', disabled_categories: [] },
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
    blocklist: ['1password', 'bitwarden', 'keepassxc', 'seahorse'],
  },
  capture: { copy_timeout_ms: 400, paste_restore_delay_ms: 250 },
  plagiarism: { citation_style: 'apa' },
  ui: { start_with_os: false, update_check: false, paused: false, welcomed: true },
}

beforeEach(() => {
  for (const k of Object.keys(fake.answers)) delete fake.answers[k]
  window.__REDPEN_SETTINGS_TARGET__ = { tab: 'privacy' }
  fake.answers.provider_status = () => ({ chat: null, publik: null, balance_line: null })
  fake.answers.sent_log_list = () => []
})

afterEach(() => {
  cleanup()
  delete window.__REDPEN_SETTINGS_TARGET__
})

describe('Settings → Privacy on Linux', () => {
  it('shows the password note above the blocklist when settings_get carries it', async () => {
    fake.answers.settings_get = () => ({ ...SETTINGS, platform: 'linux_x11', privacy_note: NOTE })
    render(<Settings />)
    const note = await screen.findByText(NOTE)
    const first = screen.getByText('1password', { exact: false })
    // The note comes before the first name of the list.
    expect(
      note.compareDocumentPosition(first) & Node.DOCUMENT_POSITION_FOLLOWING,
      'the note is above the blocklist',
    ).toBeTruthy()
    for (const name of SETTINGS.privacy.blocklist) {
      expect(screen.getByRole('button', { name: `Remove ${name}` })).toBeTruthy()
    }
  })

  it('shows no note when settings_get carries none', async () => {
    fake.answers.settings_get = () => ({ ...SETTINGS, platform: 'linux_x11' })
    render(<Settings />)
    await screen.findByRole('button', { name: 'Remove keepassxc' })
    expect(screen.queryByText(NOTE)).toBeNull()
    expect(screen.queryByText(/can't always detect password fields/)).toBeNull()
  })

  it('shows no note on Windows', async () => {
    fake.answers.settings_get = () => ({
      ...SETTINGS,
      platform: 'windows',
      privacy: { ...SETTINGS.privacy, blocklist: ['keepass.exe'] },
    })
    render(<Settings />)
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Remove keepass.exe' })).toBeTruthy(),
    )
    expect(screen.queryByText(/can't always detect password fields/)).toBeNull()
  })
})
