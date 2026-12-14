// The sign-in gate's screens (docs/modules/11-publik-sign-in-and-usage.md, Scope 2): what each
// one says and which buttons it offers, as a pure function of the shell's `GateView`, so the
// wording is tested without rendering. The shell decides the screen; the window only shows it and
// sends the button pressed back as a command.

import type { GateView } from '../ipc'

export type { GateView }

/** What a button of the gate asks the shell for. */
export type GateAction = 'sign_in' | 'retry' | 'quit'

export interface GateButton {
  label: string
  action: GateAction
  /** The screen's main button. */
  primary?: boolean
}

/** What a gate screen shows: its title, its body and its buttons, in order. */
export interface GateScreen {
  title: string
  body: string
  buttons: GateButton[]
}

/** Every screen's title. */
export const GATE_TITLE = 'Sign in with publik'

/** The screens' bodies; `failed` shows the error's own message. */
export const CHECKING_BODY = 'Connecting to publik…'
export const SIGN_IN_BODY =
  'Redpen opens once you sign in with publik. The grammar check stays free and runs on this computer.'
export const SIGNING_IN_BODY = 'Finish signing in in the publik window.'
export const UNREACHABLE_BODY = 'publik is not reachable. Check your connection.'

const SIGN_IN: GateButton = { label: 'Sign in with publik', action: 'sign_in', primary: true }
const RETRY: GateButton = { label: 'Retry', action: 'retry', primary: true }
const QUIT: GateButton = { label: 'Quit Redpen', action: 'quit' }

/** The screen for `view`, exactly as the table of Scope 2 gives it. */
export function gateScreen(view: GateView): GateScreen {
  switch (view.screen) {
    case 'sign_in':
      return { title: GATE_TITLE, body: SIGN_IN_BODY, buttons: [SIGN_IN, QUIT] }
    case 'signing_in':
      return { title: GATE_TITLE, body: SIGNING_IN_BODY, buttons: [QUIT] }
    case 'unreachable':
      return { title: GATE_TITLE, body: UNREACHABLE_BODY, buttons: [RETRY, QUIT] }
    case 'failed':
      return { title: GATE_TITLE, body: view.message, buttons: [RETRY, QUIT] }
    case 'checking':
    default:
      return { title: GATE_TITLE, body: CHECKING_BODY, buttons: [QUIT] }
  }
}

/** A `GateView` from an event's payload; anything unknown reads as `checking`. */
export function gateViewOf(payload: unknown): GateView {
  if (!payload || typeof payload !== 'object') return { screen: 'checking' }
  const p = payload as { screen?: unknown; message?: unknown }
  switch (p.screen) {
    case 'sign_in':
    case 'signing_in':
    case 'unreachable':
    case 'checking':
      return { screen: p.screen }
    case 'failed':
      return { screen: 'failed', message: typeof p.message === 'string' ? p.message : '' }
    default:
      return { screen: 'checking' }
  }
}
