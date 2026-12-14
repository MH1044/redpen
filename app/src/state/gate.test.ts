// Unit tests of the gate's screens beyond the spec's table (which 11-gate-and-plans.test.ts covers):
// which button is the main one, and how a payload from the shell is read.

import { describe, expect, it } from 'vitest'
import { GATE_TITLE, gateScreen, gateViewOf } from './gate'

describe('gateScreen', () => {
  it('makes Sign in with publik or Retry the main button, and Quit Redpen never', () => {
    const primary = (screen: Parameters<typeof gateScreen>[0]) =>
      gateScreen(screen)
        .buttons.filter((b) => b.primary)
        .map((b) => b.label)
    expect(primary({ screen: 'sign_in' })).toEqual(['Sign in with publik'])
    expect(primary({ screen: 'unreachable' })).toEqual(['Retry'])
    expect(primary({ screen: 'failed', message: 'm' })).toEqual(['Retry'])
    expect(primary({ screen: 'checking' })).toEqual([])
    expect(primary({ screen: 'signing_in' })).toEqual([])
  })

  it('sends each button as its own action', () => {
    expect(gateScreen({ screen: 'sign_in' }).buttons.map((b) => b.action)).toEqual([
      'sign_in',
      'quit',
    ])
    expect(gateScreen({ screen: 'unreachable' }).buttons.map((b) => b.action)).toEqual([
      'retry',
      'quit',
    ])
  })

  it('offers no way past the gate but signing in', () => {
    for (const screen of ['checking', 'sign_in', 'signing_in', 'unreachable'] as const) {
      const labels = gateScreen({ screen }).buttons.map((b) => b.label)
      for (const label of labels) {
        expect(['Sign in with publik', 'Retry', 'Quit Redpen']).toContain(label)
      }
    }
  })
})

describe('gateViewOf', () => {
  it('reads the screens the shell sends', () => {
    expect(gateViewOf({ screen: 'sign_in' })).toEqual({ screen: 'sign_in' })
    expect(gateViewOf({ screen: 'failed', message: 'No.' })).toEqual({
      screen: 'failed',
      message: 'No.',
    })
  })

  it('reads anything else as checking, and a failed screen without a message as empty', () => {
    expect(gateViewOf(null)).toEqual({ screen: 'checking' })
    expect(gateViewOf('sign_in')).toEqual({ screen: 'checking' })
    expect(gateViewOf({ screen: 'open_sesame' })).toEqual({ screen: 'checking' })
    expect(gateViewOf({ screen: 'failed' })).toEqual({ screen: 'failed', message: '' })
    expect(gateScreen(gateViewOf(undefined)).title).toBe(GATE_TITLE)
  })
})
