# Releasing

Releases are cut by pushing a tag, and only by that. The Release workflow
(`.github/workflows/release.yml`, `docs/modules/10-packaging-and-release.md`) then runs four
steps, each waiting for the one before it:

1. **check**: the release check (below). A refusal stops everything before anything is built.
2. **verify**: the full check, `scripts/verify.sh`, on `windows-latest` and `ubuntu-latest`.
3. **bundle**: the installers. Windows: an NSIS installer that installs for the current user,
   without administrator rights, and fetches the WebView2 runtime on a Windows 10 computer that
   lacks it. Linux: an AppImage and a `.deb`. There is no macOS build (ADR-0008).
4. **publish**: a draft GitHub release whose notes are `docs/releases/<version>.md`, the
   installers uploaded to it, and then publication. This job needs every job before it, so
   nothing that failed on any runner is published, and it is the only job that may write to the
   repository.

The workflow can also be started by hand with a version. It then checks, verifies and builds the
installers, which stay with the run as artifacts for seven days, and publishes nothing.

## One version, three places

The version lives in `Cargo.toml` under `[workspace.package]`, in `app/src-tauri/tauri.conf.json`
and in `app/package.json`. `redpen --version`, the About screen, the installers' names and the
update check's `User-Agent` report it.

## The release check

```sh
sh scripts/release-check.sh 0.5.0
```

PowerShell: `powershell -File scripts/release-check.ps1 0.5.0`. A leading `v` is accepted, so a
tag name works as it is. Both scripts only run `redpen release-check --version 0.5.0` from the
repository root. It prints `Release check passed for 0.5.0.` and exits 0, or prints every
refusal, one a line, and exits 1:

| Refusal | What to do |
|---|---|
| `docs/releases/0.5.0.md is missing.` | Write the release notes (step 1 below) |
| `Version mismatch: tag 0.5.0, tauri.conf.json 0.4.2.` | Set the same version in the file named: `Cargo.toml`, `tauri.conf.json` or `package.json`; one line for each file that differs |
| `Publik app token missing; see docs/PUBLIK-INTEGRATION.md §2.` | The maintainer adds the app token to `app/src-tauri/publik-app-token.txt` once (a line starting with `pat_`); without it an installed Redpen could not set up publik API |

The token's value is never printed.

## Steps

1. Write the notes: `docs/releases/<version>.md`, with what is new, what is known not to work,
   and the result of the manual checklist in `docs/TESTING.md` §8 on Windows and Linux. While
   the installers are unsigned, the notes repeat "What a tester sees" below.
2. Set the version in the three places above. `cargo check` then updates `Cargo.lock`, and
   `npm install --prefix app --package-lock-only` updates `app/package-lock.json`.
3. `sh scripts/release-check.sh <version>` passes and `sh scripts/verify.sh` is green; then
   commit: `chore(release): v<version>`.
4. Push `main` and wait for CI, which also builds the installers, installs the Windows one
   silently into a temporary folder, starts the installed app with `--smoke`, uninstalls it, and
   starts the AppImage with `--smoke` (the jobs `installer-windows` and `installer-linux`).
5. Tag and push the tag: `git tag v<version>`, `git push origin v<version>`.
6. Watch the Release run to completion. A red run is fixed by the next commit and a new
   version; a tag is never moved, and a draft a failed run left behind is deleted by hand.

Installers are built by the workflows only: the bundler downloads NSIS and the AppImage tools,
so it is not run on a developer's computer.

## The publik listing

The listing on Publik is the maintainer's: it is made once with Publik's publish skill
(`publish.md`, `docs/PUBLIK-INTEGRATION.md` §2), from the listing draft in `docs/PRODUCT.md` §9.
A test keeps that draft's summary at 80 characters or fewer and free of addresses. After that,
Publik reads the repository's public releases itself and a new release reaches the listing
within a day; the Release workflow sends Publik nothing.

## What a tester sees with an unsigned installer

Installers are unsigned until a signing certificate exists; a certificate costs money, so
getting one is the maintainer's decision.

- **Windows**: SmartScreen shows "Windows protected your PC". Click **More info**, then
  **Run anyway**. The installer then runs normally and asks for no administrator password. Some
  antivirus tools flag unsigned apps that send keystrokes; Redpen types into other apps on
  Accept, so a warning there is expected until the installer is signed.
- **Linux**: mark the AppImage executable (`chmod +x Redpen_<version>_amd64.AppImage`) and run
  it, or install the `.deb` with the package manager
  (`sudo apt install ./Redpen_<version>_amd64.deb`).

There is no macOS build (ADR-0008). Testers are told all of this in the release notes of every
unsigned release.

## Updates

Redpen does not update itself. Once a day an installed Redpen asks the public releases feed
which version is the newest (`SECURITY.md` lists exactly what that request carries); when it is
newer, the tray menu gains "Redpen 0.5.0 is available", which opens the release page in the
browser. Only a published release with a plain version (`v0.5.0`, not `v0.5.0-beta.1`) is
offered. Installing the new version over the old one keeps the settings.
