# Run from a local interactive Windows desktop. Never enter a credential in this shell.
$ErrorActionPreference = "Stop"
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    Write-Host "Approve the first Windows prompt, then cancel the second. This does not access saved passwords."
    $env:FLOE_INTERACTIVE_CONSENT = "approve-then-cancel"
    cargo test --locked --lib vault::platform::interactive_consent -- --ignored --exact --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw "The consent check did not pass." }
} finally {
    Remove-Item -LiteralPath Env:FLOE_INTERACTIVE_CONSENT -ErrorAction SilentlyContinue
    Pop-Location
}
