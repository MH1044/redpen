# Redpen

Fix or rewrite your writing in any app on Windows and Linux: select text and press a hotkey for
instant local grammar checks, AI rewrites on request, and a plagiarism check with citations. Free
and open source. Nothing you type leaves your computer unless you ask for a rewrite, or for a
check that needs the web. Like every app on publik, an installed Redpen opens with **Sign in with
publik** and counts its use for publik, with none of your text in either.

**Status: pre-alpha.** On Windows and on Linux with X11, Redpen works as a tray app: select text in any app, press
Ctrl+Alt+R, and a popup next to the text shows Harper's findings, checked on this computer, with
one-click fixes; Fix grammar, Clearer, Shorter, More formal, Friendlier and Custom rewrite it
through publik API, your own key or a local model (Ollama), and show a word diff to Accept, Copy,
Undo or ask for Another version, all from the keyboard. **Plagiarism check** searches the web for
at most eight short phrases of the selection, through publik API or your own Brave Search API key,
and shows which sentences already appear there, with their sources and a citation to copy in APA,
MLA or Chicago style; it compares search result snippets on this computer and never opens a
result page. A spelling finding on a word you use can be
added to your personal dictionary with one click, and the dictionary is managed, imported and
exported as text in Settings; rewrites can follow a style preset (Plain English, Academic or
Business); and for text in another language the popup says that checks are for English only,
while rewrites keep the text's language. A build with the project's app token opens with Sign in
with publik before any window of its own and before the shortcut works, with Retry when publik
cannot be reached; once you have signed in it tells publik when it starts and every 30 minutes
that it is running (the app, its version, the system and a random number, never your text), which
Settings → Privacy, `DO_NOT_TRACK` or `PUBLIK_TELEMETRY` turns off. publik use shows as a share of
your plan ("82% of your plan left"), never as an amount of money, and when publik needs a plan the
popup offers **Get a plan** inside Redpen and **Use my own key**. The first AI action asks how
Redpen should use AI; Settings holds the shortcut, the dialect, the default style, the
dictionary, the providers and the privacy options. Emails,
phone numbers, IBANs and card numbers are replaced by markers before anything is sent, and every
answer is checked before it is shown. The capture reads the selection through the clipboard,
refuses password fields, password managers and windows running as administrator before any key
is sent, and puts the clipboard back as it was. The publik API set-up is built and tested against
a fake server; live calls wait for the project's app token. The command-line tool runs the same
check (`redpen check`, `redpen fix-all`), rewrite (`redpen rewrite`) and plagiarism check
(`redpen plagiarism`) on a text file, and `redpen chat` sends one message to your own key or a
local model. On Linux with Wayland the
desktop does not let an app read another app's selection or type into it, so there you copy the
text first (Ctrl+C), press the shortcut, and paste the result yourself (Ctrl+V); Redpen says so
where it applies. Installers for Windows (per user, no administrator) and Linux (AppImage and
`.deb`) are built for each release; Redpen can start when you sign in if you turn that on, and
tells you in the tray menu when a newer version is out, without downloading anything.
`docs/ROADMAP.md` lists the modules, in order;
`docs/PRODUCT.md` describes the finished app; `docs/HANDBOOK.md` shows what works today.

## What it replaces

Redpen replaces Grammarly and QuillBot for checking and rewriting, without a subscription and
without routing everything you type through someone's servers. The always-on part is Harper, a
grammar checker that runs on this computer and needs no key or connection once Redpen has started
(an installed Redpen signs in with publik at start). A model is only called on an explicit action,
a rewrite button or Plagiarism check, through the publik API, your own key, or a local model, and
every AI answer is checked before you see it. A paragraph
rewrite costs about $0.002 on publik API and a plagiarism check at most $0.08
(`docs/PUBLIK-INTEGRATION.md` §8).

There is no macOS build: GSpot already covers macOS (`docs/PRODUCT.md` §2).

## Install

Installers are attached to each release on the repository's Releases page. Until the first
release is published there, build from source (below).

- **Windows 10 (1809 or later) and 11, x64**: download `Redpen_<version>_x64-setup.exe` and run
  it. It installs for your user only and asks for no administrator password. On a Windows 10
  computer without the WebView2 runtime, the installer downloads it from Microsoft.
- **Linux, x64**: download `Redpen_<version>_amd64.AppImage`, make it executable
  (`chmod +x Redpen_<version>_amd64.AppImage`) and run it; or install
  `Redpen_<version>_amd64.deb` with `sudo apt install ./Redpen_<version>_amd64.deb`.

The installers are not signed yet. On Windows, SmartScreen shows "Windows protected your PC":
click **More info**, then **Run anyway**. Some antivirus tools flag unsigned apps that send
keystrokes; Redpen types your accepted text into the app you were in, so a warning there is
expected (`RELEASING.md`).

Redpen opens with **Sign in with publik**: sign in with your publik account in the window it
opens, and Redpen starts in the tray. Without a connection to publik it says "publik is not
reachable. Check your connection." with **Retry**. It starts when you sign in to your computer
only if you turn on Settings → General →
**Start Redpen when I sign in**. Once a day it asks GitHub which version is the newest, with a
request that says only which version of Redpen is asking (`SECURITY.md`); a newer version adds
"Redpen 0.5.0 is available" to the tray menu, which opens the release page in your browser.
Nothing is downloaded or installed for you, and Settings → General → **Check for updates**
turns the question off. To update, install the new version over the old one; your settings stay.

To remove Redpen on Windows, use Settings → Apps → Installed apps; on Linux, delete the AppImage
or run `sudo apt remove redpen`.

## Build from source

You need:

- Rust, the version pinned in `rust-toolchain.toml` (rustup installs it, with rustfmt and clippy),
  and cargo-deny (`cargo install cargo-deny --locked`).
- Node.js LTS and npm.
- Windows: the Visual Studio C++ Build Tools and the WebView2 runtime (part of Windows 11; Windows
  10 gets it with Microsoft Edge).
- Linux: the Tauri prerequisites, on Debian and Ubuntu
  `sudo apt-get install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`.

The full check builds the front end, then runs the format check, clippy, the typecheck, lint,
the licence gate and every test. It is what continuous integration runs:

```sh
sh scripts/verify.sh
```

PowerShell: `powershell -File scripts/verify.ps1`.

The tray app (the front end is embedded at compile time, so build it first):

```sh
npm --prefix app run build
cargo run -p redpen-app
```

It starts in the tray, registers the check shortcut, and shows the welcome window on the first
start. A build with the project's app token (in `app/src-tauri/publik-app-token.txt`, or
`PUBLIK_APP_TOKEN`) first shows Sign in with publik and counts its use once you have signed in;
set `DO_NOT_TRACK=1` to turn the counting off on a development machine. A build without the token
has neither. `cargo run -p redpen-app -- --smoke` starts it without the sign-in, waits for the
hidden popup window to report ready, and exits 0: the launch check continuous integration runs. With `PUBLIK_SELF_TEST=1` set,
the app instead prints one `publik self-test:` line and exits before opening anything
(`docs/HANDBOOK.md`, publik API).

Maintainer only, and it spends money: `sh scripts/publik-proof.sh` (PowerShell:
`powershell -File scripts/publik-proof.ps1`) makes one real publik API call and prints the
reply, the charge and the names of the `x-publik-*` headers, never the key or the balance;
`--models`, `--probe-json` and `--search` (one cent, after its own question) check the rest.
Without the app token it says so and sends nothing.

The command-line tool:

```sh
cargo run -q -p redpen-cli -- --version --json
```

prints `{"name":"redpen","version":"0.1.0"}`. To check a UTF-8 text file on this computer:

```sh
cargo run -q -p redpen-cli -- check --dialect british note.txt
cargo run -q -p redpen-cli -- fix-all note.txt
```

`check` prints Harper's findings as JSON (category, message, suggestions, and spans in
characters, bytes and UTF-16 units); `--disable spelling` (or `grammar`, `punctuation`, `style`)
drops a category, and `--dictionary words.txt` checks with the words of a text file (one per
line) that Harper should not flag. `fix-all` prints the text with every first suggestion applied. A text over 20,000
characters is refused. `docs/HANDBOOK.md` has examples.

To check that a provider answers, send it one message:

```sh
cargo run -q -p redpen-cli -- chat --provider local --message "Say hello."
```

`--provider local` uses Ollama on this computer and picks its largest chat model up to 15B
parameters; `--provider own-key` reads your key, base URL and model from `REDPEN_OWN_KEY`,
`REDPEN_OWN_BASE_URL` and `REDPEN_OWN_MODEL` (any OpenAI-compatible server). The answer is printed
as `{"content": "...", "from_cache": false}`; an error as `{"error": {"kind": "...", "message":
"..."}}` with exit code 3.

To rewrite a text file, as the popup's buttons do:

```sh
cargo run -q -p redpen-cli -- rewrite --action fix-grammar --dialect british --redact --provider own-key note.txt
cargo run -q -p redpen-cli -- prompt --action clearer note.txt
cargo run -q -p redpen-cli -- redact note.txt
```

`--action` is `fix-grammar`, `clearer`, `shorter`, `more-formal`, `friendlier` or `custom` (with
`--instruction "..."`, at most 300 characters); `--style` is `own` (the default),
`plain-english`, `academic` or `business`; `--provider` is `local`, `own-key` or
`publik-env` (your publik API key in `PUBLIK_API_KEY`). `rewrite` prints the result, its word diff
and any warnings as JSON; `prompt` prints the exact request a rewrite would send, and sends nothing;
`redact` shows what `--redact` replaces with markers. `redpen diff old.txt new.txt` prints the word
diff of two files. `docs/HANDBOOK.md` has examples.

To see what a plagiarism check of a text file would search, and to run it:

```sh
cargo run -q -p redpen-cli -- plagiarism --plan-only essay.txt
cargo run -q -p redpen-cli -- plagiarism --provider own-key-env --style apa7 essay.txt
```

`--plan-only` prints each sentence with the phrase that would be searched for it (or why it would
not be) and sends nothing. With a provider it also prints the report: `own-key-env` reads a Brave
Search API key from `REDPEN_SEARCH_KEY`, `publik-env` your publik API key from `PUBLIK_API_KEY`
(one cent a search, at most eight). `--style apa7`, `mla9` or `chicago18` adds a citation to each
source. A text under 40 or over 1,500 words is refused with exit code 1.

The Windows capture tests type real keys into a helper window and replace the clipboard, so they
run only when asked, on a computer with nothing else open (`docs/TESTING.md` §6). Without the
variable they skip:

```sh
REDPEN_DESKTOP_TESTS=1 cargo test -p redpen-os --test 05_capture_windows -- --test-threads=1
```

The popup's latency check works the same way: it times 20 captures of a 300-word selection in the
helper window, from the shortcut to Harper's findings, and passes at a 95th percentile of 300 ms
or less. Build the helper window first, and time a release build:

```sh
cargo build -p redpen-os --bin redpen-testwin
REDPEN_DESKTOP_TESTS=1 REDPEN_TESTWIN="$PWD/target/debug/redpen-testwin.exe" cargo test --release -p redpen-app --test 06_hotkeys t17 -- --test-threads=1
```

The free speed gate times Harper on 1,000 words of ordinary prose from a release build, at most
150 ms for a new text (`docs/TESTING.md` §4):

```sh
sh scripts/gates.sh check-speed
```

PowerShell: `powershell -File scripts/gates.ps1 check-speed`.

Maintainer only, and it spends money (about $0.44 on publik API): `sh scripts/gates.sh
eval-rewrite` measures Fix grammar's edit ratio and guard warnings on a hundred sentences that each
need a one-word fix, and language keeping on forty paragraphs in eight languages. It prints the number of calls and the
tiers and asks before sending anything. `sh scripts/gates.sh eval-plagiarism` (at most $0.80) runs
a plagiarism check on each essay of the module 09 corpus and measures how many quoted sentences
are found and how many original ones are flagged; it asks the same way.

Whether the repository can be released as a version (`RELEASING.md`):

```sh
sh scripts/release-check.sh 0.1.0
```

PowerShell: `powershell -File scripts/release-check.ps1 0.1.0`. It prints `Release check passed
for 0.1.0.`, or one line for each thing in the way: missing release notes
(`docs/releases/0.1.0.md is missing.`), a version that differs in `Cargo.toml`,
`tauri.conf.json` or `package.json`, or a missing publik API app token. The installers
themselves are built by the workflows in `.github/workflows/`, which download the tools they
need; they are not built on a developer's computer.

## Repository

| Path | What |
|---|---|
| `crates/redpen-core` | The platform-free core: checking, rewriting, plagiarism matching, providers, storage. The clock and the network are injected, so tests run with fakes |
| `crates/redpen-os` | Reading and replacing a selection on Windows and on Linux (X11, and the clipboard on Wayland), and `redpen-testwin`, the helper window its Windows tests type into |
| `crates/redpen-cli` | The `redpen` command-line tool the golden tests drive, and the hygiene and recordings checks |
| `app/` | The React and TypeScript interface; `app/src-tauri/` is the Tauri shell (tray, windows, commands) and the publik API module |
| `prompts/` | The rewrite prompts and their answer schemas, versioned files embedded at compile time; a change is a new version |
| `scripts/` | `verify.sh` and `verify.ps1`, `gates.sh` and `gates.ps1` (quality gates), `publik-proof.sh` and `publik-proof.ps1` (one real publik API call, maintainer only), `release-check.sh` and `release-check.ps1` (whether a version can be released), the icon generator |
| `tests/cases/` | Golden cases run through the `redpen` binary, with their recorded answers |
| `docs/` | Product, architecture, Publik integration and contract, testing, roadmap, one spec per module, decision records, the handbook, and the notes of each release in `docs/releases/` |
| `.github/workflows/` | `ci.yml` (the full check on Windows and Linux, the desktop tests, the installer smoke) and `release.yml` (a tag builds, drafts and publishes a release) |

## Documentation

- `docs/PRODUCT.md`: who it is for, every feature, every screen.
- `docs/ARCHITECTURE.md`: stack, layout, data model, commands, invariants, decisions.
- `docs/PUBLIK-INTEGRATION.md` and `docs/PUBLIK-CONTRACT.md`: every AI call, its prompt, schema,
  cost and errors.
- `docs/TESTING.md`: test layers, commands, fixtures, quality gates, the manual checklist.
- `docs/ROADMAP.md` and `docs/modules/`: the modules, in order, with their specifications.
- `docs/adr/`: decision records.
- `docs/HANDBOOK.md`: the user guide, grown with the app.
- `CONTRIBUTING.md`, `SECURITY.md`, `RELEASING.md`, `THIRD_PARTY.md`.

## Licence

Licensed under either the MIT licence (`LICENSE-MIT`) or the Apache License, Version 2.0
(`LICENSE-APACHE`), at your option (ADR-0002). `THIRD_PARTY.md` lists every dependency with its
licence.
