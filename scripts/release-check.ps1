# Whether this repository can be released as <version> (RELEASING.md,
# docs/modules/10-packaging-and-release.md), for Windows PowerShell 5.1: the same as
# scripts/release-check.sh. powershell -File scripts/release-check.ps1 0.5.0
# A leading v is accepted, so a tag name works as it is.
#
# It only runs `redpen release-check` from the repository root. Every refusal is one line on
# standard error and the exit code is 1; with none it prints "Release check passed for
# <version>." and exits 0. Native stderr is left alone (piping it through 2>&1 would make a
# success look like a failure).

param(
    [Parameter(Position = 0)]
    [string]$Version
)

$ErrorActionPreference = 'Continue'
Set-Location (Join-Path $PSScriptRoot '..')

if (-not $Version) {
    Write-Host 'usage: powershell -File scripts/release-check.ps1 <version>'
    exit 2
}

& cargo run -q -p redpen-cli -- release-check --version $Version
exit $LASTEXITCODE
