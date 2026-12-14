import { useEffect, useEffectEvent, useState } from 'react'
import {
  GATE_VIEW_EVENT,
  gateRetry,
  gateSignIn,
  gateView,
  onEvent,
  quitApp,
  type GateView,
} from '../ipc'
import { gateScreen, gateViewOf, type GateAction } from '../state/gate'

/**
 * Sign in with publik (docs/modules/11-publik-sign-in-and-usage.md, Scope 1 and 2): the window
 * Redpen opens with, before any window of its own, in a build with an app token. It shows the
 * screen the shell names (`gate_view`, then every `gate://view`) and sends the button pressed
 * back as a command. It never opens an address itself: **Sign in with publik** asks the shell,
 * which shows publik's page in its own sign-in window.
 */
export default function Gate() {
  const [view, setView] = useState<GateView>({ screen: 'checking' })
  // A screen the shell sent before `gate_view` answered stands.
  const [heard, setHeard] = useState(false)

  const onView = useEffectEvent((payload: unknown) => {
    setHeard(true)
    setView(gateViewOf(payload))
  })

  const onFirst = useEffectEvent((payload: unknown) => {
    if (!heard) setView(gateViewOf(payload))
  })

  useEffect(() => {
    let live = true
    gateView()
      .then((v) => {
        if (live && v) onFirst(v)
      })
      .catch(() => undefined)
    const stop = onEvent<unknown>(GATE_VIEW_EVENT, (payload) => onView(payload))
    return () => {
      live = false
      void stop.then((unlisten) => unlisten()).catch(() => undefined)
    }
  }, [])

  function press(action: GateAction) {
    const call = action === 'sign_in' ? gateSignIn : action === 'retry' ? gateRetry : quitApp
    void call().catch(() => undefined)
  }

  const screen = gateScreen(view)
  return (
    <main className="gate">
      <h1>{screen.title}</h1>
      <p role="status">{screen.body}</p>
      <div className="buttons">
        {screen.buttons.map((b) => (
          <button
            key={b.action}
            type="button"
            className={b.primary ? 'primary' : undefined}
            onClick={() => press(b.action)}
          >
            {b.label}
          </button>
        ))}
      </div>
    </main>
  )
}
