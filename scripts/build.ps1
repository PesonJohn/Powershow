# Run with pwsh -File scripts/build.ps1. No global rustup changes.
param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $localBin = Join-Path $PWD '.rust-local\toolchains\stable-x86_64-pc-windows-msvc\bin'
    if (Test-Path -LiteralPath "$localBin\cargo.exe") {
        $env:Path = "$localBin;$env:Path"
        $env:RUSTUP_HOME = "$PWD\.rust-local"
        $env:CARGO_HOME = "$PWD\.cargo-local"
        $env:npm_config_cache = "$PWD\.npm-local"
    }
    if ($Offline) {
        $env:CARGO_NET_OFFLINE = 'true'
        $env:npm_config_offline = 'true'
    }
    npm.cmd ci --no-audit --no-fund
    if ($LASTEXITCODE) { throw 'npm ci failed' }
    npm.cmd run release
    if ($LASTEXITCODE) { throw 'Build failed' }
    $out = Join-Path $PWD 'dist\PowerShow.exe'
    if (Get-Process -Name PowerShow -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $out }) {
        throw 'Build succeeded in target\release. Exit PowerShow from the tray before replacing dist\PowerShow.exe.'
    }
    New-Item -ItemType Directory -Path dist -Force | Out-Null
    Copy-Item -LiteralPath target\release\powershow.exe -Destination $out
    Get-Item -LiteralPath $out | Select-Object FullName,Length
} finally {
    Pop-Location
}
