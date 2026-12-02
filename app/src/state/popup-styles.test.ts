// Unit tests of the popup reducer's decisions about style presets and the personal dictionary:
// which style the result view's selector shows, where Add to dictionary is taken, and that a
// chosen style drops the first-run banner's call but keeps the instruction.

import { describe, expect, it } from 'vitest'
import type { RewriteArgs, RewriteOutcome, Session } from '../ipc'
import { initial, reduce, shownStyle, usesStyle, type PopupState, ACTIONS } from './popup'

const SESSION: Session = {
  id: 's1',
  text: 'Zorbleflax is here.',
  findings: [],
  dialect: 'british',
  english: true,
  provider_lines: { clearer: 'publik-balanced' },
}

const OUTCOME: RewriteOutcome = {
  result_id: 'r1',
  text: 'Zorbleflax is here now.',
  diff: [{ equal: 'Zorbleflax is here' }, { insert: ' now' }, { equal: '.' }],
  warnings: [],
  accept_default: true,
  unchanged: false,
  provider_line: 'publik-balanced',
}

const RETRY: RewriteArgs = { session_id: 's1', action: 'clearer', variant: 0 }

describe('style presets in the popup', () => {
  it('every action but Fix grammar takes a style', () => {
    expect(ACTIONS.filter(usesStyle)).toEqual([
      'clearer',
      'shorter',
      'more-formal',
      'friendlier',
      'custom',
    ])
  })

  it('the selector shows the style asked for, else the one the result used, else Own', () => {
    expect(shownStyle(RETRY, OUTCOME)).toBe('own')
    expect(shownStyle(RETRY, { ...OUTCOME, style: 'business' })).toBe('business')
    expect(shownStyle({ ...RETRY, style: 'academic' }, { ...OUTCOME, style: 'business' })).toBe(
      'academic',
    )
  })

  it('the loading view of a chosen style names the action and its provider line', () => {
    const result: PopupState = { view: 'result', session: SESSION, outcome: OUTCOME, retry: RETRY }
    const { state, effects } = reduce(result, { type: 'style', style: 'plain_english' })
    expect(state).toEqual({
      view: 'loading',
      session: SESSION,
      action: 'clearer',
      providerLine: 'publik-balanced',
      retry: { ...RETRY, style: 'plain_english' },
    })
    expect(effects).toEqual([{ call: 'rewrite', args: { ...RETRY, style: 'plain_english' } }])
  })
})

describe('Add to dictionary in the popup', () => {
  const event = { type: 'add-to-dictionary', finding_id: 'f1' } as const
  const effect = { call: 'add_to_dictionary', args: { session_id: 's1', finding_id: 'f1' } }

  it('is taken wherever the findings are shown', () => {
    const error = { kind: 'Offline', message: 'No connection.' }
    const views: PopupState[] = [
      initial(SESSION),
      { view: 'error', session: SESSION, error },
      { view: 'consent', session: SESSION, pending: 'clearer', info: null, retry: RETRY },
    ]
    for (const state of views) {
      const step = reduce(state, event)
      expect(step.effects).toEqual([effect])
      expect(step.state).toBe(state)
    }
  })

  it('does nothing while a rewrite runs or its result is shown', () => {
    const views: PopupState[] = [
      { view: 'loading', session: SESSION, action: 'clearer', providerLine: '', retry: RETRY },
      { view: 'result', session: SESSION, outcome: OUTCOME, retry: RETRY },
    ]
    for (const state of views) {
      expect(reduce(state, event)).toEqual({ state, effects: [] })
    }
  })
})
