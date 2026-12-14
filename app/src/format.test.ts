// Unit tests of the number helpers. Module 11 removed the dollar format (`formatUsd`, module 06):
// no window shows an amount of money from publik, and this month's use is a count of actions.

import { describe, expect, it } from 'vitest'
import * as format from './format'
import { groupThousands, usageLine } from './format'

describe('groupThousands', () => {
  it('puts a comma every three digits', () => {
    expect(groupThousands(0)).toBe('0')
    expect(groupThousands(999)).toBe('999')
    expect(groupThousands(1000)).toBe('1,000')
    expect(groupThousands(1_234_567)).toBe('1,234,567')
  })
})

describe('usageLine', () => {
  it('is the number of this month’s actions, with no amount of money', () => {
    expect(usageLine(312)).toBe('This month: 312 actions')
    expect(usageLine(1)).toBe('This month: 1 action')
    expect(usageLine(0)).toBe('This month: 0 actions')
    expect(usageLine(4_521)).toBe('This month: 4,521 actions')
    for (const n of [0, 1, 312, 4_521]) expect(usageLine(n)).not.toContain('$')
  })

  it('never shows a negative or broken count', () => {
    expect(usageLine(-3)).toBe('This month: 0 actions')
    expect(usageLine(Number.NaN)).toBe('This month: 0 actions')
  })
})

describe('the money format', () => {
  it('is gone from the interface (module 11, Scope 10)', () => {
    expect(Object.keys(format)).not.toContain('formatUsd')
  })
})
