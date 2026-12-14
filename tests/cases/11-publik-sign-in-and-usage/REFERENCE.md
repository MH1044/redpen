# Module 11 references

Where the expected values of `app/src-tauri/tests/11_publik_sign_in.rs`,
`crates/redpen-core/tests/11_publik_402.rs`, `app/src/windows/11-gate.test.tsx`,
`app/src/state/11-gate-and-plans.test.ts` and the fake answers in this folder come from. None of
them was taken from Redpen's own output: each is a sentence, a rule or a number of
docs/modules/11-publik-sign-in-and-usage.md, a rule of one of Publik's pages below, or a value
that is true by construction. No test reaches the network: every request goes to a scripted
transport that keeps what it sees and has no answer for an extra request or a retry.

## Publik's pages

Read raw (with `curl`) on 2026-12-07, the date the spec's Design notes record; `skills/api.md`,
`skills/telemetry.md` and `/developers` were read again on 2026-12-07 for these fixtures. The pages
of `publikhq.com/sdk/`, which hold Publik's unlicensed reference code, were not opened.

| Page | What the tests take from it |
|---|---|
| `https://publikhq.com/skills/setup.md`, `/skills/publish.md` | that a listed app opens with Sign in with publik and sends usage counting |
| `https://publikhq.com/skills/api.md`, step 3 | the gate (load or provision the install key, `GET /wallet` until `claim_state` is `claimed`); the sign-in at `embed_url` in a window inside the app; done at a path starting with `/embed/done`; "publik is not reachable. Check your connection." with Retry and no other way past; the scan's strings `/api/v1/installs`, `/api/v1/telemetry`, `app_opened` and the literal `APP_SLUG`; the 402 flow: Get a plan shows `error.plan_embed_url` (a page under `/embed/plan/`), while it is absent `error.embed_url`, inside the app, with a 30-minute ticket never taken from storage; `error.top_up_url` in the browser only when the 402 has neither; `error.why` and `error.features` |
| `https://publikhq.com/skills/telemetry.md`, §1 to §6 | the two events and their timing (`app_opened` once per launch; `active_session` every 30 minutes, the first 30 minutes after `app_opened`); `POST https://publikhq.com/api/v1/telemetry` with `Content-Type: application/json`; the body's seven fields and their rules (`v` 1, the slug, a lower-case version 4 `install_id`, the event, `app_version` with no leading `v`, `os`, the optional `arch` `x64` or `arm64`) and no other field; the answers `204`, `400`, `404`, `413`, all ignored, a 5-second wait, no retry; `telemetry.json` in the publik folder (`%LOCALAPPDATA%\publik\`, `${XDG_CONFIG_HOME:-~/.config}/publik/`), created when missing with `install_id` and `created_at` (mode 0600 on Linux), a valid UUID used in lower case, an id for this run only when the file cannot be read or written; the install key as `Authorization: Bearer`; the off switches (`DO_NOT_TRACK` set to anything but empty, `0` or `false`; `PUBLIK_TELEMETRY` `0`, `false` or `off`; `"usage": false` in `consent.json`) and that off means no request and no `telemetry.json`; `PUBLIK_TELEMETRY_DEBUG=1` and its line `publik-telemetry: app_opened -> 204`; `PUBLIK_TELEMETRY_URL` for tests |
| `https://publikhq.com/developers`, GET /wallet fields | `used_percent` = `week.used_micros` / `week.budget_micros` × 100 with one decimal, `remaining_percent` = 100 − `used_percent`, both null without a plan; `prepaid_remaining_percent` a whole number from 0 to 100, null without a top-up or grant; "never show a person an amount of money" |

Where a page and the spec differ, the spec is followed: it is what was decided (for example the
spec's screens' texts and its `remaining_percent` for the plan share).

## Other sources

- **The spec**: the screens' table (Scope 2), the refused sign-in address's sentence (Scope 3), the
  tray while signed out (Scope 4, ids `sign_in` and `quit`), the Settings switch's label, text and
  environment note (Scope 7), consent (Scope 8), the 402 view's headings "Why you may need credit"
  and "Credit powers these features:" (Scope 9), the use line's wording and rounding and the
  plagiarism footer and tooltip (Scope 10), Sign out (Scope 11), and the Interfaces.
- **Module 03's mapping** (docs/modules/03-publik.md, `crates/redpen-core/src/provider/publik_errors.rs`
  at module 03): a wallet answer that is not a 2xx gives "publik API <code>: <error.message>", or
  "publik API disconnected this computer." for 401 and 403 `install_revoked`; a refused
  `POST /installs` gives publik's `error.message`, or "publik API could not set up this computer
  (<code>). Use your own key for now." without one.
- **RFC 9562 §5.4**: a version 4 UUID has `4` as the first digit of its third group and `8`, `9`,
  `a` or `b` as the first digit of its fourth. `7d2e9b14-58c3-4f0a-b6d1-2c9e8f7a6b5d`,
  `c4a1e2f3-9b8d-4c7e-a6f5-0d1e2c3b4a59` and `0b7e6f2c-3d4a-4e5f-8a9b-1c2d3e4f5a6b` were written
  by hand to that rule.
- **RFC 3986 §3.2**: the host of `https://publikhq.com@publik.example/embed/done` is
  `publik.example`, not `publikhq.com`.
- **RFC 2606 and RFC 6761**: `.example` and `.test` never resolve to a real service.

## Numbers

- The fake clock starts at `1790000000000` ms, `2026-09-21T14:13:20Z`
  (tests/cases/02-provider-layer/REFERENCE.md), so a `telemetry.json` made at that time has that
  `created_at`.
- `wallet-shares.fake.json`: the Basic plan is $8.00 a month (8000000), with 1416000 used:
  1416000 / 8000000 × 100 = 17.7 used, 100 − 17.7 = 82.3 left. A $20.00 pack (20000000) with
  8000000 left is 40 prepaid. The balance is plan money left, 8000000 − 1416000 = 6584000, plus
  pack money left, 8000000: 14584000 ($14.58), which no window may show. The use line keeps the
  plan share in tenths (823) and shows whole numbers rounded down: "82% of your plan left · 40%
  prepaid left". Further cases of `use_line`: 999 tenths is 99%, 9 tenths is 0%, 1000 is 100%.
- Usage counting's interval is 30 × 60 = 1800 seconds; its timeout 5 seconds.

## Fake answers

Each `*.fake.json` is one hand-written answer, `{"about", "status", "headers", "body"}`, with
invented values. Status headers live only in fake answers, never in a `recording.json`
(docs/TESTING.md §1). The key is the contract tests' fake `pk_live_a`; links are on `publikhq.com`
with invented paths.

| File | Stands for |
|---|---|
| `installs-201-embed` | a new install not yet signed in, with the `embed_url` of `POST /installs` |
| `wallet-anonymous` | `GET /wallet` before anyone signed in: `anonymous`, its own `embed_url`, no shares |
| `wallet-claimed` | `GET /wallet` once signed in, on the free starter: `claimed`, no shares, so no use line |
| `wallet-shares` | `GET /wallet` on a plan with a pack: 82.3 of the plan and 40 prepaid left, a plan address |
| `telemetry-204` | a usage event accepted (or dropped by a limit), no body |
| `chat-402-plan` | a chat 402 with `plan_embed_url`, `embed_url`, `why` and `features` besides the message and `top_up_url` |
| `search-402-plan` | the same 402 from `POST /search` |

Module 03's answers in `tests/cases/03-publik/` (the 201 and the funded 201, the 402s with one
link, the revoke, the 429 and 503 on provisioning, the 503 and the 403 `install_revoked`) are read
by the same tests where the spec keeps module 03's behaviour.
