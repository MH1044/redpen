// Unit tests of Settings → Dictionary and the default style of Settings → General: what each
// control sends, and that a refusal shows the core's own sentence. Tauri is faked: `invoke`
// answers from `answers`.

import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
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
import Settings from '../Settings'
import Dictionary from './Dictionary'

const DAY = '2026-09-29'

function callsTo(command: string): Record<string, unknown>[] {
  return vi
    .mocked(invoke)
    .mock.calls.filter(([c]) => c === command)
    .map(([, a]) => (a ?? {}) as Record<string, unknown>)
}

function words(): string[] {
  return screen
    .queryAllByRole('button', { name: /^Remove / })
    .map((b) => (b.getAttribute('aria-label') ?? '').replace('Remove ', ''))
}

beforeEach(() => {
  for (const k of Object.keys(fake.answers)) delete fake.answers[k]
  vi.mocked(invoke).mockClear()
  fake.answers.dictionary_list = () => [
    { term: 'redpen', added: DAY },
    { term: 'Kubernetes', added: DAY },
    { term: 'Redpen', added: DAY },
  ]
})

afterEach(() => {
  cleanup()
  delete window.__REDPEN_SETTINGS_TARGET__
})

describe('Settings → Dictionary', () => {
  it('lists the words by name, without regard to case', async () => {
    render(<Dictionary />)
    await screen.findByText('Kubernetes')
    expect(words()).toEqual(['Kubernetes', 'Redpen', 'redpen'])
  })

  it('says so when the dictionary is empty, and offers no export', async () => {
    fake.answers.dictionary_list = () => []
    render(<Dictionary />)
    await screen.findByText('Your dictionary is empty.')
    expect(screen.getByRole('button', { name: 'Export' })).toHaveProperty('disabled', true)
  })

  it('Add sends the word as typed and shows the new list', async () => {
    fake.answers.dictionary_add = () => [{ term: 'Zorbleflax', added: DAY }]
    render(<Dictionary />)
    await screen.findByText('Kubernetes')
    const input = screen.getByRole('textbox', { name: 'Word' })
    fireEvent.change(input, { target: { value: ' Zorbleflax ' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    await screen.findByText('Zorbleflax')
    expect(callsTo('dictionary_add')).toEqual([{ term: ' Zorbleflax ' }])
    expect(words()).toEqual(['Zorbleflax'])
    expect(input).toHaveProperty('value', '')
  })

  it('a refused word shows the sentence the command answered with', async () => {
    fake.answers.dictionary_add = () => {
      throw { kind: 'NotOneWord', message: 'A dictionary entry is one word.' }
    }
    render(<Dictionary />)
    await screen.findByText('Kubernetes')
    const input = screen.getByRole('textbox', { name: 'Word' })
    fireEvent.change(input, { target: { value: 'red pen' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    const alert = await screen.findByRole('alert')
    expect(alert.textContent).toBe('A dictionary entry is one word.')
    // The word stays in the field to be corrected, and the list is as it was.
    expect(input).toHaveProperty('value', 'red pen')
    expect(words()).toEqual(['Kubernetes', 'Redpen', 'redpen'])
  })

  it('Remove names the word exactly', async () => {
    fake.answers.dictionary_remove = () => [{ term: 'Kubernetes', added: DAY }]
    render(<Dictionary />)
    fireEvent.click(await screen.findByRole('button', { name: 'Remove redpen' }))
    await waitFor(() => expect(words()).toEqual(['Kubernetes']))
    expect(callsTo('dictionary_remove')).toEqual([{ term: 'redpen' }])
  })

  it('Import sends the file as text and reports what was added and skipped', async () => {
    const text = 'Redpen\nSiobhán\nred pen\n'
    fake.answers.dictionary_import = () => ({
      added: 1,
      skipped: 2,
      message: 'Added 1 word, skipped 2.',
    })
    render(<Dictionary />)
    await screen.findByText('Kubernetes')
    fake.answers.dictionary_list = () => [{ term: 'Siobhán', added: DAY }]
    const picked = new File([text], 'words.txt', { type: 'text/plain' })
    if (typeof picked.text !== 'function') {
      Object.defineProperty(picked, 'text', { value: async () => text })
    }
    fireEvent.change(screen.getByLabelText('Dictionary file to import'), {
      target: { files: [picked] },
    })
    const status = await screen.findByRole('status')
    expect(status.textContent).toBe('Added 1 word, skipped 2.')
    expect(callsTo('dictionary_import')).toEqual([{ text }])
    await waitFor(() => expect(words()).toEqual(['Siobhán']))
  })

  it('Export shows the text the command returned, one word per line', async () => {
    fake.answers.dictionary_export = () => 'Kubernetes\nRedpen\nredpen\n'
    render(<Dictionary />)
    await screen.findByText('Kubernetes')
    fireEvent.click(screen.getByRole('button', { name: 'Export' }))
    const shown = await screen.findByRole('textbox', { name: 'Your words, one per line' })
    expect(shown).toHaveProperty('value', 'Kubernetes\nRedpen\nredpen\n')
    expect(shown).toHaveProperty('readOnly', true)
    expect(callsTo('dictionary_export')).toHaveLength(1)
  })
})

describe('Settings → General: the default style', () => {
  const SETTINGS = {
    version: 1,
    hotkeys: { check: 'Ctrl+Alt+R' },
    check: { dialect: 'british', disabled_categories: [] },
    rewrite: { default_style: 'academic' },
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
    ui: { start_with_os: false, update_check: false, paused: false, welcomed: true },
  }

  beforeEach(() => {
    window.__REDPEN_SETTINGS_TARGET__ = { tab: 'general' }
    fake.answers.provider_status = () => ({ chat: null, publik: null, balance_line: null })
  })

  it('shows the saved style and saves the one chosen', async () => {
    fake.answers.settings_get = () => SETTINGS
    fake.answers.settings_update = () => ({
      ...SETTINGS,
      rewrite: { default_style: 'business' },
    })
    render(<Settings />)
    const select = await screen.findByRole('combobox', { name: 'Default style' })
    expect(select).toHaveProperty('value', 'academic')
    const options = Array.from(select.querySelectorAll('option')).map((o) => o.textContent)
    expect(options).toEqual(['Own', 'Plain English', 'Academic', 'Business'])
    fireEvent.change(select, { target: { value: 'business' } })
    await waitFor(() => expect(select).toHaveProperty('value', 'business'))
    expect(callsTo('settings_update')).toEqual([
      { patch: { rewrite: { default_style: 'business' } } },
    ])
  })

  it('shows Own for settings saved before style presets', async () => {
    const { rewrite: _unused, ...old } = SETTINGS
    void _unused
    fake.answers.settings_get = () => old
    render(<Settings />)
    const select = await screen.findByRole('combobox', { name: 'Default style' })
    expect(select).toHaveProperty('value', 'own')
  })
})
