# Run from the Windows account that owns the Obhod signing key.
$ErrorActionPreference = 'Stop'
$repo = 'github.com/ROYWOODEN/Obhod'
$vault = Join-Path ([Environment]::GetFolderPath('UserProfile')) '.tauri\obhod-updater'
$null = Get-Command gh -ErrorAction Stop
gh auth status --hostname github.com
if ($LASTEXITCODE -ne 0) { throw 'Sign in first with gh auth login --hostname github.com' }

$config = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../src-tauri/tauri.conf.json') -Raw | ConvertFrom-Json
$public = (Get-Content -LiteralPath (Join-Path $vault 'obhod.key.pub') -Raw).Trim()
if ($public -cne $config.plugins.updater.pubkey) { throw 'The local key differs from the embedded public key' }
$protected = (Get-Content -LiteralPath (Join-Path $vault 'password.dpapi') -Raw).Trim()
$password = ConvertTo-SecureString $protected
(Get-Content -LiteralPath (Join-Path $vault 'obhod.key') -Raw).Trim() | gh secret set TAURI_SIGNING_PRIVATE_KEY --repo $repo
if ($LASTEXITCODE -ne 0) { throw 'Could not save signing key in GitHub Actions secrets' }
[Net.NetworkCredential]::new('', $password).Password | gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --repo $repo
if ($LASTEXITCODE -ne 0) { throw 'Could not save key password in GitHub Actions secrets' }
Write-Output 'Both signing secrets configured for ROYWOODEN/Obhod.'
