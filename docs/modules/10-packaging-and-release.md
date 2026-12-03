# 10: Packaging and release

## Goal

A tester can install Redpen from a GitHub release on Windows or Linux, have it start
with the OS if they choose, and hear about new versions without the app sending anything but one
request. The maintainer cuts a release by pushing a tag; a workflow verifies, builds, drafts with
the notes, and publishes only when green. The Publik listing points at real installers.

## Depends on

All earlier modules.

## Scope

- Tauri bundles: Windows NSIS installer, per-user (no administrator), which bootstraps WebView2 on
  Windows 10; Linux AppImage and `.deb`. No macOS bundle (docs/PRODUCT.md §2).
- Start with the OS, opt-in (Settings → General "Start Redpen when I sign in"), through
  `tauri-plugin-autostart`.
- Update check: `GET https://api.github.com/repos/<account>/redpen/releases/latest` with only
  `User-Agent: Redpen/<version>` and `Accept: application/vnd.github+json`; at start and every
  24 hours; off in development builds and with Settings → General "Check for updates"; a newer
  `tag_name` (semver) adds the tray item "Redpen 0.5.0 is available", which opens the release page
  in the browser; nothing is downloaded; any failure is silent.
- `release.yml`: on a tag `v<version>`, run `verify` on both runners (`windows-latest`,
  `ubuntu-latest`), build the bundles, and
  refuse with a message when `docs/releases/<version>.md` is missing, when the versions in
  `Cargo.toml`, `app/src-tauri/tauri.conf.json` and `app/package.json` differ from the tag, or
  when `app/src-tauri/publik-app-token.txt` has no `pat_` token; draft the release with the notes,
  upload, publish when every job is green.
- An installer smoke job: silent install into a temporary folder, `--smoke`, silent uninstall.
- About screen: version, licence, and the third-party list generated at build time from
  `THIRD_PARTY.md`.
- A test that every URL host written in non-test source is listed in `SECURITY.md`.
- The listing draft of docs/PRODUCT.md §9 checked (summary at most 80 characters, no URL). The
  maintainer updates the Publik listing with `publish.md`; releases update it automatically.

## Files

- `app/src-tauri/tauri.conf.json` (bundle targets), `app/src-tauri/src/{updates.rs, autostart.rs}`
- `.github/workflows/release.yml`, `.github/workflows/ci.yml` (installer smoke)
- `scripts/release-check.{sh,ps1}`, `docs/releases/0.1.0.md`
- `RELEASING.md`, `README.md`, `docs/HANDBOOK.md`, `SECURITY.md`, `THIRD_PARTY.md`
- Tests: `app/src-tauri/tests/10_release.rs`, `crates/redpen-cli/tests/10_release_checks.rs`

## Interfaces

```rust
pub struct UpdateInfo { pub version: semver::Version, pub url: String }
pub async fn check_for_update(t: &dyn HttpTransport, current: &semver::Version,
                              enabled: bool, dev_build: bool) -> Option<UpdateInfo>;
```

Messages: tray "Redpen 0.5.0 is available"; release refusals "docs/releases/0.5.0.md is
missing.", "Version mismatch: tag 0.5.0, tauri.conf.json 0.4.2.", "Publik app token missing; see
docs/PUBLIK-INTEGRATION.md §2."

## Out of scope

- Code signing: it costs money, so the maintainer decides; until then `RELEASING.md` explains the
  warnings.
- Automatic updates (download and install).

## Design notes

- Decided: releases are cut by tags only; the workflow publishes nothing that failed on any runner.
- `RELEASING.md` covers tags, notes and what testers see: Windows SmartScreen ("Windows protected
  your PC": More info → Run anyway), Linux (make the AppImage executable, or install the `.deb`),
  and that some antivirus tools flag unsigned apps that send keystrokes. README gets the install section; the HANDBOOK is completed.
- Decided before implementation, so the shell, the command line, the workflows and their tests
  agree:
  - **Dependencies**, each checked against `deny.toml` on 2026-12-02: `tauri-plugin-autostart` 2.7
    (it brings `auto-launch`) and `semver` 1, both in the app crate; and the npm development
    package `@tauri-apps/cli` 2.x (Apache-2.0 OR MIT), which builds the bundles and is not
    shipped. Nothing is installed globally: the bundles are built with `npm --prefix app run
    tauri -- build`, a `tauri` script in `app/package.json`. The bundler downloads NSIS and the
    AppImage tools itself, so installers are built in CI only, never on a developer's computer.
    Autostart is called from Rust only; the window gets no new permission (`core:default` stays
    the only grant).
  - **Bundles** (`app/src-tauri/tauri.conf.json`): targets `nsis`, `appimage` and `deb`; the NSIS
    installer installs for the current user (no administrator) and bootstraps WebView2 with the
    download bootstrapper. The installed program is `redpen-app`; `publik-proof` is not bundled.
  - **The update check** (`app/src-tauri/src/updates.rs`):
    ```rust
    pub const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
    pub fn latest_release_url(repository: &str) -> Option<String>;
    //   "https://github.com/<owner>/<name>" -> "https://api.github.com/repos/<owner>/<name>/releases/latest"
    pub fn tray_label(v: &semver::Version) -> String;            // "Redpen 0.5.0 is available"
    pub async fn check_for_update(t: &dyn HttpTransport, current: &semver::Version,
                                  enabled: bool, dev_build: bool) -> Option<UpdateInfo>;
    ```
    The address comes from the crate's `repository` field, so the owner is written in one place.
    The request is a `GET` with exactly two headers, `User-Agent: Redpen/<current>` and `Accept:
    application/vnd.github+json`, no body and no query. `tag_name` is read with or without a
    leading `v`; a version with a pre-release part is never offered; only a version greater than
    `current` is. `url` is the answer's `html_url`, accepted only when it is an `https` address
    on `github.com`; otherwise the result is `None`. Every failure (no connection, another
    status, a body that is not this shape) is `None`, with one `tracing` line that holds the
    kind only. `enabled` is the setting `ui.update_check`; `dev_build` is
    `cfg!(debug_assertions)`; with either against it no request is made. The app checks at start
    and then every `UPDATE_INTERVAL` through the injected sleeper. The tray item's id is
    `update`; a click opens `url` in the browser from the shell.
  - **Start with the system** (`app/src-tauri/src/autostart.rs`): `pub trait Autostart: Send +
    Sync { fn enable(&self) -> Result<(), String>; fn disable(&self) -> Result<(), String>; fn
    is_enabled(&self) -> bool; }` with the plugin behind it and a fake for the tests;
    `apply(a: &dyn Autostart, on: bool) -> Result<(), String>` calls `enable` or `disable` once,
    and nothing when the state is already as asked. The existing setting `ui.start_with_os`
    drives it; a change of it in `settings_update` calls `apply`. Labels in Settings → General:
    "Start Redpen when I sign in" and "Check for updates".
  - **The release check** is a command of the `redpen` binary, so it is tested like the others:
    `redpen release-check --version 0.5.0 [--root DIR]` (a leading `v` is accepted). In this
    order it looks for `docs/releases/<version>.md`; compares the version with `Cargo.toml`
    (`[workspace.package]`), `app/src-tauri/tauri.conf.json` and `app/package.json`; and reads
    `app/src-tauri/publik-app-token.txt`, which holds a token when a line that is not a comment
    starts with `pat_`. Every refusal goes to standard error, one a line, and the exit code is
    1; with none it prints `Release check passed for 0.5.0.` and exits 0. The sentences:
    "docs/releases/0.5.0.md is missing.", "Version mismatch: tag 0.5.0, tauri.conf.json 0.4.2."
    (the file is named `Cargo.toml`, `tauri.conf.json` or `package.json`; one line for each file
    that differs) and "Publik app token missing; see docs/PUBLIK-INTEGRATION.md §2."
    `scripts/release-check.sh <version>` and `scripts/release-check.ps1 <version>` only run that
    command from the repository root. The token's value is never printed.
  - **`release.yml`**, on a tag `v<version>` (and by hand with a version): the release check
    first; then `verify` on both runners; then the bundles (Windows: NSIS; Linux: AppImage and
    `.deb`); then a draft release whose notes are `docs/releases/<version>.md`, the upload, and
    publication only when every job before it is green. Only the last job may write
    (`contents: write`); the others read. The sentence of the notes gate becomes the release
    check's ("… is missing.").
  - **The installer smoke** runs in `ci.yml` on every push to `main`, as two jobs.
    `installer-windows`: build the NSIS installer, install it silently with `/S /D=<a temporary
    folder>`, run `redpen-app.exe --smoke` there (exit 0), uninstall silently, and check the
    folder is gone. `installer-linux`: build the AppImage and the `.deb`, then run the AppImage
    with `--smoke` under `dbus-run-session` and `xvfb-run` with `APPIMAGE_EXTRACT_AND_RUN=1` (the
    runners have no FUSE), exit 0.
  - **About** (`about_info` → `{version, licence, third_party: [{name, licence, used_for,
    section}]}`): the list is the table rows of `THIRD_PARTY.md`, parsed at build time by the app
    crate's build script and embedded; `licence` is "MIT OR Apache-2.0". The parser is one pure
    function, `parse_third_party(markdown: &str) -> Vec<ThirdParty>`, in
    `crates/redpen-core/src/about.rs`, used by the build script and by the test that compares the
    About list with the file: a row is a table line under a `## ` heading (its `section`) that is
    neither the header nor the rule line; the first cell is `name`, the cell headed `Licence` is
    `licence`, the last cell is `used_for`, each trimmed, with backticks kept.
  - **Hosts.** The test of acceptance 11 reads every `https://` or `http://` literal in
    `crates/*/src`, `app/src` and `app/src-tauri/src` (files and modules that are tests left
    out), takes its host, and requires that host to be written in `SECURITY.md`. Hosts on the
    reserved example domains (`example.com`, `example.org`, `example.net`, anything under
    `.example`, `.invalid` or `.test`) are left out. `SECURITY.md` gains `api.github.com` (the
    update check) and `github.com` (the release page the tray opens).
  - **Versions** stay 0.1.0 in the three files; `docs/releases/0.1.0.md` holds the notes of the
    first release, with the known limits of each module's manual list.
  - **Not done by this module, on purpose**: no tag is pushed, no release is created, and the
    listing is not changed; the release check refuses anyway until the token exists.
- Decided during implementation:
  - **One program in the installers.** The bundler packs every program the app package builds,
    and it finds the ones under `src/bin/` by itself. The maintainer's proof therefore moved to
    `app/src-tauri/tools/publik-proof.rs` and needs the feature `maintainer-tools`, which is on
    by default (so `scripts/publik-proof.sh` and `cargo test` are unchanged). The bundle build
    is `npm --prefix app run tauri -- build --bundles <list> --features tauri/custom-protocol --
    --no-default-features`: the default features are off, and the feature named is the one the
    bundler turns on for every build anyway, written out so that it works from an explicit list
    and leaves a program whose feature is not in it out of the installer. Both installer jobs
    check it: no `publik-proof.exe` in the installed folder, no `publik-proof` in the `.deb`.
  - **The update check in the app.** `updates::keep_checking(transport, sleeper, current,
    dev_build, enabled, on_update)` is the loop: a check at start, then one after every
    `UPDATE_INTERVAL` of the injected sleeper. `enabled` is read before each check, so turning
    "Check for updates" off or on takes effect at the next one without a restart. A development
    build returns before the first check, and a `--smoke` run does not start the loop at all, so
    neither sends anything. One check waits 15 seconds for an answer. A build-metadata part
    (`0.4.0+build.7`) does not make a version newer (Semantic Versioning §10). The log line of a
    failure is `update_check_failed` with `kind` one of `offline`, `timeout`, `tls`,
    `unrecorded`, `status`, `body`, `tag`, `link`; a newer version logs `update_available`
    without the version or the address. `html_url` is refused when it holds a space or a control
    character, as well as when it is not `https` on `github.com`.
  - **The tray item** is the first line of the menu, above Open Settings, added when a newer
    version is found and kept until Redpen quits; the balance line keeps its place after Open
    Settings. A click hands the address the check accepted to the system browser through the
    same opener the publik account links use. The window never sees the address.
  - **Start with the system.** The plugin is registered under the name `Redpen` and called only
    through `autostart::PluginAutostart`; a failure of the plugin is passed on as the word
    `enable` or `disable`, because its own text may hold a path. `settings_update` calls `apply`
    only when `ui.start_with_os` changes, before `settings.json` is written: a refusal by the
    system is the error `{kind: "Invalid", field: "ui.start_with_os", message: "Redpen could not
    change whether it starts when you sign in. Try again."}`, nothing of the patch is kept, and
    a `settings.json` that cannot be written puts the system back as it was. At start a release
    build makes the system agree with the setting once (`SettingsService::sync_autostart`), so a
    Redpen that was installed again still starts at sign-in when the setting says so; a
    development build and a `--smoke` run leave the system alone.
  - **About.** The build script compiles `crates/redpen-core/src/about.rs` by its path, not the
    whole core, so the core is not built a second time for the build; that file therefore uses
    only the standard library and `serde`'s derive, and `serde` is a build dependency of the app
    crate. The rows are written to `$OUT_DIR/third_party.rs` and the build is run again when
    `THIRD_PARTY.md` changes. `licence` is the crate's `license` field. A table without a
    `Licence` column gives rows with an empty `licence`. The screen groups the rows under their
    headings in the file's order and shows the words without the file's backticks; when the
    command gives no answer it still shows the name and the licence.
  - **The release check.** Beyond the three sentences: a file that cannot be read or has no
    version gives "Version mismatch: tag 0.5.0, Cargo.toml has no version."; a token line is
    `pat_` followed by at least one character; a missing token file counts as no token.
    `--version` takes `major.minor.patch` with an optional pre-release or build part, and
    anything else (a path among them) is a usage error with exit code 2, like a missing
    `--version` or an unknown argument.
  - **`release.yml`.** Four jobs, each needing the ones before it: `check` (on
    `ubuntu-latest`), `verify` (both runners, as `ci.yml` runs it), `bundle` (both runners) and
    `publish`. The installers travel from `bundle` to `publish` as artifacts of the run, kept
    seven days. `publish` runs only for a pushed tag, with the GitHub command-line tool that the
    runners carry: `gh release create --draft --verify-tag` with the notes file, `gh release
    upload`, then `gh release edit --draft=false`. Started by hand, the workflow checks,
    verifies and builds, and publishes nothing. A run that fails after the draft was made leaves
    the draft, which is deleted by hand; a tag is never moved.
  - **The installer smoke.** Both jobs run on a push to `main` and by hand, not for a pull
    request. On Windows the programs are started with `Start-Process` and the exit code is read
    from the process, because a release build has no console; the installed app gets 90 seconds
    for `--smoke`; after the silent uninstall the job waits up to 60 seconds for the folder to
    go, since the uninstaller finishes from a copy of itself. On Linux the AppImage runs with
    the two WebKit variables the launch smoke already sets, within 120 seconds; the `.deb` is
    read with `dpkg-deb --contents` (it holds `usr/bin/redpen-app`) and not installed.
  - **Documents.** `SECURITY.md` names `api.github.com` and `github.com` and says what the
    update request carries and that start at sign-in sends nothing; `docs/ARCHITECTURE.md` §8
    says the same in short. `THIRD_PARTY.md` gains, besides the three dependencies, the release
    workflow's actions and tools and what an installer holds that is not Redpen's own: the NSIS
    installer code, the AppImage runtime, and a note that the WebView2 runtime is fetched from
    Microsoft and not packed. The HANDBOOK's sentence that Redpen sends nothing when it starts
    now says that nothing of the user's is sent and names the update check.
  - **Icons** stay the generated placeholders; designed icons are not part of this module's
    Scope. **The app identifier** stays `org.redpen.app` (ADR-0001 left it to this module): the
    installers key on it, so it is not changed after the first release.
  - **publik API.** This module makes no publik API call and changes nothing in `publik.rs`;
    the release check only looks whether the app token is there.
  - **What only CI can show.** No installer was built during implementation, because the
    bundler downloads its tools. The bundle configuration, the bundler's command line and both
    installer jobs are first proved by the CI run of the commit that adds them.

## Acceptance tests

Code tests in `app/src-tauri/tests/10_release.rs` and `crates/redpen-cli/tests/10_release_checks.rs`;
CI jobs for installers.

1. `check_for_update` with current 0.4.0 and a fake answer `{"tag_name": "v0.5.0", "html_url":
   "https://github.com/example/redpen/releases/tag/v0.5.0"}` → `Some(0.5.0)`; `v0.4.0` → `None`;
   `v0.4.0-beta.1` → `None`; a malformed body → `None` and no error shown.
2. `enabled: false` or `dev_build: true` → no request.
3. The update request's headers are exactly `User-Agent` and `Accept`; no query string, cookie or
   authorisation.
4. The autostart toggle calls the fake plugin's enable and disable once each.
5. `scripts/release-check` with a missing notes file, a version mismatch and the placeholder token
   file → each refusal message, exit code 1.
6. `Cargo.toml`, `tauri.conf.json` and `app/package.json` carry the same version.
7. The listing summary in docs/PRODUCT.md §9 has at most 80 characters and no `http`.
8. Windows installer smoke: `/S /D=<temp>` installs, `redpen-app --smoke` exits 0, silent uninstall
   exits 0 and removes the folder.
9. The AppImage runs `--smoke` under `xvfb-run` and exits 0.
10. The About screen's list equals the rows parsed from `THIRD_PARTY.md`.
11. Every host in an `https://` or `http://` literal in `crates/*/src`, `app/src` and
    `app/src-tauri/src` (`publikhq.com`, `api.search.brave.com`, `api.github.com`, `localhost`, and
    any other) appears in
    `SECURITY.md`.

## Status

Done (2026-12-03)
