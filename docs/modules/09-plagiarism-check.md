# 09: Plagiarism check

## Goal

Select text anywhere, press **Plagiarism check**, and see which sentences already appear on the web,
with the sources and a citation ready to copy. Redpen searches at most eight short phrases from the
selection, through publik API web search (one cent a search) or the user's own Brave Search API key,
compares the phrases with the search result snippets on this computer, and never opens a result
page. Nothing is searched until the user presses the button.

## Depends on

03 (the `search` helper and its errors), 04 (the redaction detector), 06 (popup, Settings, consent).

## Scope

1. **Limits.** At least 40 words: "Select at least 40 words for a plagiarism check (this selection has
   23)." At most 1,500 words: "Select at most 1,500 words for a plagiarism check (this selection has
   1,812)." Neither sends anything.
2. **Sentences.** UAX #29 sentence boundaries (`unicode-segmentation`); words are UAX #29 words that
   contain a letter or digit. A sentence is **eligible** when it has at least 8 words and is not
   quoted. A sentence is **quoted** when at least 80% of its words lie between a pair of quotation
   marks (`"…"`, `“…”`, `«…»`); it is reported as "Quoted, not checked".
3. **The phrase for a sentence.** Window length L = min(12, words in the sentence). Every window of L
   consecutive words is a candidate, except a window that overlaps a span of the redaction detector:
   `redact::find_spans(text) -> Vec<Range<usize>>`, the byte ranges of everything module 04's
   `redact()` would replace (emails, phone numbers, IBANs, card-shaped and other runs of 8 or more
   digits), with the same patterns; this module adds the function to `rewrite/redact.rs` and makes
   `redact()` use it, so the two can never disagree.
   Score = the number of words of 6 or more characters. The highest score wins; ties go to the
   earliest window. A sentence with no candidate is reported as "Not checked: contains private
   details". The query is the window's words as written, joined by single spaces, inside double
   quotes (an exact-phrase search); if it is over 400 characters, words are dropped from its end
   until it fits.
4. **Which sentences.** Take the n sentences whose state is `Search` (eligible and with a phrase;
   `TooShort`, `Quoted` and `PrivateDetails` sentences are set aside first), in text order: all of
   them if n ≤ 8; otherwise the ones at indices round(i × (n − 1) / 7) for i = 0 to 7, so the eight
   are spread across the text, and the others become `NotSelected`. The report says how many were
   not searched: "15 sentences not checked (a check searches 8)". If n is 0, nothing is sent and the
   report says "No sentence could be checked." with the reasons of 2 and 3.
5. **Searching.** One search per phrase, in text order, `count` 5, through `SearchProvider` (below).
   Cached results (key in Design notes) are used without a request. **Cancel** stops sending further
   searches; finished ones are kept.
6. **Matching, on this computer.** Normalise query and snippet alike: NFKC, lower case, curly quotes
   and apostrophes made straight, HTML tags removed and `&amp; &lt; &gt; &quot; &#39;` decoded, then
   words as in 2. Strength = shared word 3-grams ÷ the query's word 3-grams. **Found on the web** at
   0.6 or more, **Similar text** at 0.3 or more, otherwise the result is not shown. A sentence takes
   the label of its strongest result; its results are listed by strength, then by search order.
7. **Report** (popup result view): the text with each searched sentence marked (Found: red underline,
   Similar: amber underline, nothing found: none), the summary line "Found on the web: 2 of 8 checked
   sentences · Similar text: 1", the not-checked lines of 2, 3 and 4, and for the selected sentence
   its sources: title, site, date when known, the label, **Open** (system browser), **Copy link**,
   **Copy citation** with a style menu (APA 7, MLA 9, Chicago 18; remembered). Below the list, always:
   "Redpen compares your text with search result snippets and does not open the pages. A match means
   the words appear on the web, not that they were copied. Check a citation against the page before
   you use it."
8. **Citations**, plain text, built from the result's `title`, its `site` with a leading `www.`
   removed, its `url`, the **published date** (only when `age` is an ISO date `YYYY-MM-DD`; otherwise
   there is none) and the **access date** (today, from `Clock`). Date forms: long `September 30,
   2026`; APA `2026, September 30`; MLA `30 Sept. 2026` (MLA abbreviates every month except May,
   June and July: Jan., Feb., Mar., Apr., Aug., Sept., Oct., Nov., Dec.). MLA drops the URL's
   `https://` or `http://`. A title ending in `?` or `!` gets no added full stop. For the result
   `{title: "Coral reefs of the world", site: "www.example.org", url:
   "https://www.example.org/reefs/coral", age: "2026-09-30"}` accessed on 2026-10-26, the six
   strings are exactly:

   | Style | With a published date | Without one |
   |---|---|---|
   | APA 7 | `Coral reefs of the world. (2026, September 30). example.org. https://www.example.org/reefs/coral` | `Coral reefs of the world. (n.d.). example.org. https://www.example.org/reefs/coral` |
   | MLA 9 | `"Coral reefs of the world." example.org, 30 Sept. 2026, www.example.org/reefs/coral. Accessed 26 Oct. 2026.` | `"Coral reefs of the world." example.org, www.example.org/reefs/coral. Accessed 26 Oct. 2026.` |
   | Chicago 18 | `"Coral reefs of the world." example.org. September 30, 2026. https://www.example.org/reefs/coral.` | `"Coral reefs of the world." example.org. Accessed October 26, 2026. https://www.example.org/reefs/coral.` |

   This module checks each pattern against the style's own guidance (the APA Style website, the MLA
   Handbook's public pages, the Chicago Manual of Style Online quick guide) and records the pages and
   dates in Design notes before the golden files are written; a correction there changes this table
   in the same commit.
9. **Search providers** (`providers.search` in `settings.json`: `null` | `publik` | `own_key`):
   - **publik API**: `publik::search` from module 03, `POST {base_url}/search`.
   - **Your own key**: a Brave Search API key, saved in `secrets.json` as `search_key`. Settings label:
     "Brave Search API key (for plagiarism checking)". Request: `GET
     https://api.search.brave.com/res/v1/web/search?q=<q>&count=5` with `X-Subscription-Token` and
     `Accept: application/json` (this is the vendor's documented form; check it against Brave's API
     documentation before implementing and record any change in Design notes). Each result in
     `web.results` maps to `{url, title, snippet: description, site: meta_url.hostname, age: the date
     part of page_age}`. Retries: twice on timeout, 429 and 5xx, after 0.5 s and 1 s. **Test** in
     Settings sends one search for `redpen` with `count` 1 and shows "Works." or the error.
   - Resolution (contract §6a): a saved own search key always comes first (saving one sets
     `providers.search` to `own_key`; clearing it sets it back to `null`); otherwise publik API when
     `providers.search` is `publik` and a credential exists; otherwise the search consent of 10. A
     local model cannot search: if the consent is cancelled, the check shows "Plagiarism checks need
     publik API or a Brave Search API key (Settings → Providers)." and nothing is sent.
10. **Consent**, on a press of Plagiarism check with no own search key saved and `providers.search`
    unset (`plagiarism_check` answers `NeedsSearchConsent`): the popup state `search-consent`
    (module 06's reducer gains it) renders `search_consent_info()`: title "Choose how Redpen searches
    the web"; data-path sentence "A plagiarism check sends up to eight short phrases from the text you
    selected, each at most twelve words, to a web search, and nothing else. It runs only when you
    press Plagiarism check."; with no Publik credential yet, `publik::DISCLOSURE` verbatim and the
    buttons **Continue with publik API**, **Use my own search key**, **Cancel**; with a credential,
    the cost line "publik API charges one cent a search, at most $0.08 a check." and **Use publik
    API**, **Use my own search key**, **Cancel**. `search_choose("publik")` provisions if needed
    (module 03's `publik_connect`) and sets `providers.search`; "Use my own search key" opens
    Settings → Providers → Web search. At $0.00 the pending check is not sent and module 06's
    first-run card shows with Try again, its alternatives reading **Use my own search key** instead of
    the own key and local model buttons.
11. **Money.** The button's tooltip says "Up to 8 searches · up to $0.08 with publik API". The footer
    after a check: "Searched with publik API · 8 searches · $0.08 · $3.04 of publik balance" (the
    charge summed from `charge_micros`, $0.00 when every result came from the cache) or "Searched with
    your Brave Search API key · 8 searches". `usage_daily` counts each search under feature
    `plagiarism` (this module adds `Feature::Plagiarism` to module 02's enum; it has no tier). Eight
    searches stay under the contract's ten-call batch confirmation.
12. **Errors**, per search, never retried automatically on publik API. "Stopping" keeps the finished
    results, sends nothing more, fills `PlagiarismReport.stop` with the message (and the one link,
    where there is one) and labels the report "Stopped after N of 8 searches", N being the searches
    that finished:
    - publik 402: stop with `error.message`, exactly one link (`error.top_up_url`) and "or use your
      own search key in Settings".
    - publik 502 or 504 (`ProviderFailed`): mark that sentence "The search provider failed for this
      sentence; nothing was charged." and go on with the rest; the report offers **Try again** for the
      failed sentences only.
    - publik 401 and 403 `install_revoked`: stop with "publik API disconnected this computer." and
      **Reconnect**; 429: stop with `error.message`; 503: stop with "publik API is busy; try again in
      a moment"; other codes: stop with "publik API <code>: <error.message>"; timeout (30 s): stop
      with "publik API did not answer within 30 seconds. Try again."
    - Brave 401 or 403: stop with "Brave Search did not accept the key. Check it in Settings →
      Providers."; 429 and 5xx after the retries, and other codes: stop with "Brave Search answered
      <code>. Try again later."; timeout: stop with "Brave Search did not answer within 30 seconds."
    - Offline: stop with "No connection. A plagiarism check needs a connection; checking still
      works."
13. **Privacy.** Only the query phrases leave the computer. No result page is fetched; **Open** hands
    the URL to the system browser. The sent log (when on) records each query with endpoint `/search`.
    Logs never contain a query, a result URL or the key.
14. The paid gate `scripts/gates eval-plagiarism` (docs/TESTING.md §4) over the corpus in
    `tests/cases/09-plagiarism-check/corpus/`; the maintainer runs it once (at most $0.80) and the
    thresholds are confirmed or set from that run.
15. The CLI gains `redpen plagiarism (--plan-only | --provider fake|publik-env|own-key-env
    [--recording R]) [--style S] FILE`: `--plan-only` prints the plan (sentences, phrases, skips) and
    sends nothing; with a provider it prints the plan and the report as JSON. `publik-env` reads
    `PUBLIK_API_KEY` and `PUBLIK_API_BASE_URL`; `own-key-env` reads `REDPEN_SEARCH_KEY`.

## Files

- `crates/redpen-core/src/plagiarism/{mod.rs, sentences.rs, phrase.rs, select.rs, matching.rs,
  cite.rs, report.rs}`, `crates/redpen-core/src/provider/search.rs` (`SearchProvider`, the Brave
  client, cache), `crates/redpen-core/src/flow/plagiarism.rs`
- `app/src/windows/Plagiarism.tsx`, `app/src/components/{Sources.tsx, CitationMenu.tsx}`,
  `app/src/state/plagiarism.ts`; Settings → Providers gains the Web search section
- `app/src-tauri/src/commands/plagiarism.rs`
- `crates/redpen-cli/src/plagiarism.rs`
- `SECURITY.md` (the search requests), `docs/HANDBOOK.md` (the plagiarism chapter)
- Tests: `crates/redpen-core/tests/09_plagiarism.rs`, `app/src/state/09-plagiarism.test.ts`, golden
  cases in `tests/cases/09-plagiarism-check/`

## Interfaces

```rust
pub struct SearchResult { pub url: String, pub title: String, pub snippet: String,
                          pub site: String, pub age: Option<String> }
pub struct SearchOutcome { pub results: Vec<SearchResult>, pub charge_micros: Option<u64>,
                           pub from_cache: bool }
pub trait SearchProvider { async fn search(&self, q: &str, count: u8) -> Result<SearchOutcome, SearchError>; }
pub enum SearchError { NeedsCredit { message: String, top_up_url: Option<String> },
                       ProviderFailed, Disconnected, RateLimited(String), Busy, Timeout, Offline,
                       Other { code: u16, message: String } }

pub struct PlagiarismPlan { pub sentences: Vec<PlannedSentence>, pub not_searched: usize }
pub enum SentenceState { Search { query: String }, TooShort, Quoted, PrivateDetails, NotSelected }
pub fn find_spans(text: &str) -> Vec<std::ops::Range<usize>>;                 // in rewrite/redact.rs
pub fn plan(text: &str) -> Result<PlagiarismPlan, PlagiarismError>;           // TooFew, TooMany
pub fn strength(query: &str, snippet: &str) -> f32;
pub enum CitationStyle { Apa7, Mla9, Chicago18 }
pub fn cite(r: &SearchResult, style: CitationStyle, accessed: Date) -> String;
pub struct SearchStop { pub message: String, pub link: Option<String>,
                        pub action: Option<StopAction> }                     // Reconnect | TryAgain
```

Tauri: `plagiarism_check {session_id}` → `PlagiarismReport {sentences[], summary, provider_line,
charge_micros?, stopped_after?, stop?: SearchStop}`, or before any search the errors
`PlagiarismError` (`TooFew`, `TooMany`), `NeedsSearchConsent` and `NeedsSearchProvider`;
`search_consent_info` → `SearchConsentInfo {title, data_path, disclosure?, cost_line?}`;
`search_choose("publik" | "own_key")`; `plagiarism_retry_failed {session_id}`; `copy_citation
{session_id, result_id, style}`; `search_key_save` / `search_key_clear`; `set_providers` gains
`search`; `provider_test("search_key")`. Popup key 7 runs the check.

## Out of scope

- Fetching or reading result pages; scraping a search engine's result pages as a keyless fallback;
  checking against private databases, journals or a document store; an overall "percent original"
  score; AI-writing detection.

## Design notes

- Decided: snippets only. Exact-phrase search already finds the page; reading it would mean a second
  network request per result and parsing arbitrary HTML.
- Decided: the cache key is SHA-256 of the canonical `{"provider", "model": "search", "prompt":
  "search", "prompt_version": 1, "input": {"q", "count"}}`, stored in `ai_cache` with the same
  expiry as rewrites (at most 7 days; 0 keeps it in memory only).
- Before implementing: fetch `https://publikhq.com/skills/search.md` raw with `curl` again, record
  changes here, and ask the maintainer to run `scripts/publik-proof --search` once (one cent).
- Sources read on 2026-12-02:
  - `https://publikhq.com/skills/search.md`, raw: unchanged for this module. `POST /search` with
    `{"q", "count"}` (`q` up to 400 characters, `count` 1 to 20), results of `url`, `title`,
    `snippet`, `site`, `age`, "one published price per search, whatever `count` is",
    `charge_micros` 10000 in its example, 402 with `error.message` and `error.top_up_url`, 502 and
    504 uncharged, the user's own search key first. `/pricing` shows no search price in its raw
    page, so the cent is the search page's example; the cost lines of this module say "one cent a
    search" and the footer always shows the charge the answers carried.
  - Brave's Web Search API documentation: the request is as Scope 9 gives it (`GET
    https://api.search.brave.com/res/v1/web/search`, `q`, `count` up to 20, the key in
    `X-Subscription-Token`), and `web.results[]` carries `url`, `title`, `description`,
    `page_age` and `meta_url.hostname`.
  - Citation guidance: the MLA Style Center's page on access dates shows the pattern of Scope 8
    (title in quotation marks, the site, the address without `https://`, then "Accessed 25 Oct.
    2015."). The APA Style page of web page examples and the Chicago Manual's citation quick
    guide could not be read on this date (the first serves no text to a plain request, the
    second asks for a sign-in), so the APA and Chicago rows of the table stand as written at
    planning and are on the maintainer's list to compare with the guides; a correction changes
    the table and the golden files in one commit.
  - Citation guidance, compared on 2026-12-05. **APA 7**: the APA Style pages "Missing Reference
    Information" (with no author and no date, "Title. (n.d.). Source."), "Elements of Reference
    List Entries" ("Include a retrieval date only if the work is unarchived and designed to change
    over time. Most references do not include retrieval dates."; a title ending in a question mark
    or exclamation point keeps that mark in place of the full stop) and "Webpage on a Website
    References", read in the Internet Archive's copies of October and November 2026 because the
    live site refuses automated requests. The dated row stands; the undated row loses "Retrieved
    October 26, 2026, from", because a missing date does not call for a retrieval date. **Chicago
    18**: the quick guide still asks for a sign-in, so library guides citing the 18th edition's
    14.103 to 14.105 and 13.15 were read (Douglas College, Oberlin College, Purdue OWL). They match
    the rows on the date (a publication date when there is one, else "Accessed" and the access
    date before the URL) and on the full stop after the URL. A bibliography entry goes under a
    named owner or sponsor, and the title comes first when there is none; a site known only by its
    address names no owner, so the title now comes first and the address stands for the site's
    name, as in APA and MLA. The table, the APA and Chicago t08 golden cases and the tests changed
    together.
  - The maintainer's one-cent `scripts/publik-proof --search` run needs the app token and is
    left for the listing step; this module is built and tested on recorded and fake answers.
- Decided before implementation, so the core, the shell, the interface and their tests agree:
  - **Dependency**: `unicode-normalization` 0.1 (MIT OR Apache-2.0) becomes a direct dependency of
    `redpen-core` for NFKC; it is already in the build through other crates.
    `unicode-segmentation`, `sha2` and `regex` are there already.
  - **Where things are**: the redaction detector is `crates/redpen-core/src/redact.rs` (Scope 3
    names it under `rewrite/`); `find_spans` goes there, public as `redpen_core::redact::find_spans`.
    `CitationStyle` is the existing `store::settings::CitationStyle` (`apa7`, `mla9`,
    `chicago18`), re-exported from `redpen_core::plagiarism`.
  - **The plan**, in `redpen_core::plagiarism`:
    ```rust
    pub struct PlannedSentence { pub index: usize,          // among all sentences, from 0
                                 pub start: usize, pub end: usize,  // byte offsets in the text
                                 pub words: usize, pub state: SentenceState }
    // SentenceState serialises with a "state" tag in snake case:
    //   {"state":"search","query":"\"…\""} | {"state":"too_short"} | {"state":"quoted"}
    //   | {"state":"private_details"} | {"state":"not_selected"}
    pub enum PlagiarismError { TooFew { words: usize }, TooMany { words: usize } }  // kinds TooFew, TooMany
    pub const MIN_WORDS: usize = 40;  pub const MAX_WORDS: usize = 1500;
    pub const MAX_SEARCHES: usize = 8;  pub const PHRASE_WORDS: usize = 12;  pub const RESULTS_PER_SEARCH: u8 = 5;
    ```
    Counts in messages use thousands separators (`1,500`, `1,812`). `not_searched` counts the
    `NotSelected` sentences. `round` in Scope 4 is to the nearest integer, halves up, computed in
    integers: `(2·i·(n−1) + 7) / 14`.
  - **Strength in integers.** `strength(query, snippet) -> f32` is as Scope 6 says; reports and
    golden files carry `strength_permille = shared · 1000 / total` (integer division), and the
    labels are decided on it: Found at 600 or more, Similar at 300 or more. A query with fewer
    than three words has no 3-gram and strength 0.
  - **Dates**: `plagiarism::cite::Date { year: i32, month: u32, day: u32 }` with
    `Date::parse("2026-10-26") -> Option<Date>`; `cite(r, style, accessed)` takes one. The access
    date is the local day of the injected clock (`store::db::local_day`).
  - **Search providers** (`redpen_core::provider::search`): `#[async_trait] pub trait
    SearchProvider: Send + Sync { async fn search(&self, q: &str, count: u8) ->
    Result<SearchOutcome, SearchError>; fn kind(&self) -> SearchKind; }` with `SearchKind { Publik,
    OwnKey }` (`"publik"`, `"own_key"`). `BraveSearch` (the own key; retries per Scope 9 through
    the injected sleeper) and `PublikSearch` (base URL and key; never retried) are both in the
    core, so the command line and the core's tests reach them; one core function builds the
    publik request, and the app's `publik::search` uses the same one. `SearchError` gains
    `KeyRefused` ("Brave Search did not accept the key. Check it in Settings → Providers.") and
    `Brave { code: u16 }` ("Brave Search answered {code}. Try again later."); a Brave timeout is
    `Timeout` shown as "Brave Search did not answer within 30 seconds." through
    `SearchError::message_for(kind: SearchKind)`. Existing variants and their messages are
    unchanged.
  - **Which provider** is a pure function: `resolve_search(choice: Option<SearchChoice>,
    has_search_key: bool, has_publik_credential: bool) -> SearchRoute { OwnKey, Publik,
    NeedsConsent }` (Scope 9's order).
  - **The cache**: `provider` in the key is `"publik"` or `"own_key"`; a cached answer has
    `from_cache: true` and `charge_micros: None`. A failed search caches nothing.
  - **The report**, as the popup and the command line receive it:
    ```rust
    pub struct PlagiarismReport {
        pub sentences: Vec<ReportSentence>,
        pub summary: String,              // "Found on the web: 2 of 8 checked sentences · Similar text: 1"
        pub not_checked: Vec<String>,     // the lines of Scope 2, 3 and 4, in that order, each only when its count is above 0
        pub provider: SearchKind,
        pub provider_line: String,        // the footer of Scope 11
        pub searches: u32,                // searches that finished, cached ones included
        pub charge_micros: Option<u64>,   // publik API only: the sum; Some(0) when all came from the cache
        pub stopped_after: Option<u32>,
        pub stop: Option<SearchStop>,
    }
    pub struct ReportSentence { pub index: usize, pub start: usize, pub end: usize,
        pub state: SentenceState,
        pub label: Option<Label>,         // "found" | "similar"; None when nothing matched or not searched
        pub searched: bool,
        pub failed: Option<String>,       // the ProviderFailed sentence, for that sentence only
        pub sources: Vec<Source> }
    pub struct Source { pub result_id: String,   // "p1", "p2", … in the order they are listed
        pub url: String, pub title: String, pub site: String, pub age: Option<String>,
        pub label: Label, pub strength_permille: u32 }
    ```
    The not-checked lines: "3 sentences too short to check (fewer than 8 words)", "2 sentences
    quoted, not checked", "1 sentence not checked: contains private details", "15 sentences not
    checked (a check searches 8)"; `sentence` in the singular for a count of one. With a stop,
    `summary` is "Stopped after N of M searches" followed by " · " and the usual summary over the
    searches that finished, M being the searches planned. `SearchStop.action` serialises as
    `"reconnect"` or `"try_again"`; the 402 stop's message is publik's own followed by " Or use
    your own search key in Settings."
  - **The check** is `redpen_core::flow::plagiarism::run(text, provider, cache and usage through
    the existing stores, clock, progress, cancel) -> Result<PlagiarismReport, PlagiarismError>`;
    its exact arguments are the implementation's, and the tests reach it through one helper so a
    name changes one line. `Sessions` gains `plagiarism_check` and `plagiarism_retry_failed`
    over a session's text. Progress is `(done, total)` after each search; cancelling is checked
    before each search is sent.
  - **Commands and events**: as Interfaces lists them, plus `plagiarism_cancel {session_id}`
    and the event `plagiarism_progress` with `{session_id, done, total}`. `copy_citation
    {session_id, result_id, style}` puts the citation on the clipboard and remembers the style
    (`plagiarism.citation_style`). **Open** goes through `open_result {session_id, result_id}`:
    the shell opens the URL of a result it holds, so the interface never passes a URL.
  - **The interface state** (`app/src/state/plagiarism.ts`), a pure reducer like the popup's:
    ```ts
    type PlagiarismState =
      | { phase: 'idle' }
      | { phase: 'searching'; done: number; total: number; provider: 'publik' | 'own_key' }
      | { phase: 'report'; report: PlagiarismReport; selected?: number }
      | { phase: 'error'; error: UiError }
    function progressLine(s): string  // "Searching 3 of 8… (publik API)" | "Searching 3 of 8… (your Brave Search API key)"
    ```
    The popup's reducer gains the view `search-consent` and key `7` (the check view, not while
    typing an instruction), whose effect is `{ call: 'plagiarism_check'; args: { session_id } }`.
  - **The command line** prints one JSON object: `{"plan": PlagiarismPlan}` with `--plan-only`,
    `{"plan": …, "report": …}` with a provider, and with `--style S --accessed YYYY-MM-DD` each
    source also carries `citation`. `TooFew` and `TooMany` print `{"error": {"kind", "message"}}`
    and exit 1. `--provider fake --recording R` answers from a recording and fails on any
    request it does not hold.
  - **The paid gate** `eval-plagiarism` states its cost (at most $0.80, 80 searches), asks `y/N`
    and sends nothing on anything but `y`, as `eval-rewrite` does; its scaled-down version in the
    normal suite runs on recordings.
- Decided during implementation:
  - **Sentence spans.** A sentence's `start` and `end` are the UAX #29 piece without the white
    space at either end, so the underline never runs under the space between two sentences. A
    piece with no word (a line of dashes) is not a sentence and has no index. A sentence under
    8 words is `TooShort` whether or not it is quoted. Quotation marks pair inside one
    sentence only; an opening mark with no closing mark quotes nothing. The 80% is compared in
    integers (`inside × 100 ≥ 80 × words`).
  - **Phrase.** A word's length is counted in characters (Unicode scalar values). A window
    overlaps a redaction span when the bytes from its first word's start to its last word's end
    intersect it, so a span lying between two of its words counts too.
  - **Strength** is containment over distinct 3-grams (Broder 1997): a 3-gram the query repeats
    counts once on both sides of the division. HTML tags are removed (not replaced by a space)
    and the five entities decoded in one pass, before NFKC and lower-casing.
  - **`PlagiarismError`** serialises as `{"kind", "message"}`; the word count is in the message.
  - **Brave request.** `q` is percent-encoded byte by byte, everything but the unreserved
    characters of RFC 3986 (letters, digits, `-`, `.`, `_`, `~`) as `%XX` in upper-case hex, so
    a space is `%20` and a double quote `%22`: `…/web/search?q=%22largest%20coral%22&count=5`.
    An answer without `web` has no results. `age` is `page_age` up to its `T`. A recorded Brave
    answer keeps each result's `url`, `title`, `snippet` (from `description`), `site` (from
    `meta_url.hostname`) and `age` (from `page_age`) inside `web.results`, and the reader takes
    either spelling.
  - **Errors.** A search answer that is a 2xx but not a search answer stops the check with "The
    search answer could not be used." A stop's `action` is `try_again` for 503 and for a
    timeout, `reconnect` for a disconnected computer, and absent otherwise. Cancel is reported
    like a stop without a message: `stopped_after` is set, `stop` is absent, and the summary
    starts "Stopped after N of M searches". A sentence the search provider failed on counts
    neither as searched nor as a stop.
  - **`retry_failed`** searches only the sentences whose `failed` is set and numbers the
    sources again from `p1`. A second whole check after a stop is also cheap: finished searches
    come from the cache.
  - **The store.** The check keeps its cache, usage and sent log through the chat client
    (`AiClient::search_cached`, `search_remember`, `search_sent`, `search_charged`), so
    Settings → Privacy → Clear now and the hourly sweep cover search results too. A search is
    counted in `usage_daily` when it is sent (one call per search, whatever the retries on the
    own key) and logged with model `search`.
  - **Order in `plagiarism_check`**: the limits (`TooFew`, `TooMany`), then the provider
    (`NeedsSearchConsent`), then the check. `NeedsSearchConsent` carries the consent's strings
    as `consent`; `NeedsSearchProvider` is what the popup shows after Cancel on the consent and
    what `plagiarism_retry_failed` answers when no search is set up.
  - **The report in the app** adds, beside the report's own fields: `balance_line` and
    `claim_state` (publik API only; the balance also ends `provider_line`), `can_retry_failed`
    and `citation_style` (the remembered style). `plagiarism_progress` also carries `provider`.
  - **Commands added to the list above**: `copy_link {session_id, result_id}` (Copy link goes
    through the shell like Open, so the window never handles an address).
    `search_choose("publik")` answers the first-run card when it has just set this computer up
    and nothing otherwise; it sets Web search only, never the AI provider, and provisions again
    after publik API disconnected this computer (Reconnect). `search_choose("own_key")` opens
    Settings → Providers → Web search, which the popup also reaches through `open_settings`
    with the section `search`.
  - **The popup.** Key 7 and the button move to the view `plagiarism`; the consent is the view
    `search-consent`; module 06's first-run card carries `pending: 'plagiarism'` for a check
    that was not sent, and its Try again sends it. Leaving the plagiarism view cancels a
    running check. The plagiarism reducer's events are `started`, `progress`, `report`,
    `failed`, `cancel`, `select` and `reset`.
  - **Settings → Providers → Web search** shows which search a check uses, the field "Brave
    Search API key (for plagiarism checking)" with Save, Test and Remove, and, when publik API
    is set up and no key is saved, a button to use publik API. It never provisions: setting
    publik API up needs the consent, which the popup (or the AI provider choice above it)
    shows.
  - **The command line.** The file is `crates/redpen-cli/src/cmd/plagiarism.rs`, beside the
    other subcommands. `--provider fake` answers as publik API (`POST /search`, `provider`
    `"publik"`), and a request its recording does not hold ends the run with exit code 3 after
    the report is printed. The footer has no balance part there. `--accessed` defaults to
    today.
  - **The gate's corpus** is `tests/cases/09-plagiarism-check/corpus/essays.jsonl`, one essay a
    line: `{"id", "sentences": [{"text", "copied": true|false}]}`; the essay checked is its
    sentences joined by single spaces. `redpen eval-plagiarism` counts, among the sentences
    that were searched, the copied ones labelled Found or Similar (at least 80%) and the
    original ones labelled at all (at most 10%), in integers. It holds ten essays of eight
    sentences, four quoted and four written for the repository, each quoting one work: nine
    Project Gutenberg texts and the National Archives' transcription of the Constitution of
    the United States, all named in `corpus/README.md`. Every sentence is searchable, so the
    run is exactly 80 searches; a test in the normal suite reads the file and plans each essay
    (ten essays, each within a check's limits, at most eight searches each) and sends nothing.

## Acceptance tests

Golden cases in `tests/cases/09-plagiarism-check/` (input text, recorded searches, expected plan and
report); flow tests with `FakeCapture` and `FakeTransport`; Vitest for the view.

1. 23 words → `TooFew` with the message; 1,812 words → `TooMany`; neither makes a request.
2. Sentences of 5, 8 and 20 words → `TooShort`, `Search`, `Search`; a sentence 90% inside “…” →
   `Quoted`.
3. Phrase choice golden: a 20-word sentence gives the expected 12-word window; a window containing
   `ana@example.com` is never chosen; a sentence where every window holds a 9-digit number →
   `PrivateDetails`.
4. 23 eligible sentences → searched indices [0, 3, 6, 9, 13, 16, 19, 22] and "15 sentences not
   checked (a check searches 8)".
5. Request on publik API: exactly `POST /search`, body `{"q":"\"…\"","count":5}`, the key only in
   `Authorization`; on the own key: the Brave URL with `q` and `count`, the key only in
   `X-Subscription-Token`.
6. `strength`: identical text → 1.0; a snippet sharing 6 consecutive words of a 10-word query →
   0.5 (Similar text); `<strong>`-wrapped words and `&amp;` match as plain text.
7. A recorded run with two Found and one Similar → summary "Found on the web: 2 of 8 checked
   sentences · Similar text: 1" and the expected marks.
8. Citations: the six strings of scope 8 exactly; with the title `Are reefs dying?` no full stop is
   added after it in any style; an access date in March gives `Mar.` in MLA and `March` in
   Chicago (APA gives no access date).
9. 402 on the third search: two searches made before it, none after; "Stopped after 2 of 8 searches";
   exactly one link; nothing cached for the third.
10. 502 on the fourth search: the other seven run; the fourth shows "nothing was charged"; Try again
    sends only the fourth; no automatic retry.
11. A second identical check sends no request and its footer shows $0.00.
12. A saved own search key → the Brave request, never `/search`, even with a Publik credential and
    `providers.search` = `publik`; a Brave 429 is retried twice, a publik 429 never.
13. Only Local chosen, no search key and `providers.search` unset → `NeedsSearchConsent`; Cancel →
    the "need publik API or a Brave Search API key" message; zero requests throughout.
14. Across a whole scripted check the fake transport sees only search requests: no result URL is
    ever requested.
15. With the sent log on, each query is logged with endpoint `/search`; the `tracing` output holds no
    query text, result URL or key.
16. Consent: first press with `providers.search` unset and no search key shows the search consent
    strings exactly, with `DISCLOSURE` when there is no credential and the cost line when there is;
    with no credential and `balance_micros: 0` after Continue, the check is not sent and the
    first-run card shows with **Use my own search key** and no local-model button.
17. `usage_daily` gains one `plagiarism` call per search and the summed `charge_micros`.
18. Reducer: idle → "Searching 3 of 8… (publik API)" → report; Cancel after three keeps three
    results and sends no fourth.
19. `find_spans` covers exactly what `redact()` replaces on `tests/cases/04-rewrite-engine/redaction.jsonl`.
20. A selection whose every sentence is short, quoted or private → "No sentence could be checked."
    and zero requests; a Brave 401 stops with its message after one request.

## Status

Done (2026-12-03)
