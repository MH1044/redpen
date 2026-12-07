# ADR-0011: Sign in with publik at start-up, and usage counting

- **Status:** Accepted
- **Date:** 2026-12-07
- **Supersedes:** ADR-0010

## Context

ADR-0010 wrote `app/src-tauri/src/publik.rs` from the contract without the start-up sign-in gate
and the usage telemetry of Publik's reference module, and accepted that Publik might hold the
listing. Publik's setup skill, its publish and api skills, its telemetry guide and its module page,
fetched on 2026-12-07, make the consequence certain:

- every app on Publik opens with "Sign in with publik" and counts its signed-in users; Publik
  holds a listing without the module and counts no users for an app without it;
- the listing scan reads the module file and holds the listing unless it holds, in code, the
  strings `/api/v1/installs`, `/api/v1/telemetry` and `app_opened` and the literal `APP_SLUG`
  with the slug;
- the sign-in runs inside the app: a view shows the `embed_url` that `POST /installs` and
  `GET /wallet` return, closes when it reaches a path starting with `/embed/done`, and the gate
  reads `GET /wallet` again until `claim_state` is `claimed`; when Publik does not answer, the
  gate shows "publik is not reachable. Check your connection." with Retry and no other way past;
- usage telemetry v1 is documented as a public request (`skills/telemetry.md`): two events,
  `app_opened` once per launch and `active_session` every 30 minutes, a body of exactly seven
  named fields with no content, the install key as the bearer, a shared random install id, and
  three documented ways to turn it off (`DO_NOT_TRACK`, `PUBLIK_TELEMETRY`, and `"usage": false`
  in Publik's `consent.json`);
- the reference module still states no licence.

On 2026-12-07 the maintainer chose to adopt Publik's rule so that Redpen can be listed, to follow
the gate exactly when Publik cannot be reached, to give usage counting a switch in Settings, and
to keep the consent view at the first AI action with publik API preselected.

## Decision

- **The gate.** Redpen opens with Sign in with publik before any window of its own and before its
  shortcut works. It loads or provisions the install key (`POST /installs`, as module 03 does),
  reads `GET /wallet`, and shows the sign-in until `claim_state` is `claimed`. The sign-in page
  shows in a separate Redpen window that keeps no data, opens no other window and can call none of
  Redpen's commands. When Publik does not answer, the gate shows "publik is not reachable. Check
  your connection." and Retry, and nothing else lets the user past.
- **Usage counting.** After the gate, Redpen sends Publik's telemetry v1 events with the install
  key, as the telemetry guide specifies, and nothing more. It is off when `DO_NOT_TRACK` or
  `PUBLIK_TELEMETRY` says so, or when Publik's `consent.json` has `"usage": false`, which the
  Settings switch "Count my use for publik" writes.
- **What stays.** Selected text leaves only on an explicit action, after the consent view at the
  first AI action, where publik API is now preselected. `publik.rs` is still Redpen's own code,
  written from Publik's published contract and guides and never copied from the reference; the
  device label stays `Windows PC` or `Linux PC`; the key never reaches the webview; every request
  goes through `redpen_core::net::HttpTransport`; nothing sent to Publik is retried
  automatically.
- **Builds without an app token** (a contributor's source build) have no gate and send no usage
  counting, and say so; a release always has the token, because the release check refuses one
  without it. `--smoke` checks the launch without the gate, and `PUBLIK_SELF_TEST` keeps running
  before it.

## Consequences

- Redpen needs a publik account and a connection at every start, also for the free local check.
  The first-run promise of `docs/PRODUCT.md` (a check within a minute with no account) becomes a
  check within a minute of signing in.
- At launch Redpen now sends the install's provisioning (first run only), one `GET /wallet` and
  the usage events, none of which carries text. Invariants 1 and 2 of `docs/ARCHITECTURE.md` §7,
  `SECURITY.md`, the HANDBOOK and the tests that proved "no request at launch" change with this
  decision.
- Publik counts Redpen's users and can list it. Publik's later changes to the gate or the
  telemetry request are again followed by fetching its guides before touching the money path.
- If Publik publishes its module under a licence compatible with MIT OR Apache-2.0, adopting it
  becomes possible.

## Alternatives considered

- **Keep ADR-0010**: Publik holds the listing.
- **A sign-in at the first publik API action, with usage counted only while publik API is
  chosen**: does not meet "every app opens with Sign in with publik", so a review could still
  hold the listing.
- **Open the local check offline once a computer has signed in**: kinder offline, but a way past
  the gate that Publik's rule does not allow; the maintainer chose to follow the gate exactly.
- **Copy the reference module**: it states no licence.
