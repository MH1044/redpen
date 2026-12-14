# Security

## Threat model

Redpen is local-first. Checking runs on this computer, and text leaves the machine only inside a
request the user triggered. A release opens with Sign in with publik, Publik's rule for listed
apps (ADR-0011): it needs a publik account and a connection at every start, and what it sends is
listed below; none of it carries text. A build from source without an app token has no sign-in
and is fully useful with no account, key or connection. The things worth protecting, and what
protects them:

| Asset | Protection |
|---|---|
| The text you select | Read only when you press the hotkey; leaves the machine only in the one request you trigger (a rewrite button, Plagiarism check), after redaction of emails, phone numbers, IBANs, card numbers and long digit runs (invariants 1 and 2 of `docs/ARCHITECTURE.md` §7); the rest of the document, the window title and the process name never leave |
| Passwords and secure fields | Password fields, secure input, blocklisted apps (password managers by default) and windows running as administrator are refused before anything is copied and again before anything is typed (invariants 3 and 4) |
| Your clipboard | Saved before every capture and replace and restored after; Redpen's temporary entry is marked to stay out of clipboard history and cloud sync (invariant 5) |
| The publik API key | Minted per install, stored at the publik credential path with mode 0600; never reaches the web view, a log line, the status file, an error or a command result (invariant 6) |
| Your own keys | `secrets.json` in the per-user config folder, mode 0600 on Linux; never in `settings.json` |
| Money | One user action makes at most one attempt per publik API call, never an automatic retry (invariant 9); identical input is served from the cache; a plagiarism check sends at most 8 searches and shows how many it sent (invariant 13); publik use shows as a share of your plan, never as an amount of money |
| What you accept | Every AI answer passes a JSON Schema and the feature's checks before it is shown; a failure shows nothing and inserts nothing (invariant 8) |

Untrusted input is treated as such: every AI response and every search result is validated
before use, and settings written by a newer version are opened read-only. The web view has no
filesystem, shell, dialog or HTTP permission of its own (`app/src-tauri/capabilities/default.json`);
it sends intents to commands, and the core decides what happens. The web view never opens a URL
it made up: the only links it can open are the claim, add-credit and top-up URLs the core holds,
the release page, and a search result's URL that you chose to open, each handed to the system
browser. publik's sign-in page and plan page (the addresses publik sent, `https` only) show in
Redpen's sign-in window, which keeps nothing (incognito), opens no other window, and is in no
capability, so its page can call none of Redpen's commands.

Out of scope: a compromised operating-system account, which can read any local file, and apps
that ignore synthetic keyboard input.

## Every network call the app can make

This is the complete list (`docs/ARCHITECTURE.md` §8). Nothing else contacts the network, and
tests over the fake transport prove that a check-only session makes no request at all, and that a
start sends only the sign-in and usage requests below. Each call
arrives with the module named, and a test reads every address written in the source and fails
when its host is not named in this file.

1. **Chat calls** to the chosen provider (module 04): `POST {publik API | your own key | local}/chat/completions`.
   publik API is `https://publikhq.com/api/v1`, on the host `publikhq.com`; your own key goes
   to the address you enter in Settings, and nowhere else.
2. **Sign in with publik and publik housekeeping** (modules 03 and 11). At every start of a
   release, before any window of its own: `POST /installs` when this computer has no publik
   credential yet (the first start), then one `GET /wallet` with the install key; while you sign
   in, one more `GET /wallet` each time the sign-in window closes, and one more run of both on
   **Retry**. Nothing is retried by itself. `GET /wallet` again when Settings opens while publik
   API is the chosen AI provider, and after a plan page closes. `POST /installs/revoke` on **Sign
   out of publik**. `POST /installs` carries no key; the others carry the key in the
   `Authorization` header only. The sign-in window loads publik's sign-in page itself, from the
   `https` address publik sent. A build without an app token has no sign-in: there,
   `POST /installs` is sent only after consent, and `GET /wallet` at start and when Settings opens
   only while publik API is the chosen AI provider and a credential exists. With
   `PUBLIK_SELF_TEST` set (the built-app check, never in normal use), one `POST /installs` and one
   `GET /wallet` at start, then the app exits.
3. **Usage counting** (module 11), in a release, once you have signed in: `POST
   https://publikhq.com/api/v1/telemetry`, `app_opened` once per start and `active_session`
   every 30 minutes while Redpen runs, with the install key in the `Authorization` header, a
   5-second timeout, and a JSON body of exactly these fields: `v` (1), `app` (`redpen`),
   `install_id` (a random id in the publik folder's `telemetry.json`, shared by every publik app
   on this computer), `event`, `app_version`, `os` (`windows` or `linux`) and `arch` (`x64` or
   `arm64`). No text, no settings, no hostname, no user name. Answers are ignored and nothing is
   retried or shown. It is off when `DO_NOT_TRACK` is set (to anything but empty, `0` or
   `false`), when `PUBLIK_TELEMETRY` is `0`, `false` or `off`, or when Settings → Privacy →
   "Count my use for publik" is off, which writes `"usage": false` into the publik folder's
   `consent.json`, shared by every publik app; off means no request and no `telemetry.json`.
4. **Provider tests** (module 02): your own key's Test makes `GET {base_url}/models`; the local
   model's `GET http://localhost:11434/api/tags`. The local provider never contacts a host other
   than localhost (invariant 12).
5. **Web search** (module 09), only when Plagiarism check or the search key's Test is pressed:
   `POST {publik API}/search`, or `GET https://api.search.brave.com/res/v1/web/search` with your
   own Brave Search API key; at most 8 per check, each a quoted phrase of at most 12 words.
   Opening a result hands its URL to the system browser; Redpen never fetches a result page.
   The publik request is a JSON body of exactly `{"q", "count"}` with the key in the
   `Authorization` header only, sent once and never retried. The Brave request carries the
   phrase and the count in its query string (that is the vendor's interface) and the key in the
   `X-Subscription-Token` header only; it is tried again at most twice, on a timeout, a 429 or a
   5xx. A phrase never overlaps an email, a phone number, an IBAN, a card number or a run of 8
   or more digits (invariant 13), and the Test of the search key searches for the word `redpen`.
   The interface names a result by an id; only the shell holds its address, and hands the
   browser nothing but an `http` or `https` address.
6. **Update check** (module 10): one `GET` of the public releases feed,
   `https://api.github.com/repos/<owner>/redpen/releases/latest` on `api.github.com`, when the
   app starts and every 24 hours after that. It carries exactly two headers, a `User-Agent` of
   `Redpen/<version>` and `Accept: application/vnd.github+json`: no body, no query string, no
   cookie, no key and nothing about you or this computer. It is never sent by a development
   build, and Settings → General → "Check for updates" switches it off. Nothing is downloaded
   and nothing is installed: a newer version only adds one item to the tray menu. A failed
   check shows nothing and is not tried again until the next day.

Opening a claim or top-up link hands the URL to the system browser; the app itself sends nothing.
The tray's "Redpen 0.5.0 is available" hands the browser the release page on `github.com`, and
only an `https` address on that host is accepted from the feed's answer.

Start at sign-in (Settings → General, off until you turn it on) sends nothing: it writes one
per-user entry, in the registry on Windows and in the autostart folder on Linux, and turning it
off removes the entry.

What each feature sends, and what never leaves the machine, is listed feature by feature in
`docs/PUBLIK-INTEGRATION.md` §10, and the consent screen says it in one sentence before the first
AI action, never at launch: signing in at start sends no text and chooses no AI provider.

The provisioning request (`POST /installs`) carries exactly the app token, `app_slug`
(`redpen`), `app_version`, `os` (`windows` or `linux`), `arch`, a random `install_id`,
`disclosure_version` and `dialects` (`["chat_completions"]`), and a `device_name` of `Windows PC`
or `Linux PC`, a generic label, never the hostname. Sign in with publik at start and usage counting
(ADR-0011) are the two calls of items 2 and 3 above, with exactly the fields named there.

## Keys

- The publik API key rides only in the `Authorization` header: never a query string, a command
  line, a log line or a file inside the app data directory.
- The app token in `app/src-tauri/publik-app-token.txt` is public by design: it can only mint
  keys capped to this app. Until the maintainer adds it, the file holds one comment line and the
  build cannot set up publik API.
- The publik credential (`%LOCALAPPDATA%\publik\apps\redpen.json`, `~/.config/publik/apps/redpen.json`
  on Linux, mode 0600) is written only by the publik module; Sign out of publik removes the key
  from it and keeps the install id. `status.json` in the data directory holds the wallet's figures
  and shares, never the key; no window shows an amount of money from it.
- Your own Brave Search API key (Settings → Providers → Web search) is kept in `secrets.json`
  beside your own AI key, rides only in the `X-Subscription-Token` header of a search, and comes
  back to the interface only as "a key is saved".
- Keys never appear in error messages, the status object, events, or anything the interface
  receives. The test suite scans every one of them for a fake key, and a secret header's debug
  output is `***`.
- Logs (`logs/redpen-YYYY-MM-DD.log`, seven days) record event names, durations, sizes in bytes,
  error kinds and HTTP status codes. Never document text, keys, balances, window titles, process
  names or URLs with query strings. A plagiarism check logs how many searches it sent and how
  many came from the cache: never a searched phrase, a result's address or a key.

## Reporting a vulnerability

Use GitHub's private vulnerability reporting on this repository (the Security tab, "Report a
vulnerability"), so the report stays private until a fix is released. Please do not open a public
issue for a security problem.
