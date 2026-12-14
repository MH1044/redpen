import type { MouseEvent } from 'react'
import type { CommandError, ProvidersSection } from '../ipc'
import type { WayOut } from '../state/popup'
import PlanOffer from './PlanOffer'

/** After the 402's link (docs/PUBLIK-INTEGRATION.md §9). */
const OR_OWN_KEY = 'or use your own key or a local model in Settings'

/**
 * An error: its message, and its way out (docs/PRODUCT.md §5, docs/PUBLIK-INTEGRATION.md §9). A
 * 402 with a plan address shows publik's plan offer (`PlanOffer`: the why and the features, **Get
 * a plan** and **Use my own key**, then Try again once the plan window has closed, module 11); a
 * 402 without one has exactly one link, to the top-up address the error carries. Either way the
 * window asks the shell for a link by its kind and never navigates anywhere itself.
 */
export default function ErrorCard({
  error,
  way,
  onTryAgain,
  onReconnect,
  onTopUp,
  onCopy,
  onSettings,
  planClosed = false,
  canRetry = false,
}: {
  error: CommandError
  way: WayOut
  onTryAgain: () => void
  onReconnect: () => void
  /** The 402's way out: Get a plan, or its one top-up link. */
  onTopUp: () => void
  onCopy: () => void
  onSettings: (section?: ProvidersSection) => void
  /** After Get a plan: the plan window has closed. */
  planClosed?: boolean
  /** Whether there is a call that Try again would repeat. */
  canRetry?: boolean
}) {
  const openTopUp = (e: MouseEvent) => {
    e.preventDefault()
    onTopUp()
  }
  return (
    <section className="error-card" role="alert">
      <p className="message">{error.message}</p>
      {way?.kind === 'plan' && (
        <PlanOffer
          offer={error}
          onGetPlan={onTopUp}
          onOwnKey={() => onSettings('own_key')}
          closed={planClosed}
          onTryAgain={canRetry ? onTryAgain : undefined}
        />
      )}
      {way?.kind === 'top-up' && (
        <p>
          <a href={String(error.top_up_url)} onClick={openTopUp} onAuxClick={openTopUp}>
            {way.label}
          </a>
          , {OR_OWN_KEY}.
        </p>
      )}
      {way?.kind === 'try-again' && (
        <button type="button" className="primary" onClick={onTryAgain}>
          Try again
        </button>
      )}
      {way?.kind === 'reconnect' && (
        <button type="button" className="primary" onClick={onReconnect}>
          Reconnect
        </button>
      )}
      {way?.kind === 'copy' && (
        <button type="button" className="primary" onClick={onCopy}>
          Copy
        </button>
      )}
      {way?.kind === 'settings' && (
        <button type="button" onClick={() => onSettings(way.section)}>
          Open Settings
        </button>
      )}
    </section>
  )
}
