import type { CitationStyle, PlagiarismSource } from '../ipc'
import { DISCLAIMER, LABELS, sourceDate } from '../state/plagiarism'
import CitationMenu from './CitationMenu'

/**
 * The sources of the chosen sentence (docs/modules/09-plagiarism-check.md, Scope 7): title, site,
 * the date when the search gave one, the label, then **Open** (the system browser), **Copy link**
 * and **Copy citation**. Each button names the result by its id; this window never opens or
 * requests an address itself. Below the list, always, the sentence that says what a match means.
 */
export default function Sources({
  sources,
  style,
  onStyle,
  onOpen,
  onCopyLink,
  onCopyCitation,
}: {
  sources: readonly PlagiarismSource[]
  style: CitationStyle
  onStyle: (style: CitationStyle) => void
  onOpen: (resultId: string) => void
  onCopyLink: (resultId: string) => void
  onCopyCitation: (resultId: string) => void
}) {
  return (
    <section className="sources" aria-label="Sources">
      {sources.length > 0 && (
        <ul>
          {sources.map((s) => {
            const date = sourceDate(s.age)
            return (
              <li key={s.result_id} className={`source ${s.label}`}>
                <p className="title">{s.title || s.site}</p>
                <p className="detail">
                  {s.site}
                  {date ? ` · ${date}` : ''} · {LABELS[s.label]}
                </p>
                <div className="buttons">
                  <button type="button" onClick={() => onOpen(s.result_id)}>
                    Open
                  </button>
                  <button type="button" onClick={() => onCopyLink(s.result_id)}>
                    Copy link
                  </button>
                  <CitationMenu
                    style={style}
                    onStyle={onStyle}
                    onCopy={() => onCopyCitation(s.result_id)}
                  />
                </div>
              </li>
            )
          })}
        </ul>
      )}
      <p className="hint disclaimer">{DISCLAIMER}</p>
    </section>
  )
}
