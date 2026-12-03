# Module 10 references

Where the expected values of `app/src-tauri/tests/10_release.rs`,
`crates/redpen-cli/tests/10_release_checks.rs` and the fixtures in this folder come from. None of
them was taken from Redpen's own output: every one is a sentence, a rule or a number of
docs/modules/10-packaging-and-release.md, or a fixture that is true by construction. Nothing here
reaches the network: the update check runs against a scripted transport that keeps every request
it sees and has no answer for a second one.

## Sources

- **The spec**: the refusal sentences and exit codes of the release check, the tray label, the
  two request headers, the 24 hours between checks, the rules for `tag_name` and `html_url`, the
  row rule of `parse_third_party`, the reserved example domains of the host list, the bundle
  targets and the two installer jobs.
- **Semantic Versioning 2.0.0**, §9 and §11: a version with a hyphen part (`0.5.0-beta.1`) is a
  pre-release, and precedence compares major, minor and patch as numbers, so `0.10.0` is greater
  than `0.9.0` and `0.4.0` is not greater than `0.4.0`.
- **GitHub's REST API, "Get the latest release"**: the answer is a JSON object whose `tag_name`
  and `html_url` are strings, among many other fields. `releases-latest.fake.json` is a
  hand-written answer in that shape, for the invented repository `example/redpen`, with a few of
  the other fields so the test shows they are ignored.
- **RFC 2606 and RFC 6761**: `example.com`, `example.org`, `example.net`, `.example`, `.invalid`
  and `.test` are reserved and never resolve to a real service.

## Fixtures

- `third-party.md` and `third-party.expected.json`: a small file in the shape of
  `THIRD_PARTY.md`, with invented names, and the rows the spec's rule gives for it, written by
  hand. A row is a table line under a `## ` heading that is neither the header nor the rule
  line; `section` is the heading's text without the `## `; `name` is the first cell, `licence`
  the cell under the `Licence` header, `used_for` the last cell, each trimmed, backticks kept.
  The file has three tables (3, 4 and 3 columns) and a heading with no table, so the four
  expected rows exercise each part of the rule: surrounding spaces, a fourth column between
  `Licence` and the last cell, and a last column not headed "Used for".
- `releases-latest.fake.json`: see above. The other answers of the update check (an equal
  version, an older one, a pre-release, a malformed body, another status, an address that is not
  `https` on `github.com`) are written in the test beside the result the spec gives for each.
- The release check's folders are built by the test in a temporary directory: a `Cargo.toml`
  with `[workspace.package]`, `app/src-tauri/tauri.conf.json`, `app/package.json`,
  `docs/releases/<version>.md` and `app/src-tauri/publik-app-token.txt`. The token written there
  is put together at run time from invented characters, so the committed token file stays the
  only place a token can be; the test also checks that the command never prints it.

## Numbers checked by hand

- The listing summary of docs/PRODUCT.md §9, "Fix, rewrite or plagiarism-check text in any app
  on Windows and Linux.", has 70 characters (`printf '%s' "<summary>" | wc -m`); the limit is 80.
- 24 hours are 86,400 seconds.

## What only CI can show

Acceptance tests 8 and 9 install and start real installers, which are built in CI only. The code
tests read `.github/workflows/ci.yml` and `release.yml` and check that the jobs the spec
describes are written there (the silent install and uninstall, `--smoke`, `xvfb-run`, the
release check before anything else, one job with write access); the jobs themselves are the
test.
