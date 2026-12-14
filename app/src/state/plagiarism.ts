// The plagiarism check's state (docs/modules/09-plagiarism-check.md, Scope 5, 7 and 11), as a
// pure reducer like the popup's: it returns the next state and the effects to run, so it is
// tested without Tauri. The wording of the report is here too, as pure functions of what the
// core returned.

import type {
  CitationStyle,
  CommandError,
  PlagiarismLabel,
  PlagiarismReport,
  ReportSentence,
  SearchKind,
} from '../ipc'

export type { PlagiarismReport }

/** An error as a command returns it: `{kind, message}` plus its own fields. */
export type UiError = CommandError

/**
 * What the plagiarism view shows: nothing yet, the searches running, the report (with the
 * sentence whose sources are listed), or why the check could not start.
 */
export type PlagiarismState =
  | { phase: 'idle' }
  | { phase: 'searching'; done: number; total: number; provider: SearchKind }
  | { phase: 'report'; report: PlagiarismReport; selected?: number }
  | { phase: 'error'; error: UiError }

export type PlagiarismEvent =
  /** The check was sent: `total` searches planned with this provider. */
  | { type: 'started'; provider: SearchKind; total: number }
  /** `plagiarism_progress`: `done` of `total` searches have finished. */
  | { type: 'progress'; done: number; total: number; provider?: SearchKind }
  /** `plagiarism_check` (or `plagiarism_retry_failed`) answered. */
  | { type: 'report'; report: PlagiarismReport }
  /** The check could not start. */
  | { type: 'failed'; error: UiError }
  /** Cancel while searching: no further search is sent; finished ones are kept. */
  | { type: 'cancel'; session_id: string }
  /** A marked sentence was chosen: its sources are listed. */
  | { type: 'select'; index: number }
  /** Back to nothing, before another check. */
  | { type: 'reset' }

export type PlagiarismEffect = { call: 'plagiarism_cancel'; args: { session_id: string } }

export interface PlagiarismStep {
  state: PlagiarismState
  effects: PlagiarismEffect[]
}

export const IDLE: PlagiarismState = { phase: 'idle' }

function stay(state: PlagiarismState): PlagiarismStep {
  return { state, effects: [] }
}

/** The first sentence with sources, which the report opens on. */
function firstWithSources(report: PlagiarismReport): number | undefined {
  return report.sentences.find((s) => s.sources.length > 0)?.index
}

export function reduce(state: PlagiarismState, event: PlagiarismEvent): PlagiarismStep {
  switch (event.type) {
    case 'started':
      return stay({ phase: 'searching', done: 0, total: event.total, provider: event.provider })

    case 'progress':
      // Progress is only shown, and only while searching: a late event after the report (or
      // after Cancel's answer) changes nothing.
      if (state.phase !== 'searching') return stay(state)
      return stay({
        phase: 'searching',
        done: event.done,
        total: event.total,
        provider: event.provider ?? state.provider,
      })

    case 'report': {
      const selected = firstWithSources(event.report)
      return stay(
        selected === undefined
          ? { phase: 'report', report: event.report }
          : { phase: 'report', report: event.report, selected },
      )
    }

    case 'failed':
      return stay({ phase: 'error', error: event.error })

    case 'cancel':
      if (state.phase !== 'searching') return stay(state)
      return {
        state,
        effects: [{ call: 'plagiarism_cancel', args: { session_id: event.session_id } }],
      }

    case 'select':
      if (state.phase !== 'report') return stay(state)
      return stay({ ...state, selected: event.index })

    case 'reset':
      return stay(IDLE)
  }
}

/** How the progress line names a provider. */
export const PROVIDER_NAMES: Record<SearchKind, string> = {
  publik: 'publik API',
  own_key: 'your Brave Search API key',
}

/** "Searching 3 of 8… (publik API)" or "Searching 3 of 8… (your Brave Search API key)". */
export function progressLine(s: { done: number; total: number; provider: SearchKind }): string {
  return `Searching ${s.done} of ${s.total}… (${PROVIDER_NAMES[s.provider]})`
}

/** The line shown before the first progress event arrives. */
export const SEARCHING = 'Searching…'

/**
 * The button and its tooltip (Scope 11). The tooltip names no amount of money
 * (docs/modules/11-publik-sign-in-and-usage.md, Scope 10).
 */
export const PLAGIARISM_LABEL = 'Plagiarism check'
export const PLAGIARISM_TOOLTIP = 'Up to 8 searches with publik API'

/** Always shown below the sources (Scope 7). */
export const DISCLAIMER =
  'Redpen compares your text with search result snippets and does not open the pages. A match means the words appear on the web, not that they were copied. Check a citation against the page before you use it.'

/** What the check says once the search consent was cancelled (Scope 9). */
export const NEEDS_SEARCH_PROVIDER =
  'Plagiarism checks need publik API or a Brave Search API key (Settings → Providers).'

/** A source's label as the report shows it. */
export const LABELS: Record<PlagiarismLabel, string> = {
  found: 'Found on the web',
  similar: 'Similar text',
}

/** The citation styles of the style menu, in order. */
export const CITATION_STYLES: readonly { id: CitationStyle; label: string }[] = [
  { id: 'apa7', label: 'APA 7' },
  { id: 'mla9', label: 'MLA 9' },
  { id: 'chicago18', label: 'Chicago 18' },
]

/** A style the settings may hold, or APA 7 for anything else. */
export function citationStyleOf(value: unknown): CitationStyle {
  return CITATION_STYLES.find((s) => s.id === value)?.id ?? 'apa7'
}

/** What a sentence that was not searched is reported as, or `null` for a searched one. */
export function sentenceNote(s: ReportSentence): string | null {
  if (s.failed) return s.failed
  switch (s.state.state) {
    case 'quoted':
      return 'Quoted, not checked'
    case 'private_details':
      return 'Not checked: contains private details'
    default:
      return null
  }
}

/** One run of the report's text: a sentence with its mark, or the text between sentences. */
export interface ReportSegment {
  text: string
  /** The sentence's index, when the run is a sentence. */
  index?: number
  /** `found` (red underline), `similar` (amber underline), or none. */
  mark?: PlagiarismLabel
  /** Whether choosing it lists sources. */
  hasSources?: boolean
  /** Why it was not searched ("Quoted, not checked"), when that is so. */
  note?: string
}

/**
 * The UTF-16 index of each UTF-8 byte offset in `offsets` (ascending) within `text`. The core
 * counts in bytes, JavaScript strings in UTF-16 units.
 */
export function utf16Offsets(text: string, offsets: readonly number[]): number[] {
  const out: number[] = []
  let bytes = 0
  let units = 0
  let next = 0
  for (const ch of text) {
    while (next < offsets.length && offsets[next] <= bytes) {
      out.push(units)
      next += 1
    }
    const cp = ch.codePointAt(0) ?? 0
    bytes += cp < 0x80 ? 1 : cp < 0x800 ? 2 : cp < 0x10000 ? 3 : 4
    units += ch.length
  }
  while (next < offsets.length) {
    out.push(units)
    next += 1
  }
  return out
}

/**
 * The text cut at the report's sentences (byte spans, in order): each searched sentence is a
 * run with its mark, everything else plain text in between.
 */
export function reportSegments(
  text: string,
  sentences: readonly ReportSentence[],
): ReportSegment[] {
  const ordered = [...sentences].sort((a, b) => a.start - b.start)
  const cuts = utf16Offsets(
    text,
    ordered.flatMap((s) => [s.start, s.end]).sort((a, b) => a - b),
  )
  // Offsets were sorted for the walk; map them back by value.
  const at = new Map<number, number>()
  ordered
    .flatMap((s) => [s.start, s.end])
    .sort((a, b) => a - b)
    .forEach((offset, i) => at.set(offset, cuts[i]))
  const out: ReportSegment[] = []
  let done = 0
  for (const s of ordered) {
    const start = Math.max(at.get(s.start) ?? 0, done)
    const end = at.get(s.end) ?? start
    if (end <= start) continue
    if (start > done) out.push({ text: text.slice(done, start) })
    const segment: ReportSegment = { text: text.slice(start, end), index: s.index }
    if (s.label) segment.mark = s.label
    if (s.sources.length > 0) segment.hasSources = true
    const note = sentenceNote(s)
    if (note) segment.note = note
    out.push(segment)
    done = end
  }
  if (done < text.length) out.push({ text: text.slice(done) })
  return out
}

/** The date a source shows, when the search gave one as `YYYY-MM-DD`. */
export function sourceDate(age: string | null | undefined): string | null {
  return typeof age === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(age) ? age : null
}

/** The label of a 402's one link: by the claim state, as for a rewrite. */
export function stopLinkLabel(claimState: string | null | undefined): string {
  return claimState === 'claimed' ? 'Add a plan or pack' : 'Sign in with publik'
}
