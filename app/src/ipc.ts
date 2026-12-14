// Typed wrappers for every Tauri command (docs/ARCHITECTURE.md §5). The interface never holds
// a key and never builds a URL of its own: it sends intents and renders what the core returns.
// Each module adds the wrappers for the commands it implements.

import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

/** Every command the shell exposes, in the order of the Rust `generate_handler!` list. */
export const COMMANDS = [
  'ui_ready',
  'consent_info',
  'publik_connect',
  'publik_disconnect',
  'publik_refresh',
  'provider_status',
  'open_account_link',
  'set_providers',
  'session_get',
  'apply_fix',
  'rewrite',
  'accept',
  'copy_result',
  'undo_last_replace',
  'close_session',
  'dictionary_list',
  'dictionary_add',
  'dictionary_remove',
  'dictionary_import',
  'dictionary_export',
  'add_to_dictionary',
  'settings_get',
  'settings_update',
  'own_key_save',
  'own_key_clear',
  'search_key_save',
  'search_key_clear',
  'provider_test',
  'local_models',
  'usage_month',
  'sent_log_list',
  'sent_log_clear',
  'cache_clear',
  'app_pause',
  'open_settings',
  'welcome_done',
  'plagiarism_check',
  'plagiarism_retry_failed',
  'plagiarism_cancel',
  'search_consent_info',
  'search_choose',
  'copy_citation',
  'copy_link',
  'open_result',
  'about_info',
  'gate_view',
  'gate_sign_in',
  'gate_retry',
  'quit_app',
  'usage_counting_get',
  'usage_counting_set',
] as const

export type Command = (typeof COMMANDS)[number]

/** The event the shell sends when the publik status changes; its payload is `PublikStatus | null`. */
export const STATUS_EVENT = 'status://publik'
/** The event that tells the gate window which screen to show; its payload is a `GateView`. */
export const GATE_VIEW_EVENT = 'gate://view'
/** The event that tells the popup to show a session, or why the capture stopped. */
export const POPUP_OPEN_EVENT = 'popup://open'
/** The event that tells an open Settings window which tab (and section) to show. */
export const SETTINGS_OPEN_EVENT = 'settings://open'
/** The event that says how far a plagiarism check is; its payload is `PlagiarismProgress`. */
export const PLAGIARISM_PROGRESS_EVENT = 'plagiarism_progress'

/** True inside the Tauri web view; false in a browser and under the test runner. */
export function insideTauri(): boolean {
  return isTauri()
}

/** Tells the shell that the interface has rendered. In `--smoke` mode the app then exits 0. */
export function uiReady(): Promise<void> {
  return invoke<void>('ui_ready')
}

/** Listens for one of the shell's events; resolves to the function that stops listening. */
export function onEvent<T>(name: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(name, (event) => handler(event.payload))
}

// publik API (module 03). None of these types carries a key.

export type ClaimState = 'anonymous' | 'claimed'
export type ChatChoice = 'publik' | 'own_key' | 'local'
export type SearchChoice = 'publik' | 'own_key'
export type RewriteQuality = 'standard' | 'best'
/**
 * The links `openAccountLink` can open: a kind, never a URL. `plan` (**Get a plan** after a 402)
 * shows the plan page in Redpen's sign-in window and resolves once that window has closed.
 */
export type LinkKind = 'claim' | 'add_credit' | 'top_up' | 'plan'

/**
 * What a window knows about publik API: the claim state, the flags and the use line ("82% of your
 * plan left · 40% prepaid left"). The shell sends no key and no amount of money (module 11), and
 * no window shows a field it does not name here.
 */
export interface PublikStatus {
  provider: 'publik'
  claim_state: ClaimState
  needs_credit: boolean
  disconnected: boolean
  use_line?: string | null
  updated_at_ms: number
  /** Any other field is ignored. */
  [field: string]: unknown
}

/** The consent view's title, data-path sentence and disclosure, shown verbatim. */
export interface ConsentInfo {
  title: string
  data_path: string
  disclosure: string
  disclosure_version: number
}

/** What Continue with publik API returns: the status, and that the pending action runs now. */
export interface ConnectOutcome {
  status: PublikStatus
  run_pending: boolean
  use_line: string | null
  cost_sentence: string
  claim_url: string
  claim_state: ClaimState
}

/**
 * A 402's fields (module 11): `error.message`, the single `top_up_url`, and the plan offer:
 * `plan_embed_url` or `embed_url` (Get a plan, shown inside Redpen), `why` and `features`.
 */
export interface CreditOffer {
  kind: string
  message: string
  top_up_url?: string | null
  plan_embed_url?: string
  embed_url?: string
  why?: string
  features?: string[]
  [field: string]: unknown
}

/**
 * The chosen AI provider and, while publik API is set up, its status and use line; while a 402
 * stands, its plan offer (`credit`).
 */
export interface ProviderStatus {
  chat: ChatChoice | null
  publik: PublikStatus | null
  use_line: string | null
  credit?: CreditOffer
}

/** A command's error: `{kind, message}` plus the error's own fields (such as `top_up_url`). */
export interface CommandError {
  kind: string
  message: string
  [field: string]: unknown
}

/** A rejected command as a `CommandError`, whatever was thrown. */
export function asCommandError(e: unknown): CommandError {
  if (e !== null && typeof e === 'object' && typeof (e as CommandError).message === 'string') {
    const err = e as CommandError
    return { ...err, kind: typeof err.kind === 'string' ? err.kind : 'Error' }
  }
  return { kind: 'Error', message: typeof e === 'string' ? e : 'Something went wrong.' }
}

export function consentInfo(): Promise<ConsentInfo> {
  return invoke<ConsentInfo>('consent_info')
}

export function publikConnect(): Promise<ConnectOutcome> {
  return invoke<ConnectOutcome>('publik_connect')
}

export function publikDisconnect(): Promise<void> {
  return invoke<void>('publik_disconnect')
}

/** Settings opening: reads the wallet, only while publik API is chosen and set up. */
export function publikRefresh(): Promise<PublikStatus> {
  return invoke<PublikStatus>('publik_refresh')
}

export function providerStatus(): Promise<ProviderStatus> {
  return invoke<ProviderStatus>('provider_status')
}

/**
 * Opens the claim, add-credit or top-up link in the system browser; `plan` shows the plan page in
 * Redpen's sign-in window and resolves once it has closed and the wallet was read again.
 */
export function openAccountLink(kind: LinkKind): Promise<void> {
  return invoke<void>('open_account_link', { kind })
}

// Sign in with publik (module 11).

/** The gate window's screen. */
export type GateView =
  | { screen: 'checking' }
  | { screen: 'sign_in' }
  | { screen: 'signing_in' }
  | { screen: 'unreachable' }
  | { screen: 'failed'; message: string }

/** The gate's screen now. */
export function gateView(): Promise<GateView> {
  return invoke<GateView>('gate_view')
}

/** **Sign in with publik**: publik's sign-in page in Redpen's sign-in window. */
export function gateSignIn(): Promise<void> {
  return invoke<void>('gate_sign_in')
}

/** **Retry**: the gate again from the start. */
export function gateRetry(): Promise<void> {
  return invoke<void>('gate_retry')
}

/** **Quit Redpen**. */
export function quitApp(): Promise<void> {
  return invoke<void>('quit_app')
}

/** Whether usage counting is on, and what turned it off. */
export type UsageSwitch = 'on' | 'off_by_environment' | 'off_by_setting'

/** Settings → Privacy, "Count my use for publik": the switch, and whether it is shown at all. */
export interface UsageCounting {
  switch: UsageSwitch
  shown: boolean
}

export function usageCountingGet(): Promise<UsageCounting> {
  return invoke<UsageCounting>('usage_counting_get')
}

/** Writes `"usage": on` into publik's shared `consent.json`. */
export function usageCountingSet(on: boolean): Promise<UsageCounting> {
  return invoke<UsageCounting>('usage_counting_set', { on })
}

/** Settings → Providers. A field left out stays as it is; resolves to the saved settings. */
export function setProviders(change: {
  chat?: ChatChoice
  rewrite_quality?: RewriteQuality
  search?: SearchChoice
}): Promise<Settings> {
  return invoke<Settings>('set_providers', change)
}

// The popup's sessions (module 06).

/** The six rewrite actions, one per popup button (keys 1 to 6). */
export type Action = 'fix-grammar' | 'clearer' | 'shorter' | 'more-formal' | 'friendlier' | 'custom'
export type Category = 'spelling' | 'grammar' | 'punctuation' | 'style'
export type Dialect = 'american' | 'british' | 'australian' | 'canadian' | 'indian'
export type ProviderKind = 'publik' | 'own_key' | 'local' | 'fake'
/** The style presets of a rewrite (module 08), by the names `settings.json` holds. */
export type Style = 'own' | 'plain_english' | 'academic' | 'business'

/** One way to resolve a finding. */
export interface Suggestion {
  kind: 'replace' | 'remove' | 'insert_after'
  text: string
}

/** One of Harper's findings; spans are `[start, end)` in characters, UTF-8 bytes and UTF-16 units. */
export interface Finding {
  id: string
  category: Category
  harper_kind: string
  message: string
  span: { chars: [number, number]; bytes: [number, number]; utf16: [number, number] }
  suggestions: Suggestion[]
}

/** What `session_get` returns: the text as it is now, its findings and the dialect. */
export interface Session {
  id: string
  text: string
  findings: Finding[]
  dialect: Dialect
  english: boolean
  /**
   * Shown in place of the findings list when the text is reliably in another language ("Checks
   * are available for English only. …"); absent for English.
   */
  check_notice?: string
  /** The loading view's provider line per action, while a provider is set up. */
  provider_lines?: Partial<Record<Action, string>>
  /** Whether the last Accept can still be undone. */
  can_undo?: boolean
}

/** One part of a word diff. */
export type DiffOp = { equal: string } | { insert: string } | { delete: string }

/** A warning above a result: `{kind, message, ...}` from the core, or its message alone. */
export type Warning = string | { kind: string; message: string; [field: string]: unknown }

/** What `rewrite` returns. */
export interface RewriteOutcome {
  result_id: string
  text: string
  diff: DiffOp[]
  warnings: Warning[]
  accept_default: boolean
  unchanged: boolean
  from_cache?: boolean
  provider?: ProviderKind
  /** The style preset the rewrite used (Fix grammar ignores it). */
  style?: Style
  /** The tier on publik API, "Your own key · <model>" or "Local · <model>". */
  provider_line: string
  /** Always null in what the popup receives: no amount of money is shown (module 11). */
  charge_micros?: number | null
  /** On publik API, the use line after the call. */
  use_line?: string | null
}

/** The `popup://open` payload: a session to show, or why the capture stopped. */
export interface PopupOpen {
  session_id: string | null
  error?: CommandError
  can_undo?: boolean
}

export function sessionGet(sessionId: string): Promise<Session> {
  return invoke<Session>('session_get', { session_id: sessionId })
}

export function applyFix(
  sessionId: string,
  findingId: string,
  suggestionIndex: number,
): Promise<Session> {
  return invoke<Session>('apply_fix', {
    session_id: sessionId,
    finding_id: findingId,
    suggestion_index: suggestionIndex,
  })
}

/**
 * Add to dictionary on a Spelling finding: its word is added to the personal dictionary and the
 * session comes back checked again.
 */
export function addToDictionary(sessionId: string, findingId: string): Promise<Session> {
  return invoke<Session>('add_to_dictionary', { session_id: sessionId, finding_id: findingId })
}

/**
 * The arguments of one `rewrite` call; Try again sends the same ones again. Without `style` the
 * rewrite uses the default style of Settings → General.
 */
export interface RewriteArgs {
  session_id: string
  action: Action
  instruction?: string
  style?: Style
  variant: number
}

export function rewrite(args: RewriteArgs): Promise<RewriteOutcome> {
  return invoke<RewriteOutcome>('rewrite', { ...args })
}

/**
 * What Accept did: typed the text, or, where Redpen cannot type into other apps (Wayland), left
 * it on the clipboard, with the sentence that says so.
 */
export type AcceptOutcome = { delivered: 'typed' | 'on_clipboard'; message?: string }

/**
 * Types the result (or, without one, the session's text) into the window it came from, or puts
 * it on the clipboard where Redpen cannot type.
 */
export function accept(sessionId: string, resultId?: string): Promise<AcceptOutcome> {
  return invoke<AcceptOutcome>('accept', withResult(sessionId, resultId))
}

/** Puts the result (or, without one, the session's text) on the clipboard. */
export function copyResult(sessionId: string, resultId?: string): Promise<void> {
  return invoke<void>('copy_result', withResult(sessionId, resultId))
}

function withResult(sessionId: string, resultId?: string): Record<string, string> {
  return resultId === undefined
    ? { session_id: sessionId }
    : { session_id: sessionId, result_id: resultId }
}

export type UndoOutcome = 'undone' | 'on_clipboard'

export function undoLastReplace(): Promise<UndoOutcome> {
  return invoke<UndoOutcome>('undo_last_replace')
}

/** Esc: the session's text is dropped from memory and the popup hides. */
export function closeSession(sessionId: string): Promise<void> {
  return invoke<void>('close_session', { session_id: sessionId })
}

// Settings (module 06).

export type CitationStyle = 'apa7' | 'mla9' | 'chicago18'

/** `settings.json` (docs/ARCHITECTURE.md §4). */
export interface Settings {
  version: number
  hotkeys: { check: string }
  check: { dialect: Dialect; disabled_categories: Category[] }
  /** The style preset a rewrite uses until the popup's selector picks another (module 08). */
  rewrite?: { default_style: Style }
  providers: {
    chat: ChatChoice | null
    rewrite_quality: RewriteQuality
    search: SearchChoice | null
    own_key: { base_url: string; chat_model: string }
    local: { chat_base_url: string; chat_model: string | null }
  }
  privacy: {
    redaction: boolean
    remember_answers_days: number
    sent_log: boolean
    blocklist: string[]
  }
  capture: { copy_timeout_ms: number; paste_restore_delay_ms: number }
  plagiarism: { citation_style: CitationStyle }
  ui: { start_with_os: boolean; update_check: boolean; paused: boolean; welcomed: boolean }
}

/** The desktop Redpen runs on. */
export type Platform = 'windows' | 'linux_x11' | 'linux_wayland'

/**
 * What `settings_get` returns: the settings, whether an own key is saved (never the key), whether
 * the file is read-only, why the check shortcut does nothing when the system refused it, the
 * desktop Redpen runs on, and what Privacy says above the blocklist when Redpen cannot always
 * tell password fields apart (Linux).
 */
export type SettingsView = Settings & {
  own_key_saved?: boolean
  /** Whether a Brave Search API key is saved for plagiarism checks (never the key). */
  search_key_saved?: boolean
  read_only?: boolean
  hotkey_problem?: string | null
  platform?: Platform
  privacy_note?: string
}

/** A partial `settings.json`, any depth. */
export type SettingsPatch = { [field: string]: unknown }

export function settingsGet(): Promise<SettingsView> {
  return invoke<SettingsView>('settings_get')
}

/** Merges `patch` into the settings; refused with `HotkeyInUse`, `HotkeyInvalid` or `Invalid`. */
export function settingsUpdate(patch: SettingsPatch): Promise<Settings> {
  return invoke<Settings>('settings_update', { patch })
}

/** The own key: the address and model go to `settings.json`, the key to `secrets.json`. */
export function ownKeySave(input: { base_url: string; key: string; chat_model: string }) {
  return invoke<void>('own_key_save', { input })
}

export function ownKeyClear(): Promise<void> {
  return invoke<void>('own_key_clear')
}

export interface ProviderTest {
  ok: boolean
  message: string
}

/**
 * The Test buttons: the own key's model list, Ollama on this computer, or one web search for
 * `redpen` with the saved Brave Search API key.
 */
export function providerTest(kind: 'own_key' | 'local' | 'search_key'): Promise<ProviderTest> {
  return invoke<ProviderTest>('provider_test', { kind })
}

/** The Brave Search API key for plagiarism checks: it goes to `secrets.json` and never comes back. */
export function searchKeySave(key: string): Promise<void> {
  return invoke<void>('search_key_save', { key })
}

export function searchKeyClear(): Promise<void> {
  return invoke<void>('search_key_clear')
}

export interface LocalModel {
  name: string
  parameter_size: string
}

export function localModels(): Promise<LocalModel[]> {
  return invoke<LocalModel[]>('local_models')
}

/** This month's publik API actions, counted (never what they cost). */
export interface UsageMonth {
  calls: number
  by_feature: { feature: string; calls: number }[]
}

export function usageMonth(): Promise<UsageMonth> {
  return invoke<UsageMonth>('usage_month')
}

// About (module 10).

/** One row of `THIRD_PARTY.md`: a library, tool, model or other item Redpen uses. */
export interface ThirdParty {
  name: string
  /** Empty when the row's table has no licence column. */
  licence: string
  used_for: string
  /** The heading the row stands under in `THIRD_PARTY.md`. */
  section: string
}

/** What the About screen shows; the list was read from `THIRD_PARTY.md` when the app was built. */
export interface AboutInfo {
  version: string
  licence: string
  third_party: ThirdParty[]
}

export function aboutInfo(): Promise<AboutInfo> {
  return invoke<AboutInfo>('about_info')
}

/** One row of the opt-in "what was sent" log. */
export interface SentEntry {
  id: number
  at_ms: number
  provider: string
  endpoint: string
  feature: string
  model: string
  sent_text: string
  bytes: number
}

export function sentLogList(): Promise<SentEntry[]> {
  return invoke<SentEntry[]>('sent_log_list')
}

export function sentLogClear(): Promise<void> {
  return invoke<void>('sent_log_clear')
}

export function cacheClear(): Promise<void> {
  return invoke<void>('cache_clear')
}

/** Pause Redpen (every hotkey let go of) or resume. */
export function appPause(paused: boolean): Promise<void> {
  return invoke<void>('app_pause', { paused })
}

// The personal dictionary (module 08).

/** One word of the personal dictionary and the day (`YYYY-MM-DD`) it was added. */
export interface DictionaryEntry {
  term: string
  added: string
}

/** What an import did, and the sentence that says so ("Added 3 words, skipped 2."). */
export interface ImportReport {
  added: number
  skipped: number
  message: string
}

export function dictionaryList(): Promise<DictionaryEntry[]> {
  return invoke<DictionaryEntry[]>('dictionary_list')
}

/** Adds one word; resolves to the new list. Refused with `Duplicate`, `Empty` or `NotOneWord`. */
export function dictionaryAdd(term: string): Promise<DictionaryEntry[]> {
  return invoke<DictionaryEntry[]>('dictionary_add', { term })
}

/** Removes one word; resolves to the new list. */
export function dictionaryRemove(term: string): Promise<DictionaryEntry[]> {
  return invoke<DictionaryEntry[]>('dictionary_remove', { term })
}

/** Adds the words of `text`, one per line; duplicates and lines that are not one word are skipped. */
export function dictionaryImport(text: string): Promise<ImportReport> {
  return invoke<ImportReport>('dictionary_import', { text })
}

/** The dictionary as text: one word per line, sorted. */
export function dictionaryExport(): Promise<string> {
  return invoke<string>('dictionary_export')
}

export type SettingsTab = 'general' | 'providers' | 'privacy' | 'dictionary' | 'about'
/** A section of Providers a button can open at; `search` is Web search (module 09). */
export type ProvidersSection = 'publik' | 'own_key' | 'local' | 'search'

/** Opens Settings at a tab and, on Providers, a section. */
export function openSettings(tab: SettingsTab, section?: ProvidersSection): Promise<void> {
  return invoke<void>('open_settings', section === undefined ? { tab } : { tab, section })
}

/** The welcome window's Close. */
export function welcomeDone(): Promise<void> {
  return invoke<void>('welcome_done')
}

// The plagiarism check (module 09). The interface names a result by its id and never passes an
// address: Open and Copy link are the shell's.

/** Which web search a check used. */
export type SearchKind = 'publik' | 'own_key'
export type PlagiarismLabel = 'found' | 'similar'

/** What happens to one sentence of the selection. */
export type SentenceState =
  | { state: 'search'; query: string }
  | { state: 'too_short' }
  | { state: 'quoted' }
  | { state: 'private_details' }
  | { state: 'not_selected' }

/** One source of a sentence: a search result whose snippet matched. */
export interface PlagiarismSource {
  result_id: string
  url: string
  title: string
  site: string
  age: string | null
  label: PlagiarismLabel
  strength_permille: number
}

/** One sentence of the report; `start` and `end` are UTF-8 byte offsets in the text. */
export interface ReportSentence {
  index: number
  start: number
  end: number
  state: SentenceState
  label: PlagiarismLabel | null
  searched: boolean
  failed: string | null
  sources: PlagiarismSource[]
}

/** Why a check stopped: the message, publik API's one link on a 402, and the one button. */
export interface SearchStop {
  message: string
  link: string | null
  action: 'reconnect' | 'try_again' | null
}

/** What `plagiarism_check` returns. */
export interface PlagiarismReport {
  sentences: ReportSentence[]
  summary: string
  not_checked: string[]
  provider: SearchKind
  provider_line: string
  searches: number
  charge_micros: number | null
  stopped_after: number | null
  stop: SearchStop | null
  /** On publik API, the use line after the check. */
  use_line?: string | null
  /** On publik API, the claim state, which names a 402's one link. */
  claim_state?: ClaimState | null
  /** When a 402 stopped the check: its plan offer. */
  credit?: CreditOffer
  /** Whether Try again has sentences the search provider failed on. */
  can_retry_failed?: boolean
  /** The citation style remembered from the last Copy citation. */
  citation_style?: CitationStyle
}

/** The search consent's strings: the disclosure with no publik credential, the cost line with one. */
export interface SearchConsentInfo {
  title: string
  data_path: string
  disclosure: string | null
  cost_line: string | null
}

/** The `plagiarism_progress` payload. */
export interface PlagiarismProgress {
  session_id: string
  done: number
  total: number
  provider: SearchKind
}

/** Runs the plagiarism check of the session's text: at most eight searches. */
export function plagiarismCheck(sessionId: string): Promise<PlagiarismReport> {
  return invoke<PlagiarismReport>('plagiarism_check', { session_id: sessionId })
}

/** Try again for the sentences the search provider failed on, and only those. */
export function plagiarismRetryFailed(sessionId: string): Promise<PlagiarismReport> {
  return invoke<PlagiarismReport>('plagiarism_retry_failed', { session_id: sessionId })
}

/** Cancel: no further search is sent; the running check answers with what finished. */
export function plagiarismCancel(sessionId: string): Promise<void> {
  return invoke<void>('plagiarism_cancel', { session_id: sessionId })
}

export function searchConsentInfo(): Promise<SearchConsentInfo> {
  return invoke<SearchConsentInfo>('search_consent_info')
}

/**
 * The search consent's choice. `publik` makes publik API the web search and resolves to the
 * outcome of setting this computer up when it had no credential yet (else `null`); `own_key`
 * opens Settings → Providers → Web search.
 */
export function searchChoose(choice: SearchKind): Promise<ConnectOutcome | null> {
  return invoke<ConnectOutcome | null>('search_choose', { choice })
}

/** Puts the citation of a result on the clipboard and remembers the style. */
export function copyCitation(
  sessionId: string,
  resultId: string,
  style: CitationStyle,
): Promise<void> {
  return invoke<void>('copy_citation', { session_id: sessionId, result_id: resultId, style })
}

/** Puts a result's address on the clipboard. */
export function copyLink(sessionId: string, resultId: string): Promise<void> {
  return invoke<void>('copy_link', { session_id: sessionId, result_id: resultId })
}

/** Opens a result in the system browser. Redpen itself never requests the page. */
export function openResult(sessionId: string, resultId: string): Promise<void> {
  return invoke<void>('open_result', { session_id: sessionId, result_id: resultId })
}
