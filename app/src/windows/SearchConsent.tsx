import type { SearchConsentInfo } from '../ipc'

/**
 * Choose how Redpen searches the web (docs/modules/09-plagiarism-check.md, Scope 10): shown on a
 * press of Plagiarism check while no web search is set up. The title, the data-path sentence and
 * publik's disclosure (or, once this computer has a publik credential, the cost line) are shown
 * exactly as `search_consent_info` returned them. **Cancel** sends nothing.
 */
export default function SearchConsent({
  info,
  onChoose,
  onCancel,
  busy = false,
}: {
  info: SearchConsentInfo | null
  onChoose: (choice: 'publik' | 'own_key') => void
  onCancel: () => void
  busy?: boolean
}) {
  // The choice is offered only with the strings it is made on.
  if (!info) return null
  return (
    <section className="consent" aria-label={info.title}>
      <h2>{info.title}</h2>
      <p>{info.data_path}</p>
      {info.disclosure && <p className="disclosure">{info.disclosure}</p>}
      {info.cost_line && <p>{info.cost_line}</p>}
      <div className="buttons">
        <button
          type="button"
          className="primary"
          disabled={busy}
          onClick={() => onChoose('publik')}
        >
          {info.disclosure ? 'Continue with publik API' : 'Use publik API'}
        </button>
        <button type="button" onClick={() => onChoose('own_key')}>
          Use my own search key
        </button>
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </section>
  )
}
