import { useState, type MouseEvent } from 'react'
import Sources from '../components/Sources'
import type { CitationStyle, PlagiarismReport } from '../ipc'
import { offersPlan } from '../state/popup'
import {
  SEARCHING,
  citationStyleOf,
  progressLine,
  reportSegments,
  stopLinkLabel,
  type PlagiarismState,
} from '../state/plagiarism'
import PlanOffer from './PlanOffer'

/** What the plagiarism view asks its window to do; each names a result by id, never an address. */
export interface PlagiarismActions {
  onCancel: () => void
  onBack: () => void
  onSelect: (index: number) => void
  onOpen: (resultId: string) => void
  onCopyLink: (resultId: string) => void
  onCopyCitation: (resultId: string, style: CitationStyle) => void
  /** Try again for the sentences the search provider failed on. */
  onRetryFailed: () => void
  /** The whole check again (finished searches come from the cache). */
  onTryAgain: () => void
  onReconnect: () => void
  /** publik API's one link after a 402 without a plan address. */
  onTopUp: () => void
  /**
   * **Get a plan** after a 402 with a plan address (module 11): resolves once the plan window has
   * closed, and Try again is offered.
   */
  onGetPlan?: () => Promise<unknown>
  /** **Use my own key** after a 402 with a plan address: Settings → Providers. */
  onOwnKey?: () => void
}

/**
 * The plagiarism check in the popup (docs/modules/09-plagiarism-check.md, Scope 5, 7, 11 and 12):
 * the progress line with Cancel while it searches, then the report: the text with each searched
 * sentence marked, the summary, the lines for what was not checked, the chosen sentence's
 * sources, and the footer that says who searched, how many searches ran and, on publik API, the
 * use line (never an amount of money, module 11).
 */
export default function Plagiarism({
  text,
  state,
  actions,
}: {
  text: string
  state: PlagiarismState
  actions: PlagiarismActions
}) {
  // The style the menu shows: the one chosen here, else the one remembered.
  const [chosen, setChosen] = useState<CitationStyle | null>(null)

  if (state.phase === 'idle' || state.phase === 'searching') {
    return (
      <>
        <p className="loading" role="status">
          {state.phase === 'searching' && state.total > 0 ? progressLine(state) : SEARCHING}
        </p>
        <div className="buttons bar">
          <button type="button" onClick={actions.onCancel}>
            Cancel
          </button>
        </div>
      </>
    )
  }

  if (state.phase === 'error') {
    return (
      <>
        <section className="error-card" role="alert">
          <p className="message">{state.error.message}</p>
        </section>
        <div className="buttons bar">
          <button type="button" onClick={actions.onBack}>
            Back
          </button>
        </div>
      </>
    )
  }

  const report = state.report
  const style = chosen ?? citationStyleOf(report.citation_style)
  const selected = report.sentences.find((s) => s.index === state.selected)
  // "The search provider failed for this sentence; nothing was charged."
  const failed = report.sentences.find((s) => s.failed)?.failed

  return (
    <>
      <p className="summary" role="status">
        {report.summary}
      </p>
      <Stop report={report} actions={actions} />
      <p className="report-text">
        {reportSegments(text, report.sentences).map((segment, i) =>
          segment.index === undefined ? (
            <span key={i}>{segment.text}</span>
          ) : (
            <span
              key={i}
              className={[
                'sentence',
                segment.mark ?? '',
                segment.index === state.selected ? 'selected' : '',
              ]
                .join(' ')
                .trim()}
              title={segment.note}
              role={segment.hasSources ? 'button' : undefined}
              tabIndex={segment.hasSources ? 0 : undefined}
              onClick={segment.hasSources ? () => actions.onSelect(segment.index ?? 0) : undefined}
              onKeyDown={
                segment.hasSources
                  ? (e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault()
                        actions.onSelect(segment.index ?? 0)
                      }
                    }
                  : undefined
              }
            >
              {segment.text}
            </span>
          ),
        )}
      </p>
      {report.not_checked.length > 0 && (
        <ul className="not-checked">
          {report.not_checked.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}
      {failed && (
        <p className="warning" role="alert">
          {failed}
          {report.can_retry_failed && (
            <>
              {' '}
              <button type="button" onClick={actions.onRetryFailed}>
                Try again
              </button>
            </>
          )}
        </p>
      )}
      <Sources
        sources={selected?.sources ?? []}
        style={style}
        onStyle={setChosen}
        onOpen={actions.onOpen}
        onCopyLink={actions.onCopyLink}
        onCopyCitation={(resultId) => actions.onCopyCitation(resultId, style)}
      />
      <p className="footer">{report.provider_line}</p>
      <div className="buttons bar">
        <button type="button" onClick={actions.onBack}>
          Back
        </button>
      </div>
    </>
  )
}

/**
 * Why the check stopped (Scope 12): the message and its way out. A 402 with a plan address shows
 * publik's plan offer (module 11: the why and the features, **Get a plan**, **Use my own key**,
 * then Try again once the plan window has closed); a 402 without one has exactly one link, opened
 * by the shell as the `top_up` link, and its message already names the own search key as the
 * alternative.
 */
function Stop({ report, actions }: { report: PlagiarismReport; actions: PlagiarismActions }) {
  const [planClosed, setPlanClosed] = useState(false)
  const stop = report.stop
  if (!stop) return null
  const openTopUp = (e: MouseEvent) => {
    e.preventDefault()
    actions.onTopUp()
  }
  const onGetPlan = actions.onGetPlan
  const plan = report.credit && offersPlan(report.credit) && onGetPlan ? report.credit : null
  if (plan && onGetPlan) {
    return (
      <section className="error-card" role="alert">
        <p className="message">{stop.message}</p>
        <PlanOffer
          offer={plan}
          onGetPlan={() => {
            void onGetPlan()
              .then(() => setPlanClosed(true))
              .catch(() => undefined)
          }}
          onOwnKey={() => actions.onOwnKey?.()}
          closed={planClosed}
          onTryAgain={actions.onTryAgain}
        />
      </section>
    )
  }
  return (
    <section className="error-card" role="alert">
      <p className="message">{stop.message}</p>
      {stop.link && (
        <p>
          <a href={stop.link} onClick={openTopUp} onAuxClick={openTopUp}>
            {stopLinkLabel(report.claim_state)}
          </a>
        </p>
      )}
      {stop.action === 'reconnect' && (
        <button type="button" className="primary" onClick={actions.onReconnect}>
          Reconnect
        </button>
      )}
      {stop.action === 'try_again' && (
        <button type="button" className="primary" onClick={actions.onTryAgain}>
          Try again
        </button>
      )}
    </section>
  )
}
