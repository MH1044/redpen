import { useEffect, useRef, useState } from 'react'
import {
  asCommandError,
  dictionaryAdd,
  dictionaryExport,
  dictionaryImport,
  dictionaryList,
  dictionaryRemove,
  type DictionaryEntry,
} from '../../ipc'
import { EXPORT_FILE_NAME, NO_WORDS, sortedEntries } from '../../state/settings'

/**
 * Hands `text` to the web view as a file to save. Returns false where the web view cannot make
 * one, so the caller still shows the text.
 */
function saveText(name: string, text: string): boolean {
  try {
    const url = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }))
    const link = document.createElement('a')
    link.href = url
    link.download = name
    document.body.appendChild(link)
    link.click()
    link.remove()
    URL.revokeObjectURL(url)
    return true
  } catch {
    return false
  }
}

/**
 * Settings → Dictionary: the words Harper no longer flags, with add, remove, import and export.
 * Every change goes through a command, which checks the word and saves `dictionary.json`; a
 * refusal shows the core's own sentence. Import reads a text file the user picks, and export
 * hands the text back as a file (and shows it, to copy): one word per line, with blank lines and
 * lines starting with `#` ignored on the way in. The window passes text only, never a path.
 */
export default function Dictionary() {
  const [entries, setEntries] = useState<DictionaryEntry[]>([])
  const [typed, setTyped] = useState('')
  const [line, setLine] = useState<{ text: string; ok: boolean } | null>(null)
  const [exported, setExported] = useState<string | null>(null)
  const file = useRef<HTMLInputElement>(null)

  useEffect(() => {
    let live = true
    dictionaryList()
      .then((list) => {
        if (live) setEntries(list ?? [])
      })
      .catch((e) => {
        if (live) setLine({ text: asCommandError(e).message, ok: false })
      })
    return () => {
      live = false
    }
  }, [])

  const failed = (e: unknown) => setLine({ text: asCommandError(e).message, ok: false })

  const add = () => {
    setLine(null)
    dictionaryAdd(typed)
      .then((list) => {
        setEntries(list ?? [])
        setTyped('')
        setExported(null)
      })
      .catch(failed)
  }

  const remove = (term: string) => {
    setLine(null)
    dictionaryRemove(term)
      .then((list) => {
        setEntries(list ?? [])
        setExported(null)
      })
      .catch(failed)
  }

  const importFile = (picked: File | undefined) => {
    if (!picked) return
    setLine(null)
    picked
      .text()
      .then((text) => dictionaryImport(text))
      .then(async (report) => {
        setLine({ text: report.message, ok: true })
        setExported(null)
        setEntries((await dictionaryList()) ?? [])
      })
      .catch(failed)
      .finally(() => {
        // The same file can be picked again.
        if (file.current) file.current.value = ''
      })
  }

  const exportWords = () => {
    setLine(null)
    dictionaryExport()
      .then((text) => {
        const words = text ?? ''
        saveText(EXPORT_FILE_NAME, words)
        setExported(words)
      })
      .catch(failed)
  }

  return (
    <>
      <h2>Your dictionary</h2>
      <p className="hint">
        Words here are never flagged as misspelled. An entry is one word: letters, digits,
        apostrophes and hyphens.
      </p>
      <form
        className="row"
        onSubmit={(e) => {
          e.preventDefault()
          add()
        }}
      >
        <input
          aria-label="Word"
          placeholder="A word, for example Kubernetes"
          value={typed}
          spellCheck={false}
          onChange={(e) => setTyped(e.target.value)}
        />{' '}
        <button type="submit">Add</button>
      </form>
      {line && (
        <p className={line.ok ? 'notice' : 'message'} role={line.ok ? 'status' : 'alert'}>
          {line.text}
        </p>
      )}

      {entries.length === 0 ? (
        <p className="hint">{NO_WORDS}</p>
      ) : (
        <ul className="blocklist dictionary" aria-label="Words">
          {sortedEntries(entries).map((entry) => (
            <li key={entry.term}>
              <span className="term">{entry.term}</span>{' '}
              <button
                type="button"
                aria-label={`Remove ${entry.term}`}
                onClick={() => remove(entry.term)}
              >
                Remove
              </button>
            </li>
          ))}
        </ul>
      )}

      <h2>Import and export</h2>
      <p className="hint">
        A text file with one word per line. Blank lines and lines starting with # are ignored.
      </p>
      <div className="buttons">
        <button type="button" onClick={() => file.current?.click()}>
          Import…
        </button>
        <button type="button" onClick={exportWords} disabled={entries.length === 0}>
          Export
        </button>
      </div>
      <input
        ref={file}
        type="file"
        accept=".txt,text/plain"
        aria-label="Dictionary file to import"
        hidden
        onChange={(e) => importFile(e.target.files?.[0])}
      />
      {exported !== null && (
        <label className="field">
          Your words, one per line
          <textarea readOnly rows={6} value={exported} spellCheck={false} />
        </label>
      )}
    </>
  )
}
