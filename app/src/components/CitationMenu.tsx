import type { CitationStyle } from '../ipc'
import { CITATION_STYLES } from '../state/plagiarism'

/**
 * **Copy citation** with its style menu (APA 7, MLA 9, Chicago 18). The style chosen is the one
 * the button copies, and the shell remembers it for next time.
 */
export default function CitationMenu({
  style,
  onStyle,
  onCopy,
}: {
  style: CitationStyle
  onStyle: (style: CitationStyle) => void
  onCopy: () => void
}) {
  return (
    <span className="citation-menu">
      <button type="button" onClick={onCopy}>
        Copy citation
      </button>
      <select
        aria-label="Citation style"
        value={style}
        onChange={(e) => onStyle(e.target.value as CitationStyle)}
      >
        {CITATION_STYLES.map((s) => (
          <option key={s.id} value={s.id}>
            {s.label}
          </option>
        ))}
      </select>
    </span>
  )
}
