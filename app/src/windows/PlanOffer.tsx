import { planReasons, type PlanFields } from '../state/popup'

/** The headings of a 402's reasons (docs/modules/11-publik-sign-in-and-usage.md, Scope 9). */
const WHY_HEADING = 'Why you may need credit'
const FEATURES_HEADING = 'Credit powers these features:'

/**
 * publik's plan offer after a 402 (Scope 9), under the error's own message: when the 402 carries
 * both, why credit may be needed and the features it powers; then **Get a plan**, which asks the
 * shell for the `plan` link (the plan page in Redpen's sign-in window, never a URL from here),
 * and **Use my own key**. Once the plan window has closed (`closed`), Try again is offered where
 * there is something to try again. The popup's error view, the plagiarism stop and Settings →
 * Providers show it the same way.
 */
export default function PlanOffer({
  offer,
  onGetPlan,
  onOwnKey,
  closed = false,
  onTryAgain,
}: {
  offer: PlanFields
  onGetPlan: () => void
  onOwnKey: () => void
  closed?: boolean
  onTryAgain?: () => void
}) {
  const reasons = planReasons(offer)
  return (
    <div className="plan-offer">
      {reasons && (
        <>
          <h3>{WHY_HEADING}</h3>
          <p>{reasons.why}</p>
          <h3>{FEATURES_HEADING}</h3>
          <ul className="features">
            {reasons.features.map((f) => (
              <li key={f}>{f}</li>
            ))}
          </ul>
        </>
      )}
      <div className="buttons">
        <button type="button" className="primary" onClick={onGetPlan}>
          Get a plan
        </button>
        <button type="button" onClick={onOwnKey}>
          Use my own key
        </button>
        {closed && onTryAgain && (
          <button type="button" onClick={onTryAgain}>
            Try again
          </button>
        )}
      </div>
    </div>
  )
}
