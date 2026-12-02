import type { Style } from '../ipc'
import { STYLES, styleOf } from '../state/settings'

/**
 * The style preset selector: Own, Plain English, Academic, Business. Settings → General uses it
 * for the default style, and the popup's result view to run the same action again in another
 * preset. Fix grammar takes no style, so its result shows no selector.
 */
export default function StyleSelect({
  value,
  onChange,
  label = 'Style',
}: {
  value: Style
  onChange: (style: Style) => void
  label?: string
}) {
  return (
    <label className="row style-select">
      {label}{' '}
      <select value={value} onChange={(e) => onChange(styleOf(e.target.value))}>
        {STYLES.map((s) => (
          <option key={s.id} value={s.id}>
            {s.label}
          </option>
        ))}
      </select>
    </label>
  )
}
