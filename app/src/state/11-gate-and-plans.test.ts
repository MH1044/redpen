// Module 11 state tests (docs/modules/11-publik-sign-in-and-usage.md, Acceptance tests, bullets 15,
// 16 and 18): what each gate screen says and offers, which link Get a plan asks the shell for, the
// pending action running at once after Continue with publik API (no first-run card), and the
// plagiarism tooltip without a dollar amount. Pure functions and reducers, without rendering.
//
// Expected values are the spec's: the screens' table (Scope 2), the 402 flow (Scope 9: kind
// `plan` with `plan_embed_url` or `embed_url`, else today's `top_up` link), consent (Scope 8) and
// the tooltip (Scope 10). The spec names the module `state/gate.ts` but not its exports; that one
// call is `screenOf` below, so a different name changes one line and no expected value.

import { describe, expect, it } from 'vitest'
import type { ConnectOutcome, ConsentInfo, RewriteArgs, Session } from '../ipc'
import { gateScreen } from './gate'
import { PLAGIARISM_TOOLTIP } from './plagiarism'
import { reduce, type PopupState, type UiError } from './popup'
import { providersReduce, type ProvidersState } from './settings'

/** What a gate screen shows: its title, its body and its buttons' labels, in order. */
function screenOf(view: { screen: string; message?: string }): {
  title: string
  body: string
  buttons: string[]
} {
  const shown = gateScreen(view as Parameters<typeof gateScreen>[0]) as {
    title: string
    body: string
    buttons: ReadonlyArray<string | { label: string }>
  }
  return {
    title: shown.title,
    body: shown.body,
    buttons: shown.buttons.map((b) => (typeof b === 'string' ? b : b.label)),
  }
}

const TITLE = 'Sign in with publik'
const QUIT = 'Quit Redpen'

const SESSION: Session = {
  id: 's1',
  text: 'I saw teh cat.',
  findings: [],
  dialect: 'british',
  english: true,
}

const RETRY: RewriteArgs = { session_id: 's1', action: 'clearer', variant: 0 }

const CONSENT: ConsentInfo = {
  title: 'Choose how Redpen uses AI',
  data_path:
    "Checking is done on this computer and needs no AI. Only the text you select and the action you choose go through publik's servers, and only when you press a rewrite button.",
  disclosure:
    "Requests go through publik's servers to a shared AI model account. publik does not train on them and keeps no request bodies beyond a 24-hour fingerprint that stops a request being charged twice. The AI provider's own abuse monitoring applies.",
  disclosure_version: 1,
}

/** What Continue with publik API answers after the gate (Interfaces: `use_line`). */
const CONNECTED: ConnectOutcome = {
  status: {
    provider: 'publik',
    claim_state: 'claimed',
    balance_micros: 14584000,
    last_charge_micros: null,
    last_request_id: null,
    starter_remaining_micros: 0,
    week_used_micros: 1416000,
    week_budget_micros: 8000000,
    week_resets_at: '2026-12-31T00:00:00Z',
    needs_credit: false,
    disconnected: false,
    updated_at_ms: 1790000000000,
  },
  run_pending: true,
  use_line: '82% of your plan left · 40% prepaid left',
  cost_sentence:
    "A typical rewrite costs less than one cent, paid from this computer's publik balance.",
  claim_url: 'https://publikhq.com/claim/fake-claim-token',
  claim_state: 'claimed',
}

/** chat-402-plan.fake.json as the popup receives it. */
const PLAN_402: UiError = {
  kind: 'NeedsCredit',
  message: 'Your publik plan is used up until it renews.',
  top_up_url: 'https://publikhq.com/account/add-credit?app=redpen',
  plan_embed_url: 'https://publikhq.com/embed/plan/fake-plan-ticket',
  embed_url: 'https://publikhq.com/embed/sign-in/fake-402-ticket',
  why: 'Rewrites and plagiarism checks use AI models and web searches, which cost money each time they run.',
  features: ['Plagiarism checks'],
  claim_state: 'claimed',
}

function errorView(error: UiError): PopupState {
  return { view: 'error', session: SESSION, error, retry: RETRY }
}

// ---------------------------------------------------------------------------------------------
// Bullet 15.

describe('the gate screens (bullet 15)', () => {
  it('gives each screen its exact title, body and buttons', () => {
    expect(screenOf({ screen: 'checking' })).toEqual({
      title: TITLE,
      body: 'Connecting to publik…',
      buttons: [QUIT],
    })
    expect(screenOf({ screen: 'sign_in' })).toEqual({
      title: TITLE,
      body: 'Redpen opens once you sign in with publik. The grammar check stays free and runs on this computer.',
      buttons: ['Sign in with publik', QUIT],
    })
    expect(screenOf({ screen: 'signing_in' })).toEqual({
      title: TITLE,
      body: 'Finish signing in in the publik window.',
      buttons: [QUIT],
    })
    expect(screenOf({ screen: 'unreachable' })).toEqual({
      title: TITLE,
      body: 'publik is not reachable. Check your connection.',
      buttons: ['Retry', QUIT],
    })
  })

  it('gives the failed screen the error’s own message', () => {
    for (const message of [
      'publik API disconnected this computer.',
      "publik sent a sign-in address Redpen can't open. Try again later.",
      'publik API 403: This install is not allowed.',
    ]) {
      expect(screenOf({ screen: 'failed', message })).toEqual({
        title: TITLE,
        body: message,
        buttons: ['Retry', QUIT],
      })
    }
  })
})

// ---------------------------------------------------------------------------------------------
// Bullet 16.

describe('Get a plan (bullet 16)', () => {
  it('asks the shell for the plan link by its kind when the 402 carries a plan address', () => {
    const step = reduce(errorView(PLAN_402), { type: 'account' })
    expect(step.effects).toEqual([{ call: 'open_account_link', kind: 'plan' }])
  })

  it('asks for the plan link with only the sign-in address (embed_url)', () => {
    const { plan_embed_url: _dropped, ...embedOnly } = PLAN_402
    void _dropped
    const step = reduce(errorView(embedOnly as UiError), { type: 'account' })
    expect(step.effects).toEqual([{ call: 'open_account_link', kind: 'plan' }])
  })

  it('keeps the top-up link when the 402 has neither address', () => {
    const oneLink: UiError = {
      kind: 'NeedsCredit',
      message: 'Your publik balance is used up. Add a plan or pack to keep going.',
      top_up_url: 'https://publikhq.com/account/add-credit?app=redpen',
      claim_state: 'claimed',
    }
    const step = reduce(errorView(oneLink), { type: 'account' })
    expect(step.effects).toEqual([{ call: 'open_account_link', kind: 'top_up' }])
  })

  it('never passes an address to the shell', () => {
    const step = reduce(errorView(PLAN_402), { type: 'account' })
    expect(JSON.stringify(step.effects)).not.toContain('https://')
  })
})

// ---------------------------------------------------------------------------------------------
// Bullet 18.

describe('consent without a first-run card (bullet 18)', () => {
  it('runs the pending action at once after Continue with publik API, with no card above it', () => {
    const consent: PopupState = {
      view: 'consent',
      session: SESSION,
      pending: 'clearer',
      info: CONSENT,
      retry: RETRY,
    }
    const chose = reduce(consent, { type: 'consent', choice: 'publik' })
    expect(chose.effects).toEqual([{ call: 'publik_connect' }])

    const step = reduce(chose.state, { type: 'connected', outcome: CONNECTED })
    expect(step.state.view).toBe('loading')
    expect(step.state).not.toHaveProperty('banner')
    expect(step.effects).toEqual([{ call: 'rewrite', args: RETRY }])
    expect(JSON.stringify(step.state)).not.toContain('$')
  })

  it('Settings → Providers goes to publik API after Continue, with no card', () => {
    const connecting: ProvidersState = { chosen: 'publik', pane: 'consent', connecting: true }
    const step = providersReduce(connecting, { type: 'connected', outcome: CONNECTED })
    expect(step.state.pane).toBe('publik')
    expect(step.state).not.toHaveProperty('card')
  })
})

describe('the plagiarism tooltip (bullet 18)', () => {
  it('says up to 8 searches with publik API, and no amount', () => {
    expect(PLAGIARISM_TOOLTIP).toBe('Up to 8 searches with publik API')
    expect(PLAGIARISM_TOOLTIP).not.toContain('$')
  })
})
