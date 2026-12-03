#!/bin/sh
# Whether this repository can be released as <version> (RELEASING.md,
# docs/modules/10-packaging-and-release.md): sh scripts/release-check.sh 0.5.0
# A leading v is accepted, so a tag name works as it is.
#
# It only runs `redpen release-check` from the repository root. That command looks for
# docs/releases/<version>.md, compares the version with Cargo.toml, app/src-tauri/tauri.conf.json
# and app/package.json, and reads app/src-tauri/publik-app-token.txt. Every refusal is one line
# on standard error and the exit code is 1; with none it prints "Release check passed for
# <version>." and exits 0. The Release workflow runs it before it builds anything.

set -eu
cd "$(dirname "$0")/.."

if [ "$#" -ne 1 ]; then
  echo "usage: sh scripts/release-check.sh <version>" >&2
  exit 2
fi

exec cargo run -q -p redpen-cli -- release-check --version "$1"
