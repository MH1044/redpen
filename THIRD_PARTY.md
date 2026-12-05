# Third-party software, models and data

Every direct dependency, with its licence and source. Transitive Rust dependencies are checked by
the licence gate (`deny.toml`) on every build. Models and datasets get a row here when a module
adds them.

## Rust crates (crates.io)

| Crate | Licence | Used for |
|---|---|---|
| tauri | Apache-2.0 OR MIT | The desktop shell: tray, windows, commands |
| tauri-build | Apache-2.0 OR MIT | Build-time setup of the Tauri crate |
| tauri-plugin-global-shortcut | Apache-2.0 OR MIT | The check shortcut, registered with the operating system from Rust only (module 06); it brings `tauri-plugin` (Apache-2.0 OR MIT), `global-hotkey` (Apache-2.0 OR MIT), `keyboard-types` (MIT OR Apache-2.0) and, on Linux, `x11rb` and `x11rb-protocol` (MIT OR Apache-2.0), `xkeysym` (MIT OR Apache-2.0 OR Zlib) and `gethostname` (Apache-2.0), which `x11rb` uses to find the X server's authorisation entry; Redpen never reads or sends the computer's name |
| tauri-plugin-autostart | Apache-2.0 OR MIT | Start with the system, opt-in and switched from Rust only (module 10): a per-user registry entry on Windows, a desktop entry in the autostart folder on Linux; it brings `auto-launch` (MIT) with `windows-registry` (MIT OR Apache-2.0) and `os_info` (MIT), and nothing of it reaches the network |
| semver | MIT OR Apache-2.0 | Comparing this build's version with the newest release's tag in the update check (module 10); already in the build through Tauri |
| async-trait | MIT OR Apache-2.0 | The async `HttpTransport` and `Sleeper` traits |
| harper-core | Apache-2.0 | Grammar, spelling and style checking on this computer, pinned at `=3.0.0` (module 01); it brings Harper's `harper-brill`, `harper-pos-utils` and `harper-thesaurus` (Apache-2.0) |
| unicode-segmentation | MIT OR Apache-2.0 | UAX #29 words: the 1,000-word text of the `check-speed` gate; a rewrite's word count, its `max_tokens`, the minimal-edit guard and the word diff (module 04) |
| unicode-normalization | MIT OR Apache-2.0 | NFKC, so a searched phrase and a result snippet compare alike whatever form their letters are written in (module 09); it brings `tinyvec` (Zlib OR Apache-2.0 OR MIT) |
| jsonschema | MIT | Every AI answer checked against its schema before use (module 04), built with default features off so it never fetches a remote `$ref` or reads a file; it brings `referencing`, `fancy-regex`, `fraction`, `email_address` and their companions under permissive licences the licence gate checks, among them `borrow-or-share` (MIT-0, MIT without the notice condition) through `fluent-uri` |
| regex | MIT OR Apache-2.0 | Redaction's patterns and the cleaning of AI answers (module 04); the source-hygiene test's patterns |
| similar | Apache-2.0 | Myers' diff for the word diff and the minimal-edit guard (module 04), called without a deadline so it never reads the clock |
| whatlang | MIT | Language keeping: whether a rewrite is in the language of its text (module 04) |
| reqwest | MIT OR Apache-2.0 | The production HTTP transport for every provider (module 02), with its default TLS: rustls, certificates checked against the operating system's store by `rustls-platform-verifier` (MIT OR Apache-2.0), cryptography from `aws-lc-rs` (ISC AND (Apache-2.0 OR ISC)) |
| rusqlite | MIT | `redpen.db`: the answer cache, daily usage and the sent log (module 02); with `bundled`, it compiles in SQLite itself through `libsqlite3-sys` (MIT), and SQLite's own source is in the public domain |
| secrecy | Apache-2.0 OR MIT | Keys that never print: header values, the resolved provider, `secrets.json` |
| serde | MIT OR Apache-2.0 | Serialisation of recordings, settings and command results |
| serde_json | MIT OR Apache-2.0 | JSON bodies, recordings and the command-line tool's output |
| sha2 | MIT OR Apache-2.0 | SHA-256 of canonical requests and of the answer cache's keys |
| thiserror | MIT OR Apache-2.0 | Error types with their messages |
| tokio | MIT | The async runtime (the command line's `chat` too) and the production `Sleeper`; on Linux (module 07) the one background thread the accessibility and portal calls run on |
| tracing | MIT | Log events without content: names, durations, sizes, error kinds and HTTP status codes (module 02) |
| windows | MIT OR Apache-2.0 | Capture on Windows (module 05), in `redpen-os`: UI Automation for password fields, process tokens for elevation, `SendInput` for Ctrl+C, Ctrl+V and Ctrl+Z, and the clipboard; in the app on Windows (module 03), `ShellExecuteW` to hand a publik account link to the system browser and `AttachConsole` so a release build's self-test line reaches the console it was started from, and (module 06) `ToUnicodeEx`, which tells whether a new check shortcut types a character on the keyboard layout in use; it brings Microsoft's `windows-core`, `windows-result`, `windows-strings`, `windows-link` and their companions (MIT OR Apache-2.0) |
| x11rb | MIT OR Apache-2.0 | Capture on Linux X11 (module 07), in `redpen-os` on Linux only: the window in front and its process from the window manager's properties, XTest for Ctrl+C, Ctrl+V and Ctrl+Z, XFixes to see a copy happen; written in Rust throughout, so no system X library is linked; version 0.14 beside the 0.13 that `arboard` and the global-shortcut plugin bring |
| arboard | MIT OR Apache-2.0 | The clipboard on Linux (module 07), in `redpen-os` on Linux only: saving and restoring text, HTML and images, and holding the selection until the restored contents are asked for; with its default `image-data` feature it brings `image` (MIT OR Apache-2.0) with the PNG and TIFF decoders and their companions, all under permissive licences the licence gate checks |
| atspi | Apache-2.0 OR MIT | Password fields on Linux (module 07), in `redpen-os` on Linux only: the role of the focused element, asked on the accessibility bus; it brings `atspi-common`, `atspi-connection` and `atspi-proxies` (Apache-2.0 OR MIT) and speaks D-Bus through `zbus` 5 and `zvariant` (MIT) with the `async-io` family (Apache-2.0 OR MIT) |
| ashpd | MIT | The check shortcut on Wayland (module 07), in `redpen-os` on Linux only: the desktop portal's GlobalShortcuts interface; built without default features, with `tokio` and `global_shortcuts` only, it speaks D-Bus through `zbus` 6 (MIT) |
| futures-util | MIT OR Apache-2.0 | Reading the stream of shortcut presses the desktop portal sends (module 07), in `redpen-os` on Linux only; already in the build through reqwest and Tauri |
| uuid | Apache-2.0 OR MIT | A random version 4 install id for publik API's `POST /installs` (module 03), in the app only; with its `v4` feature it draws on `getrandom` (MIT OR Apache-2.0), both already in the build through Tauri |
| ignore (tests only) | Unlicense OR MIT | The source-hygiene test's fallback walk, honouring `.gitignore` |
| libtest-mimic (tests only) | MIT OR Apache-2.0 | One test per golden case directory |
| proptest (tests only) | MIT OR Apache-2.0 | Generated texts with a fixed seed in the checking tests (module 01) |
| tempfile (tests only) | MIT OR Apache-2.0 | Temporary directories in tests |
| toml (tests only) | MIT OR Apache-2.0 | Reading `deny.toml` in tests |
| tracing-subscriber (tests only) | MIT | A capturing subscriber, so tests can prove no key reaches a log line (module 02; the app's publik API tests from module 03) |

## npm packages (registry.npmjs.org)

| Package | Licence | Used for |
|---|---|---|
| react, react-dom | MIT | The interface |
| @tauri-apps/api | Apache-2.0 OR MIT | Calling commands from the web view |
| @tauri-apps/cli | Apache-2.0 OR MIT | Building the installers in continuous integration (module 10): a development package, run as `npm --prefix app run tauri -- build`, not part of the app |
| vite, @vitejs/plugin-react | MIT | Building the front end |
| typescript | Apache-2.0 | Type checking |
| vitest, jsdom | MIT | Interface unit tests |
| @testing-library/react, @testing-library/dom, @testing-library/jest-dom | MIT | Rendering and querying components in tests |
| eslint, @eslint/js, typescript-eslint, eslint-plugin-react-hooks, eslint-plugin-react-refresh, globals | MIT | Lint |
| prettier | MIT | Formatting the front end |
| @types/node, @types/react, @types/react-dom | MIT | Type definitions |

## Build and CI tools (not shipped)

| Tool | Licence | Used for |
|---|---|---|
| cargo-deny | MIT OR Apache-2.0 | The Rust licence gate |
| actions/checkout, actions/setup-node | MIT | Continuous integration |
| Swatinem/rust-cache | MIT | Caching Cargo builds in continuous integration |
| taiki-e/install-action | Apache-2.0 OR MIT | Installing cargo-deny in continuous integration |
| actions/upload-artifact, actions/download-artifact | MIT | Carrying the installers from the jobs that build them to the job that publishes the release (module 10) |
| GitHub CLI (`gh`) | MIT | Drafting the release, uploading the installers and publishing it, in the Release workflow (module 10) |
| linuxdeploy and its AppImage plugin | MIT | Putting the AppImage together; the Tauri bundler downloads them in continuous integration (module 10) |

## Models

Redpen trains no model and ships no weights of its own; rewrites go to the provider the user chose.
Harper (module 01) compiles its own data into the crates it is built from, and Redpen ships it
unchanged as part of `harper-core`:

| Item | Licence | Source | Used for |
|---|---|---|---|
| Harper's part-of-speech tagger and noun-phrase chunker: Brill rule sets and a small Burn model (`finished_chunker/model.mpk`, about 0.8 MB) | Apache-2.0 | the `harper-brill` crate, 3.0.0, from the Harper project | Tagging words so Harper's grammar rules can match |
| Harper's thesaurus and word-frequency list | Apache-2.0 | the `harper-thesaurus` crate, 3.0.0, from the Harper project | Word-choice suggestions |
| Harper's curated English dictionary | Apache-2.0 | `harper-core` 3.0.0 | Spelling |

Harper's repository does not name the corpus its tagger and chunker were trained on.

## Datasets

None yet. The test corpora are written for this repository (CC0) at the module that first needs
them; the plagiarism corpus (module 09) quotes public-domain works, each with its source.

## Other

| Item | Licence | Note |
|---|---|---|
| `app/src-tauri/icons/*` | Project's own (MIT OR Apache-2.0) | Redpen's mark, a white pen nib on a red rounded square, drawn at every size by `scripts/make-icons.mjs` |
| NSIS (Nullsoft Scriptable Install System) | zlib/libpng; its LZMA module CPL-1.0 | The Windows installer and uninstaller are NSIS programs: the Tauri bundler downloads NSIS in continuous integration and builds them with it (module 10). The installer is compressed with LZMA, the bundler's default, so it carries NSIS's LZMA decompressor, which NSIS licenses under the Common Public License 1.0; the rest of the NSIS code in it is zlib/libpng |
| `nsis_tauri_utils` | MIT OR Apache-2.0 | A plugin from the Tauri project that the installer and uninstaller carry; the bundler downloads it with NSIS (module 10) |
| The AppImage runtime | MIT; it links in libfuse (LGPL-2.1), musl (MIT), squashfuse (BSD-2-Clause), zstd (BSD-3-Clause OR GPL-2.0) and zlib (Zlib) | The small program at the start of the Linux AppImage that mounts it and starts Redpen, from the AppImage project's type2-runtime; appimagetool adds it, through linuxdeploy's AppImage plugin, when the bundle is built (module 10). Its licence file names the libraries built into it; the AppImage project publishes its source |
| AppRun | MIT | The AppImage's entry program, from the AppImage project's AppImageKit, which the Tauri bundler downloads (module 10) |
| GTK 3, WebKitGTK and the libraries they need | LGPL-2.1-or-later for GTK; LGPL-2.1 and BSD-2-Clause for WebKitGTK; the others under their own licences | In the AppImage only: linuxdeploy copies them from the build system into it, with the Tauri bundler's GTK plugin, so the AppImage runs without them installed (it is about 74 MB larger than the .deb). The .deb asks the system for them instead (module 10) |
| Tauri's GStreamer plugin (`libgsttauriasset`) | MIT OR Apache-2.0 | Added by the Tauri bundler to the Linux packages so that the web view can play audio and video from the app's own files (module 10) |
| Microsoft Edge WebView2 Runtime | Microsoft's own terms | Not part of the installer: on a Windows 10 computer without it, the installer downloads Microsoft's bootstrapper, which installs it (module 10) |
