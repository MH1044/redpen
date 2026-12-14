// The popup's state machine (docs/modules/06-popup-and-settings-ui.md, Design notes). `reduce` is
// pure: it returns the next state and the effects to run (Tauri commands), so it is tested
// without Tauri and the component only runs what it is told.

import type {
  Action,
  CommandError,
  ConnectOutcome,
  ConsentInfo,
  LinkKind,
  ProvidersSection,
  RewriteArgs,
  RewriteOutcome,
  SearchConsentInfo,
  Session,
  Style,
} from '../ipc'
import { NEEDS_SEARCH_PROVIDER } from './plagiarism'

export type { Action, ConnectOutcome, ConsentInfo, RewriteOutcome, Session, Style }

/** An error as a command returns it: `{kind, message}` plus its own fields. */
export type UiError = CommandError

/** The actions on keys 1 to 6, in that order. */
export const ACTIONS: readonly Action[] = [
  'fix-grammar',
  'clearer',
  'shorter',
  'more-formal',
  'friendlier',
  'custom',
]

/** The buttons' labels. */
export const ACTION_LABELS: Record<Action, string> = {
  'fix-grammar': 'Fix grammar',
  clearer: 'Clearer',
  shorter: 'Shorter',
  'more-formal': 'More formal',
  friendlier: 'Friendlier',
  custom: 'Custom',
}

/** Whether an action takes a style preset: every action but Fix grammar. */
export function usesStyle(action: Action): boolean {
  return action !== 'fix-grammar'
}

/**
 * The style the result view's selector shows: the one the last call asked for, else the one the
 * result says it used (the default of Settings → General), else Own.
 */
export function shownStyle(retry: RewriteArgs, outcome: RewriteOutcome): Style {
  return retry.style ?? outcome.style ?? 'own'
}

/**
 * The popup's views. `retry` is the last `rewrite` call's arguments: Try again sends them
 * unchanged (the core counts the validation retries), Another version with `variant` one higher,
 * and the result view's style selector with the chosen `style` and `variant` 0. A first press
 * names no style, so the default style of Settings → General applies. `customOpen` shows the
 * instruction field of Custom.
 *
 * Module 09 adds `plagiarism` (the check running, then its report; its own state is the reducer
 * of `state/plagiarism.ts`) and `search-consent` (the first press of Plagiarism check with no web
 * search set up).
 *
 * Module 11 removes the first-run card: Continue with publik API runs the pending action at once
 * (signing in happens at start, and a 402 explains itself with its plan offer). After **Get a
 * plan** the plan window has closed (`planClosed`), and the error view offers Try again.
 */
export type PopupState =
  | { view: 'check'; session: Session; customOpen?: boolean }
  | {
      view: 'loading'
      session: Session
      action: Action
      providerLine: string
      retry: RewriteArgs
    }
  | {
      view: 'result'
      session: Session
      outcome: RewriteOutcome
      retry: RewriteArgs
    }
  | {
      view: 'consent'
      session: Session
      pending: Action
      info: ConsentInfo | null
      retry: RewriteArgs
    }
  | { view: 'plagiarism'; session: Session }
  | { view: 'search-consent'; session: Session; info: SearchConsentInfo | null }
  | {
      view: 'error'
      session: Session
      error: UiError
      retry?: RewriteArgs
      /** The result an Accept that failed was for, which Copy then copies. */
      resultId?: string
      /** After a 402: the plan window opened by Get a plan has closed. */
      planClosed?: boolean
    }

export type PopupEvent =
  | { type: 'action'; action: Action; instruction?: string }
  | { type: 'key'; key: string; ctrl: boolean; shift: boolean; inInstruction: boolean }
  | { type: 'rewrite-done'; outcome: RewriteOutcome }
  | { type: 'rewrite-failed'; error: UiError }
  | { type: 'fix-applied'; session: Session }
  /** Add to dictionary on a Spelling finding; its answer comes back as `fix-applied`. */
  | { type: 'add-to-dictionary'; finding_id: string }
  /** The result view's style selector. */
  | { type: 'style'; style: Style }
  | { type: 'consent'; choice: 'publik' | 'own_key' | 'local' }
  /** The Plagiarism check button (key 7). */
  | { type: 'plagiarism' }
  /** `plagiarism_check` could not start; `NeedsSearchConsent` carries the consent's strings. */
  | { type: 'plagiarism-failed'; error: UiError }
  /** A button of the search consent. */
  | { type: 'search-consent'; choice: 'publik' | 'own_key' }
  /** `search_choose("publik")` on a computer already set up: the check runs now. */
  | { type: 'search-chosen' }
  | { type: 'connected'; outcome: ConnectOutcome }
  | { type: 'connect-failed'; error: UiError }
  | { type: 'command-failed'; error: UiError }
  /** The 402's way out: Get a plan, or the one top-up link. */
  | { type: 'account' }
  /** The plan window Get a plan opened has closed (and the wallet was read again). */
  | { type: 'plan-closed' }
  | { type: 'try-again' }
  | { type: 'another-version' }
  | { type: 'back' }
  | { type: 'accept'; always: boolean }
  | { type: 'copy' }
  | { type: 'cancel' }
  | { type: 'close' }

export type Effect =
  | { call: 'rewrite'; args: RewriteArgs }
  | { call: 'add_to_dictionary'; args: { session_id: string; finding_id: string } }
  | { call: 'accept'; args: { session_id: string; result_id?: string } }
  | { call: 'copy_result'; args: { session_id: string; result_id?: string } }
  | { call: 'publik_connect' }
  | { call: 'open_settings'; tab: 'providers'; section?: 'own_key' | 'local' | 'search' }
  | { call: 'plagiarism_check'; args: { session_id: string } }
  | { call: 'plagiarism_cancel'; args: { session_id: string } }
  | { call: 'search_choose'; choice: 'publik' }
  | { call: 'open_account_link'; kind: LinkKind }
  | { call: 'close_session'; session_id: string }

export interface Step {
  state: PopupState
  effects: Effect[]
}

/** The check view of a session just opened. */
export function initial(session: Session): PopupState {
  return { view: 'check', session }
}

/**
 * The way out an error offers (docs/PUBLIK-INTEGRATION.md §9): a button, a link or none. A 402
 * with a plan address offers the plan (`plan`: Get a plan and Use my own key, module 11).
 */
export type WayOut =
  | { kind: 'try-again' }
  | { kind: 'reconnect' }
  | { kind: 'plan' }
  | { kind: 'top-up'; label: string }
  | { kind: 'copy' }
  | { kind: 'settings'; section?: ProvidersSection }
  | null

/** Errors after which the same call may well succeed: Try again. */
const RETRYABLE = new Set([
  'InvalidAnswer',
  'PlaceholderDropped',
  'PlaceholderInvented',
  'PublikBusy',
  'PublikTimeout',
  'Timeout',
  'ProviderError',
])

/** Errors whose cure is in Settings → Providers, and the section that holds it. */
const IN_SETTINGS: Record<string, ProvidersSection | null> = {
  NotConfigured: null,
  NoAppToken: 'own_key',
  ProvisionFailed: 'own_key',
  OwnKeyRefused: 'own_key',
  ModelUnknown: 'own_key',
  LocalNotRunning: 'local',
  LocalNoModel: 'local',
  LocalNotLocal: 'local',
  NeedsSearchProvider: 'search',
}

/** A 402's fields that the plan offer reads (module 11, Scope 9). */
export interface PlanFields {
  plan_embed_url?: unknown
  embed_url?: unknown
  why?: unknown
  features?: unknown
  /** The error's other fields, which the plan offer does not read. */
  [field: string]: unknown
}

function text(v: unknown): string | null {
  return typeof v === 'string' && v.trim() !== '' ? v : null
}

/**
 * Whether a 402 offers a plan inside Redpen: it carries `plan_embed_url` or, while that is
 * absent, `embed_url`. Without either, today's single top-up link stands.
 */
export function offersPlan(offer: PlanFields | null | undefined): boolean {
  return Boolean(offer && (text(offer.plan_embed_url) ?? text(offer.embed_url)))
}

/** The why and the features of a 402, shown only when both are there. */
export function planReasons(
  offer: PlanFields | null | undefined,
): { why: string; features: string[] } | null {
  const why = text(offer?.why)
  const listed: unknown = offer?.features
  const features = Array.isArray(listed)
    ? listed.filter((f): f is string => typeof f === 'string' && f.trim() !== '')
    : []
  return why && features.length > 0 ? { why, features } : null
}

/**
 * What the error card offers for `error`: Try again only where the error allows and there is a
 * call to repeat; Reconnect after publik API disconnected this computer; for a 402 the plan offer
 * when it carries a plan address, else its one link, labelled by the claim state; Copy when Accept
 * could not type into the window or the clipboard was busy; Settings where the cure is there;
 * nothing otherwise (offline, a refused request, a selection too long).
 */
export function wayOut(error: UiError, canRetry: boolean): WayOut {
  if (error.kind === 'NeedsCredit') {
    if (offersPlan(error)) return { kind: 'plan' }
    const label = error.claim_state === 'claimed' ? 'Add a plan or pack' : 'Sign in with publik'
    return typeof error.top_up_url === 'string' ? { kind: 'top-up', label } : null
  }
  if (error.kind === 'Disconnected') return { kind: 'reconnect' }
  if (RETRYABLE.has(error.kind)) return canRetry ? { kind: 'try-again' } : null
  // Accept could not type (Copy instead), or the clipboard was busy (Copy again).
  if (['FocusChanged', 'WindowGone', 'ClipboardBusy'].includes(error.kind)) return { kind: 'copy' }
  if (!Object.hasOwn(IN_SETTINGS, error.kind)) return null
  const section = IN_SETTINGS[error.kind]
  return section ? { kind: 'settings', section } : { kind: 'settings' }
}

function stay(state: PopupState): Step {
  return { state, effects: [] }
}

/** The loading view for `retry`, with the effect that runs it. */
function load(state: PopupState, retry: RewriteArgs): Step {
  const providerLine = state.session.provider_lines?.[retry.action] ?? ''
  const loading: PopupState = {
    view: 'loading',
    session: state.session,
    action: retry.action,
    providerLine,
    retry,
  }
  return { state: loading, effects: [{ call: 'rewrite', args: retry }] }
}

function argsFor(session: Session, action: Action, instruction?: string): RewriteArgs {
  const trimmed = instruction?.trim()
  return trimmed
    ? { session_id: session.id, action, instruction: trimmed, variant: 0 }
    : { session_id: session.id, action, variant: 0 }
}

function backToCheck(state: PopupState): Step {
  return stay({ view: 'check', session: state.session })
}

function closeEffect(state: PopupState): Step {
  return { state, effects: [{ call: 'close_session', session_id: state.session.id }] }
}

/** Accept: in the check view the text with its fixes; in the result view the result. */
function acceptIn(state: PopupState, always: boolean): Step {
  if (state.view === 'check') {
    return { state, effects: [{ call: 'accept', args: { session_id: state.session.id } }] }
  }
  if (state.view === 'result' && (always || state.outcome.accept_default)) {
    const args = { session_id: state.session.id, result_id: state.outcome.result_id }
    return { state, effects: [{ call: 'accept', args }] }
  }
  return stay(state)
}

/** Copy: the result in the result view, the result Accept was for after it failed, else the text. */
function copyIn(state: PopupState): Step {
  const session_id = state.session.id
  const resultId =
    state.view === 'result'
      ? state.outcome.result_id
      : state.view === 'error'
        ? state.resultId
        : undefined
  if (state.view === 'loading') return stay(state)
  const args = resultId === undefined ? { session_id } : { session_id, result_id: resultId }
  return { state, effects: [{ call: 'copy_result', args }] }
}

/**
 * A 402's way out: **Get a plan** (`plan`, the plan page in Redpen's sign-in window) when the
 * error carries a plan address, else the one top-up link it carries (`top_up`). Always a kind,
 * never a URL.
 */
function accountIn(state: PopupState): Step {
  if (state.view !== 'error' || state.error.kind !== 'NeedsCredit') return stay(state)
  const kind: LinkKind = offersPlan(state.error) ? 'plan' : 'top_up'
  return { state, effects: [{ call: 'open_account_link', kind }] }
}

/** The plagiarism view, with the effect that runs the check. */
function runPlagiarism(state: PopupState): Step {
  const session_id = state.session.id
  return {
    state: { view: 'plagiarism', session: state.session },
    effects: [{ call: 'plagiarism_check', args: { session_id } }],
  }
}

/** Leaving the plagiarism view: a check still running sends no further search. */
function leavePlagiarism(state: PopupState): Step {
  return {
    state: { view: 'check', session: state.session },
    effects: [{ call: 'plagiarism_cancel', args: { session_id: state.session.id } }],
  }
}

/** An action pressed: Custom without an instruction opens its field; the others run at once. */
function runAction(state: PopupState, action: Action, instruction?: string): Step {
  if (state.view !== 'check' && state.view !== 'result' && state.view !== 'error') {
    return stay(state)
  }
  if (action === 'custom' && !instruction?.trim()) {
    return stay({ view: 'check', session: state.session, customOpen: true })
  }
  return load(state, argsFor(state.session, action, instruction))
}

/** The keyboard (Design notes): 1 to 6, 7 (Plagiarism check), Enter, Ctrl+Enter, Ctrl+Shift+C, Escape. */
function onKey(state: PopupState, e: Extract<PopupEvent, { type: 'key' }>): Step {
  // Escape goes back (from loading it stops waiting), and closes from the check view.
  if (e.key === 'Escape') {
    if (state.view === 'plagiarism') return leavePlagiarism(state)
    if (state.view !== 'check') return backToCheck(state)
    return state.customOpen ? backToCheck(state) : closeEffect(state)
  }
  // The instruction field keeps its own keys: digits type, Enter runs Custom from the field.
  if (e.inInstruction) return stay(state)
  if (!e.ctrl && /^[1-6]$/.test(e.key)) {
    // The plagiarism view and the search consent have no rewrite buttons.
    if (state.view === 'plagiarism' || state.view === 'search-consent') return stay(state)
    return runAction(state, ACTIONS[Number(e.key) - 1])
  }
  if (!e.ctrl && e.key === '7') {
    return state.view === 'check' ? runPlagiarism(state) : stay(state)
  }
  if (e.key === 'Enter') return acceptIn(state, e.ctrl)
  if (e.ctrl && e.shift && e.key.toLowerCase() === 'c') return copyIn(state)
  return stay(state)
}

export function reduce(state: PopupState, event: PopupEvent): Step {
  switch (event.type) {
    case 'action':
      return runAction(state, event.action, event.instruction)

    case 'key':
      return onKey(state, event)

    case 'rewrite-done':
      if (state.view !== 'loading') return stay(state)
      return stay({
        view: 'result',
        session: state.session,
        outcome: event.outcome,
        retry: state.retry,
      })

    case 'rewrite-failed':
      if (state.view !== 'loading') return stay(state)
      if (event.error.kind === 'NeedsConsent') {
        const consent = event.error.consent as ConsentInfo | undefined
        return stay({
          view: 'consent',
          session: state.session,
          pending: state.retry.action,
          info: consent ?? null,
          retry: state.retry,
        })
      }
      return stay({ view: 'error', session: state.session, error: event.error, retry: state.retry })

    case 'command-failed': {
      if (state.view === 'loading') return stay(state)
      const resultId = state.view === 'result' ? state.outcome.result_id : undefined
      const failed: PopupState = { view: 'error', session: state.session, error: event.error }
      if (resultId !== undefined) failed.resultId = resultId
      return stay(failed)
    }

    case 'fix-applied':
      return stay({ ...state, session: event.session })

    case 'add-to-dictionary': {
      // Offered wherever the findings are: not while a rewrite runs or its result is shown.
      if (state.view === 'loading' || state.view === 'result') return stay(state)
      const args = { session_id: state.session.id, finding_id: event.finding_id }
      return { state, effects: [{ call: 'add_to_dictionary', args }] }
    }

    case 'style':
      // Fix grammar keeps the author's style by definition, so it has no selector.
      if (state.view !== 'result' || !usesStyle(state.retry.action)) return stay(state)
      return load(state, { ...state.retry, style: event.style, variant: 0 })

    case 'consent':
      if (state.view !== 'consent' && state.view !== 'error') return stay(state)
      if (event.choice !== 'publik') {
        return {
          state,
          effects: [{ call: 'open_settings', tab: 'providers', section: event.choice }],
        }
      }
      // Continue with publik API, or Reconnect.
      return { state, effects: [{ call: 'publik_connect' }] }

    case 'account':
      return accountIn(state)

    case 'plan-closed':
      if (state.view !== 'error' || state.error.kind !== 'NeedsCredit') return stay(state)
      return stay({ ...state, planClosed: true })

    case 'plagiarism':
      return state.view === 'check' ? runPlagiarism(state) : stay(state)

    case 'plagiarism-failed':
      // The first press with no web search set up: the search consent, and nothing is sent.
      // Any other error is shown by the plagiarism view itself.
      if (state.view !== 'plagiarism' || event.error.kind !== 'NeedsSearchConsent') {
        return stay(state)
      }
      return stay({
        view: 'search-consent',
        session: state.session,
        info: (event.error.consent as SearchConsentInfo | undefined) ?? null,
      })

    case 'search-consent':
      if (state.view !== 'search-consent') return stay(state)
      if (event.choice === 'own_key') {
        return { state, effects: [{ call: 'open_settings', tab: 'providers', section: 'search' }] }
      }
      return { state, effects: [{ call: 'search_choose', choice: 'publik' }] }

    case 'search-chosen':
      return state.view === 'search-consent' ? runPlagiarism(state) : stay(state)

    case 'connected':
      // publik API is chosen now: the pending action runs at once, with no card in between
      // (module 11). A 402 on it explains itself with its plan offer.
      if (state.view === 'search-consent') return runPlagiarism(state)
      if (state.view !== 'consent' && state.view !== 'error') return stay(state)
      if (!state.retry) return backToCheck(state)
      return load(state, state.retry)

    case 'connect-failed':
      if (state.view === 'search-consent') {
        return stay({ view: 'error', session: state.session, error: event.error })
      }
      if (state.view !== 'consent' && state.view !== 'error') return stay(state)
      return stay({
        view: 'error',
        session: state.session,
        error: event.error,
        ...(state.retry ? { retry: state.retry } : {}),
      })

    case 'try-again':
      if ((state.view === 'error' || state.view === 'consent') && state.retry) {
        return load(state, state.retry)
      }
      return stay(state)

    case 'another-version':
      if (state.view !== 'result' || state.retry.action === 'fix-grammar') return stay(state)
      return load(state, { ...state.retry, variant: state.retry.variant + 1 })

    case 'back':
    case 'cancel':
      if (state.view === 'plagiarism') return leavePlagiarism(state)
      // Cancel on the search consent: the check says what it needs, and nothing is sent.
      if (state.view === 'search-consent' && event.type === 'cancel') {
        return stay({
          view: 'error',
          session: state.session,
          error: { kind: 'NeedsSearchProvider', message: NEEDS_SEARCH_PROVIDER },
        })
      }
      return state.view === 'check' ? stay(state) : backToCheck(state)

    case 'accept':
      return acceptIn(state, event.always)

    case 'copy':
      return copyIn(state)

    case 'close':
      return closeEffect(state)
  }
}
