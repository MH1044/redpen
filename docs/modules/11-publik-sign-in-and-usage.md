# 11: Sign in with publik and usage counting

## Goal

Redpen follows Publik's rule for listed apps (ADR-0011, superseding ADR-0010): it opens with
**Sign in with publik** before any window of its own, counts its use with Publik's usage telemetry
v1, shows Publik's 402 flow (**Get a plan**, **Use my own key**) inside the app, and shows a
person's publik use only as a share, never as an amount of money. Selected text still leaves only
on an explicit action, after the consent view at the first AI action. After this module the
listing scan finds what it needs in `publik.rs`, and Publik can list Redpen and count its users.

## Depends on

03, 06, 09, 10.

## Scope

1. **The gate at start-up** (`app/src-tauri/src/gate.rs`, new). In a build with an app token and
   outside `--smoke`, before any Redpen window exists and before the check shortcut registers,
   the shell runs the gate:
   1. load the credential, or provision one (`POST /installs`, as module 03 does: same body,
      device label `Windows PC` or `Linux PC`);
   2. read `GET /wallet` with the install key;
   3. `claim_state` `claimed`: the gate passes. Otherwise the gate window shows **Sign in with
      publik**.
   The gate window (label `gate`, Redpen's own page, 420x300, centred, not resizable) shows one of
   the screens of Scope 2. When the gate passes, the gate window closes and start-up continues as
   today: the hidden popup, the full tray menu, the shortcut, the welcome window on the first
   start, the update check. A build without an app token has no gate, sends no usage counting and
   keeps today's note "This build has no publik API app token. Use your own key for now."
   `--smoke` skips the gate (it checks the launch only and exits). `PUBLIK_SELF_TEST` keeps running
   in `main` before `run`, unchanged.
2. **The gate's screens**, exactly:
   | Screen | Title | Body | Buttons |
   |---|---|---|---|
   | `checking` | Sign in with publik | Connecting to publik… | Quit Redpen |
   | `sign_in` | Sign in with publik | Redpen opens once you sign in with publik. The grammar check stays free and runs on this computer. | **Sign in with publik**, Quit Redpen |
   | `signing_in` | Sign in with publik | Finish signing in in the publik window. | Quit Redpen |
   | `unreachable` | Sign in with publik | publik is not reachable. Check your connection. | **Retry**, Quit Redpen |
   | `failed` | Sign in with publik | the error's own message (module 03's mapping) | **Retry**, Quit Redpen |
   A transport error (offline, timeout, TLS) or a 5xx answer on `POST /installs` or `GET /wallet`
   is `unreachable`; any other non-2xx is `failed` with its mapped message. Retry runs the gate
   again from step 1. There is no other way past the gate: no skip, no offline mode. Nothing is
   retried automatically (invariant 9).
3. **The sign-in window** (label `publik-signin`). **Sign in with publik** opens the `embed_url`
   of the latest `GET /wallet` (or, when that answer has none, of the `POST /installs` answer) in
   a separate Redpen window, a child of the gate window, 480x680, centred, titled "Sign in with
   publik": incognito (it keeps nothing), opening no other window (`on_new_window` denies every
   request), navigating only to `https` addresses (plus `http` on a loopback host when the API
   base URL is one, for tests). It is in no capability, so its page can call none of Redpen's
   commands. The gate shows `signing_in` while it is open. When the window reaches an address on
   the `embed_url`'s host whose path starts with `/embed/done`, it closes and the gate reads
   `GET /wallet` again; it is not closed when `GET /wallet` first says `claimed`, because plans can
   still be on screen. When the person closes it, the gate reads `GET /wallet` again too. An
   `embed_url` that is not `https` (or loopback `http` as above) is never opened: the gate shows
   `failed` with "publik sent a sign-in address Redpen can't open. Try again later."
4. **The tray while signed out** shows only **Sign in with publik** (shows the gate window again
   if it was closed) and **Quit Redpen**. Closing the gate window leaves Redpen in the tray with
   that menu. After the gate passes, the tray has today's full menu.
5. **Usage counting** (in `publik.rs`), Publik's telemetry v1 exactly:
   - events: `app_opened` once per launch, right after the gate passes; `active_session` every
     30 minutes while Redpen runs, the first 30 minutes after `app_opened` (an injected
     `Sleeper`, as the update check uses);
   - request: `POST https://publikhq.com/api/v1/telemetry` (`PUBLIK_TELEMETRY_URL` overrides it
     when it is `https`, or `http` on a loopback host), `Content-Type: application/json`,
     `Authorization: Bearer <install key>` (a secret header), a 5-second timeout, through
     `HttpTransport`; every answer is ignored, nothing is retried, nothing is shown to the user;
   - body, exactly these fields and no others: `{"v": 1, "app": "redpen", "install_id": <id>,
     "event": <event>, "app_version": <APP_VERSION, no leading v>, "os": "windows" | "linux",
     "arch": "x64" | "arm64"}`; `arch` is left out on any other architecture;
   - the install id is the `install_id` of `telemetry.json` in the publik folder
     (`%LOCALAPPDATA%\publik\` on Windows, `${XDG_CONFIG_HOME:-~/.config}/publik/` on Linux), shared
     by every publik app: a valid UUID there is used in lower case; a missing file is created as
     `{"install_id": "<new lower-case UUID v4>", "created_at": "<RFC 3339 UTC>"}` (mode 0600 on
     Linux); a file that cannot be read or written gives a new random id for this run only;
   - off when `DO_NOT_TRACK` is set to anything but empty, `0` or `false`; when
     `PUBLIK_TELEMETRY` is `0`, `false` or `off`; or when `consent.json` in the publik folder has
     `"usage": false`. The switch is read before every send, so a change during a run applies to
     the next event. Off means no request and no `telemetry.json` written;
   - `PUBLIK_TELEMETRY_DEBUG=1` prints one line to stderr per attempt:
     `publik-telemetry: <event> -> <status>` (`-> failed` on a transport error).
6. **The listing scan's strings.** `app/src-tauri/src/publik.rs` holds, in code (not in comments):
   the string literals `"/api/v1/installs"` and `"/api/v1/telemetry"` (the endpoints it uses; the
   installs and wallet paths are derived from them), `"app_opened"` and `"active_session"`, and
   `pub const APP_SLUG: &str = "redpen";`.
7. **Settings → Privacy, "Count my use for publik"**, a switch, on by default, with the text:
   "When Redpen starts, and every 30 minutes while it runs, it tells publik that it is running:
   the app, its version, Windows or Linux, and a random number for this computer. Never your
   text. This switch is shared by every publik app on this computer." Turning it off writes
   `"usage": false` into `consent.json` (keeping its other keys; created if missing, 0600 on
   Linux); on writes `"usage": true`. When an environment variable turns counting off, the switch
   shows off and disabled, with "Turned off by DO_NOT_TRACK or PUBLIK_TELEMETRY in your
   environment." In a build without an app token the switch is not shown. It is disabled, like the
   tab's other controls, while settings are read-only (the banner of module 06).
8. **Consent at the first AI action** stays. The consent view shows while `providers.chat` is
   `None` (no choice made yet), whatever credential exists. **Continue with publik API** stays the
   first, primary button. Choosing it after the gate sets `providers.chat = Publik` and runs the
   pending action at once; it provisions only when no credential exists (a build without the gate
   never reaches this, as it has no token). The first-run card is removed: its sign-in moved to
   the gate and its $0.00 explanation to the 402 flow. Own key and local behave as today.
9. **The 402 flow.** A publik `402` (chat or search) carries, besides `error.message` and
   `error.top_up_url`, the optional `error.plan_embed_url`, `error.embed_url`, `error.why` and
   `error.features` (only `https` addresses are kept). The popup's error view, the plagiarism stop
   and Settings → Providers show:
   - `error.message`;
   - when `why` and `features` are both present: "Why you may need credit", the why, "Credit
     powers these features:", the features as a list;
   - **Get a plan**, which opens `plan_embed_url` (or, while it is absent, `embed_url`) in the
     sign-in window of Scope 3 (`open_account_link` kind `plan`); when it closes, Redpen reads
     `GET /wallet` again and Try again is offered; and **Use my own key** (Settings → Providers,
     own key section);
   - only when the 402 has neither `plan_embed_url` nor `embed_url`: today's single link,
     `error.top_up_url`, opened in the system browser.
   The plan address is held in memory with the 402 and used at most 30 minutes after it arrived;
   older, **Get a plan** reads `GET /wallet` first and uses its `plan_embed_url`, else falls back to
   the `top_up_url` link. A plan address is never written to disk.
10. **Use shown as a share, never an amount.** Every place that showed publik money (the tray's
    balance line, Settings → Providers, the consent view's balance, the plagiarism footer) shows
    instead the use line from `GET /wallet`: `remaining_percent` (one decimal, kept in tenths)
    as "N% of your plan left", `prepaid_remaining_percent` as "N% prepaid left", both joined by
    " · ", N a whole number rounded down; with neither, no line. The plagiarism footer reads
    "Searched with publik API · N searches" (plus " · " and the use line when there is one) and the
    tooltip "Up to 8 searches with publik API". No amount of money derived from publik appears in
    any window. `balance_line` and the dollar formatting it fed are removed from the app's
    interface; the `usage_daily` store and the recordings keep `charge_micros` as before.
11. **Sign out.** Settings → Providers' Disconnect becomes **Sign out of publik**: it revokes the
    install key as module 03's disconnect does, forgets the key, closes Redpen's windows,
    unregisters the shortcut, sets the tray to the signed-out menu and shows the gate.
12. **Documents.** ADR-0011 (with ADR-0010 marked superseded); `docs/PRODUCT.md` (§1, F6, §5
    welcome and first run, §7: "a check within 60 s of signing in" and the privacy measure);
    `docs/ARCHITECTURE.md` §7 invariants 1 and 2 and §8's network list; `SECURITY.md` (what is sent
    at start: provisioning on the first start, one `GET /wallet` per start, the usage events, their
    exact fields, the off switches); `docs/PUBLIK-INTEGRATION.md` §2, §4, §9, §10, §11 and the §12
    block, which `CONTRIBUTING.md` mirrors; the HANDBOOK (first start, Privacy, publik API, the 402
    flow, offline); README; `docs/TESTING.md` §8 (gate and usage rows); CI sets `DO_NOT_TRACK=1`
    in `ci.yml` and `release.yml`, as Publik asks of build machines.

## Files

- New: `app/src-tauri/src/gate.rs`, `app/src-tauri/src/commands/gate.rs`,
  `app/src/windows/Gate.tsx`, `app/src/state/gate.ts`, `app/src/windows/PlanOffer.tsx`.
- Changed: `app/src-tauri/src/{publik.rs, lib.rs, windows.rs, tray.rs, status.rs, resolver.rs,
  commands/publik.rs, commands/session.rs, commands/settings.rs, commands/mod.rs}`,
  `app/src-tauri/capabilities/default.json` (adds `gate`, never `publik-signin`),
  `crates/redpen-core/src/provider/{errors.rs, publik_errors.rs, search.rs}`,
  `app/src/{App.tsx, ipc.ts, format.ts, state/popup.ts, state/settings.ts, state/plagiarism.ts,
  windows/Popup.tsx, windows/Settings.tsx, windows/ErrorCard.tsx, windows/Plagiarism.tsx,
  windows/Consent.tsx}`; `FirstRunCard.tsx` removed.
- Tests (written from this spec): `app/src-tauri/tests/11_publik_sign_in.rs`,
  `app/src/windows/11-gate.test.tsx`, `app/src/state/11-gate-and-plans.test.ts`,
  `crates/redpen-core/tests/11_publik_402.rs`, and the fake answers under
  `tests/cases/11-publik-sign-in-and-usage/` (`installs-201-embed.fake.json`,
  `wallet-anonymous.fake.json`, `wallet-claimed.fake.json`, `wallet-shares.fake.json`,
  `telemetry-204.fake.json`, `chat-402-plan.fake.json`, `search-402-plan.fake.json`) with a
  `REFERENCE.md` naming the Publik pages and the date they were read.

## Interfaces

Decided before implementation, so the shell, the interface and their tests agree:

```rust
// app/src-tauri/src/publik.rs
pub const APP_SLUG: &str = "redpen";                       // unchanged
pub const INSTALLS_ENDPOINT: &str = "/api/v1/installs";    // INSTALLS_PATH, REVOKE_PATH and
                                                           // WALLET_PATH derive from the /api/v1 prefix
pub const TELEMETRY_URL: &str = "https://publikhq.com/api/v1/telemetry";
pub const USAGE_INTERVAL: Duration = Duration::from_secs(30 * 60);
pub const USAGE_TIMEOUT: Duration = Duration::from_secs(5);
pub enum UsageEvent { AppOpened, ActiveSession }           // as_str(): "app_opened", "active_session"
pub enum UsageSwitch { On, OffByEnvironment, OffBySetting }
pub fn publik_dir_from(var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf>;
pub fn telemetry_path(dir: &Path) -> PathBuf;              // dir/telemetry.json
pub fn consent_path(dir: &Path) -> PathBuf;                // dir/consent.json
pub fn usage_switch(env: &dyn Fn(&str) -> Option<String>, consent: &Path) -> UsageSwitch;
pub fn set_usage_setting(consent: &Path, on: bool) -> std::io::Result<()>;
pub fn telemetry_install_id(path: &Path, new_id: fn() -> String, now: &str) -> String;
pub fn usage_body(install_id: &str, event: UsageEvent, os: &str, arch: Option<&str>) -> serde_json::Value;
pub async fn send_usage(t: &dyn HttpTransport, url: &str, key: Option<&SecretString>,
                        body: &serde_json::Value) -> Option<u16>;  // None on a transport error
pub fn use_line(remaining_tenths: Option<u32>, prepaid_percent: Option<u32>) -> Option<String>;
pub fn sign_in_done(address: &str, embed_url: &str) -> bool;   // same host, path starts with /embed/done
pub fn openable_embed_url(address: &str, base_url: &str) -> bool;

// app/src-tauri/src/gate.rs
#[derive(Serialize, Clone, PartialEq, Debug)]
#[serde(tag = "screen", rename_all = "snake_case")]
pub enum GateView { Checking, SignIn, SigningIn, Unreachable, Failed { message: String } }
pub enum GateStep { Passed, Show(GateView) }
pub async fn gate_step(t: &dyn HttpTransport, o: &PublikOptions) -> (GateStep, Option<String> /* embed_url */);
```

- Commands (gate window): `gate_view() -> GateView`, `gate_sign_in()`, `gate_retry()`,
  `quit_app()`. Event `gate://view` carries a `GateView` on every change.
- Commands (Settings): `usage_counting_get() -> {"switch": "on" | "off_by_environment" |
  "off_by_setting", "shown": bool}`, `usage_counting_set(on: bool)`.
- `open_account_link` gains the kind `plan` (still a kind, never a URL).
- `AiError::NeedsCredit` and `SearchError::NeedsCredit` gain `plan_embed_url: Option<String>`,
  `embed_url: Option<String>`, `why: Option<String>`, `features: Vec<String>`; their JSON adds
  those keys only when present. `ProviderStatus.balance_line` and `ConnectOutcome.balance_line`
  become `use_line: Option<String>`.
- Tray menu ids while signed out: `sign_in`, `quit`.

## Out of scope

- Publik's self-update through its updater (`skills/updates.md`), signing, and backend hosting.
- Any change to what an AI action or a plagiarism check sends, to redaction or to the guard.
- The CLI (`redpen`): a developer and test tool, never listed; no gate and no usage counting.

## Design notes

- Sources, fetched raw with `curl` on 2026-12-07: `https://publikhq.com/skills/setup.md`,
  `/skills/publish.md`, `/skills/api.md` (step 3: the gate, `embed_url`, `/embed/done`, the 402
  flow and its 30-minute plan ticket), `/skills/telemetry.md` (the exact usage request, the shared
  install id, the off switches, the answers), the prose of `/sdk/publik.rs.md` (the screens, the
  sign-in in an incognito child window that opens no new windows), and `/developers` (the
  `GET /wallet` fields `remaining_percent`, `prepaid_remaining_percent`, and "never show a person
  an amount of money"). Publik's reference module still states no licence: none of its code was
  read for this spec or may enter the repository. During implementation the `publikhq.com/sdk/*`
  pages, which hold that code, are not opened; this spec, `skills/telemetry.md` and the prose of
  `skills/api.md` are the sources.
- Decided with the maintainer on 2026-12-07: follow the gate exactly when publik cannot be reached
  (no offline mode, also for the local check); a Settings switch for usage counting; keep the
  consent view with publik API first; show use as a share; while signed out the tray offers only
  Sign in and Quit.
- No new dependency: `uuid` (v4) and `serde_json` are already in the app crate, the sign-in
  window uses Tauri 2.12's `WebviewWindowBuilder` (`WebviewUrl::External`, `incognito`,
  `on_navigation`, `on_new_window`, `parent`), and `created_at` is formatted from `Clock::now_ms`
  with the core's civil-date arithmetic (`crates/redpen-core/src/store/db.rs`).
- `GET /wallet` field names for a fresh plan address are not fully stated in Publik's prose (the
  module page also says `inside_url`); `plan_embed_url` is used, and the `top_up_url` link is the
  fallback. Recheck when Publik's pages change.
- Earlier tests that change with this decision, each named in the commit body: module 03's
  `t02_r12_publik_connect_is_the_only_path_to_post_installs` (in a build with an app token the gate
  provisions and reads the wallet at each start); the consent tests that tied the consent view to
  a missing credential (now: no chat choice); the first-run card tests (removed); the 402 one-link
  tests (one link only without a plan address); every test of `balance_line` and the dollar lines
  (now the use line); `e_contributing_and_security_describe_publik_api` (the new §12 block).
  Module 06's `t15_a_first_launch_sends_nothing` and module 03's
  `t02_r12_start_reads_the_wallet_only_with_a_credential_and_publik_chosen` change in their
  comments only: their assertions stay, since they run a build without an app token, which has no
  gate (nothing is sent at start, and the wallet is read only with a credential and publik API
  chosen). The comments now say so and point to module 11's first-launch test, which covers a
  build with a token, and the second is skipped when a real token is embedded, because its
  start-up helper then runs the gate. The core's R1 test (`t01_r1_check_fix_and_accept_send_nothing`)
  does not change: a check still sends nothing.

Decided during implementation:

- **Sources rechecked.** `skills/api.md` and `skills/telemetry.md`, fetched raw with `curl` again
  on 2026-12-07 before implementing, match what this spec records, with two details: the api guide
  names `used_percent` beside `prepaid_remaining_percent` for showing use, so the use line reads
  `remaining_percent` and, when only `used_percent` is there, 100 minus it; and it says to show
  `error.why` and `error.features` above the message, where Scope 9 puts them under it. Redpen
  keeps Scope 9's order (the message first); recheck with Publik's pages.
- **The gate without Tauri.** `gate.rs` holds the gate as a `GateService` (the screen, the sign-in
  address, whether it has passed, listeners for `gate://view`) over `HttpTransport`, and start-up's
  order behind a `StartUpHost` trait (open a window, close one, register the shortcut, the rest),
  so the order "gate window, gate run, then popup, shortcut, the rest" is checked with a stand-in
  host; `lib.rs` implements the host over the real windows. `gate_check` also keeps the
  `GET /wallet` answer, which the status store reads, so the use line is known as soon as Redpen
  starts. A second **Retry** while a run is under way starts nothing.
- **A revoked key at the gate.** A 401 (or 403 `install_revoked`) on the gate's `GET /wallet`
  shows `failed` with module 03's "publik API disconnected this computer." and forgets the key,
  keeping the install id, so **Retry** provisions again instead of meeting the same refusal. A
  request the fake transport has no answer for shows `failed` with its own message, not
  `unreachable`, so a missing fake answer is visible in tests.
- **The sign-in window.** It closes itself from a task when a navigation reaches `/embed/done`
  (the navigation handler returns first), and the gate's follow-up runs once on the window's
  `Destroyed` event, however it was closed. Asked for while it is open, it is brought forward and
  the first opener's follow-up stands. When the window cannot be made, the gate shows `failed`
  with "Redpen could not open the sign-in window. Try again." **Get a plan** opens the same window as a child of the
  window that asked; `open_account_link("plan")` returns once it has closed and `GET /wallet` was
  read again (with the credential, whatever AI provider is chosen), which is when the popup and
  the plagiarism stop offer Try again. When that window cannot be made, `open_account_link("plan")`
  answers `CouldNotOpenWindow` with the same sentence, which the popup, the plagiarism stop and
  Settings → Providers show; the plan page is never handed to the browser instead. Only the
  single `top_up_url` link goes to the browser, and a browser that cannot be started keeps module
  03's `CouldNotOpen`, "Redpen could not open your browser." The desktop is behind a small
  `PlanOpener` trait (`commands/publik.rs`), so both errors are tested without Tauri.
- **Invariants 1 and 2 at start.** `i1_i2_a_first_launch_with_a_token_sends_the_gate_and_one_app_opened_only`
  in `11_publik_sign_in.rs` runs a whole first launch of a build with an app token over one
  scripted transport, through the shell's start-up order (`gate::start_up_with`) and usage
  counting as `started` begins it: exactly `POST /installs` with contract §5's body, `GET /wallet`
  with no body and one `app_opened` with telemetry v1's fields, and nothing more before the first
  `active_session` is due. docs/ARCHITECTURE.md §7 names module 11 for both invariants on this
  test. A credential that cannot be written after `POST /installs` shows `failed` with module 03's
  "could not save" message, and Retry provisions again.
- **The plan offer in each window.** The popup reads it from the 402 error itself; the plagiarism
  report carries it as `credit` only when a 402 stopped the check; Settings → Providers reads it
  from `provider_status`'s `credit` while the 402 stands. The offer (`CreditOffer`) lives only in
  the status store's memory with the time it arrived (from the `Clock`); `status.json` never holds
  it. An address the sign-in window cannot show is never used: **Get a plan** then falls back as
  for an old ticket.
- **Use my own key in the plagiarism stop** opens Settings → Providers → Web search, the Brave
  Search API key, since an AI key cannot run a search; in the popup's error view and in Settings it
  opens Your own key.
- **No amount of money in any window.** Windows receive `PublikView` (the claim state, the flags,
  `use_line`, `updated_at_ms`) in place of `PublikStatus`: from `status://publik`,
  `publik_refresh`, `provider_status` and `ConnectOutcome.status`; `status.json` is unchanged. A
  rewrite's and a plagiarism report's `charge_micros` reach the popup as null, and `usage_month`
  returns counts only ("This month: 312 actions"). The interface's dollar format (`formatUsd`) is
  removed with module 06's `06-format.test.ts`. The search consent's cost line and Settings → Web
  search no longer name a price either: "Each search uses some of your publik plan, at most 8 a
  check." and "Plagiarism checks search with publik API: at most 8 searches a check." The
  maintainer's `eval-plagiarism` prompt on the command line keeps its dollar estimate: it is not a
  window. The share is read from the JSON number's digits in tenths, never through a float, and
  kept between 0 and 100%.
- **Usage counting.** `UsageCounter` reads the switch before every event and reads or makes the
  shared install id at the first event it sends, then keeps it for the run, so `telemetry.json` is
  never touched while counting is off. `PUBLIK_TELEMETRY_DEBUG` prints only when it is exactly `1`.
  `app_opened` is sent once per launch: after a Sign out and a new sign-in in the same run the
  `active_session` events go on, and none is sent while signed out. `usage_counting_get`'s `shown`
  is whether the build has an app token; a `consent.json` that cannot be written answers
  `Invalid` with "Redpen could not save this choice. Try again." In Settings → Privacy the switch is
  a checkbox under "Usage counting"; a disabled switch never writes, even if clicked.
- **Sign out in a build without a token** revokes and forgets the key as module 03's Disconnect
  did; there is no gate to return to.
- **The capability file** describes the sign-in window without naming its label, so no capability
  file names `publik-signin`.
- **Error sizes.** The plan fields make `AiError` and `SearchError` 144 bytes, above clippy's
  default 128 for `result_large_err`; `clippy.toml` raises the threshold to 160 rather than boxing
  the fields the Interfaces name.
- **Earlier tests changed during implementation**, besides those named above: module 03's
  `c01_the_resolver_follows_the_settings_ai_provider` (no choice gives `NeedsConsent` with a
  credential) and its tray, outcome and 402 struct tests (the use line, the new fields); module
  09's search-consent cost line (core, app and interface) and the plagiarism tooltip, footer and
  first-run tests; module 06's popup, Settings and footer tests of the first-run card, the dollar
  footer and "This month: $0.41 across 312 actions"; the reducers' unit tests of the first-run
  card.

## Acceptance tests

Shell (`app/src-tauri/tests/11_publik_sign_in.rs`, with a scripted transport):
1. A token build with no credential: `POST /installs` then `GET /wallet`; `claimed` passes, no
   window but the gate's was asked for before that, and the shortcut registers only after.
2. `anonymous` gives `SignIn`; the sign-in address is the wallet's `embed_url`; after
   `sign_in_done` the gate reads `GET /wallet` again and passes on `claimed`.
3. Offline, a timeout and a 503 on either request give `Unreachable` with the exact text; a 403
   gives `Failed` with module 03's message; Retry repeats from step 1; nothing is retried by
   itself (one request per attempt).
4. A build without an app token and `--smoke` run no gate and send nothing.
5. `sign_in_done` is true only on the embed host with a path starting `/embed/done`;
   `openable_embed_url` refuses `http` off loopback, `file:` and custom schemes.
6. After the gate, exactly one `app_opened`; with a fake sleeper, one `active_session` per
   30 minutes; the body has exactly the seven fields (six on an unknown architecture), the bearer
   is the install key, the timeout is 5 s; a 400, a 404 and a transport error change nothing and
   are not retried.
7. Each off switch (`DO_NOT_TRACK=1`, `PUBLIK_TELEMETRY=off`, `consent.json` `usage:false`) sends
   nothing and writes no `telemetry.json`; `DO_NOT_TRACK=0` and `false` leave it on; switching
   off during a run stops the next event.
8. `telemetry.json`: created with a lower-case UUID v4 and `created_at`; an upper-case UUID is
   used lower-cased; garbage gives a per-run id and is not overwritten; mode 0600 on Linux.
9. `usage_counting_set(false)` keeps other keys of `consent.json`; `usage_counting_get` reports
   `off_by_environment` under `DO_NOT_TRACK`.
10. `publik.rs` has, outside comments, the literals `"/api/v1/installs"`, `"/api/v1/telemetry"`,
    `"app_opened"`, `"active_session"` and `pub const APP_SLUG: &str = "redpen";`.
11. With `providers.chat` unset, an AI action gives `NeedsConsent` even with a credential;
    choosing publik sets the choice and runs the pending action with no `POST /installs`.
12. `use_line`: `(Some(823), None)` → "82% of your plan left"; `(None, Some(40))` → "40% prepaid
    left"; both joined by " · "; `(None, None)` → no line; nothing in the status object or any
    command result holds a dollar amount derived from publik.
13. Sign out revokes, forgets the key and returns the gate (`SignIn` on the next step).

Core (`crates/redpen-core/tests/11_publik_402.rs`):
14. A 402 body with `plan_embed_url`, `embed_url`, `why` and `features` maps to `NeedsCredit`
    with them; a non-`https` plan address is dropped; a 402 with neither address keeps the single
    `top_up_url` link; a search 402 the same.

Interface (Vitest, `app/src/windows/11-gate.test.tsx`, `app/src/state/11-gate-and-plans.test.ts`):
15. Each gate screen shows its exact title, body and buttons; Retry calls `gate_retry`.
16. The 402 view shows the why and the features under their headings, **Get a plan** (kind
    `plan`) and **Use my own key**; without a plan address, the single link as before.
17. Settings → Privacy shows the usage switch and its text; disabled with the environment note
    when `off_by_environment`; hidden when not shown; disabled while read-only.
18. The plagiarism footer and tooltip carry no dollar amount; the consent view has no first-run
    card and no amount.

## Status

Done (2026-12-07)
