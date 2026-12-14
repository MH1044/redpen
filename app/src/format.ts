// Numbers as the interface shows them. No amount of money from publik is shown in any window
// (docs/modules/11-publik-sign-in-and-usage.md, Scope 10): publik use is a share ("82% of your plan
// left"), which the shell writes, and this month's use is a count of actions.

/** `1250` as `1,250`. */
export function groupThousands(n: number): string {
  const digits = String(Math.max(0, Math.trunc(n)))
  let out = ''
  for (let i = 0; i < digits.length; i += 1) {
    if (i > 0 && (digits.length - i) % 3 === 0) out += ','
    out += digits[i]
  }
  return out
}

/** "This month: 312 actions", from `usage_month` (docs/PUBLIK-INTEGRATION.md §9). */
export function usageLine(calls: number): string {
  const n = Math.max(0, Math.trunc(Number.isFinite(calls) ? calls : 0))
  return `This month: ${groupThousands(n)} ${n === 1 ? 'action' : 'actions'}`
}
