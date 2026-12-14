import { footerLine } from '../state/popup-view'
import type { RewriteOutcome } from '../ipc'

/**
 * The line under a result: `<tier> · <use line>` on publik API (never an amount of money, module
 * 11), the provider line alone otherwise (`Your own key · <model>`, `Local · <model>`).
 */
export default function Footer({
  outcome,
  publik,
  useLine,
}: {
  outcome: RewriteOutcome
  publik: boolean
  useLine: string | null
}) {
  return <p className="footer">{footerLine(outcome, publik, useLine)}</p>
}
