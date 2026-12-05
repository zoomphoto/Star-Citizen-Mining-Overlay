<#
.SYNOPSIS
    Builds the optimized release binary of SC Overlay at .\target\release\sc-overlay.exe.

.DESCRIPTION
    1. Stops any running sc-overlay.exe instance so the release binary can be overwritten cleanly.
    2. Builds the React/TypeScript UI bundle in ui/dist (embedded by Tauri into the exe).
    3. Optionally runs workspace tests (-Test).
    4. Compiles the optimized release binary (opt-level=3, thin LTO, stripped symbols) with
       firebase.local.env automatically embedded if present.
    5. Verifies .\target\release\sc-overlay.exe and optionally launches it (-Launch).

.EXAMPLE
    .\build-release.ps1
    .\build-release.ps1 -Launch
    .\build-release.ps1 -Test -Launch
    .\build-release.ps1 -SkipUi
#>
[CmdletBinding()]
param(
    [switch]$SkipUi,
    [switch]$Test,
    [switch]$Launch
)

$ErrorActionPreference = "Stop"
$RepoRoot = $PSScriptRoot
$ExePath = Join-Path $RepoRoot "target\release\sc-overlay.exe"
$UiDir = Join-Path $RepoRoot "ui"
$FirebaseEnv = Join-Path $RepoRoot "firebase.local.env"

function Invoke-Checked {
    param(
        [Parameter(Mandatory = $true)][string]$Label,
        [Parameter(Mandatory = $true)][scriptblock]$Action
    )
    Write-Host "`n==> $Label" -ForegroundColor Cyan
    & $Action
    if ($LASTEXITCODE -ne 0) {
        throw "$Label failed with exit code $LASTEXITCODE."
    }
}

Push-Location $RepoRoot
try {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()

    # 1. Stop any running sc-overlay instance so Windows doesn't lock target\release\sc-overlay.exe
    $running = Get-Process -Name "sc-overlay" -ErrorAction SilentlyContinue
    if ($running) {
        Write-Host "==> Stopping running sc-overlay.exe instance(s)..." -ForegroundColor Yellow
        $running | Stop-Process -Force
        Start-Sleep -Milliseconds 400
    }

    # 2. Report Firebase config embedding status (without leaking secrets)
    if (Test-Path $FirebaseEnv) {
        Write-Host "==> Found firebase.local.env (Firebase Team Sync config will be embedded)" -ForegroundColor Green
    } else {
        Write-Host "==> No firebase.local.env found (building without embedded Firebase defaults)" -ForegroundColor DarkGray
    }

    # 3. Build frontend UI embedded by Tauri
    if (-not $SkipUi) {
        Push-Location $UiDir
        try {
            if (-not (Test-Path (Join-Path $UiDir "node_modules"))) {
                Invoke-Checked "Installing UI dependencies (npm ci)" { npm ci }
            }
            Invoke-Checked "Building frontend UI (ui/dist)" { npm run build }
        } finally {
            Pop-Location
        }
    } else {
        Write-Host "`n==> Skipping UI build (-SkipUi)" -ForegroundColor DarkGray
    }

    # 4. Optional unit test gate
    if ($Test) {
        Invoke-Checked "Running workspace unit tests" { cargo test --workspace }
    }

    # 5. Build optimized release binary (opt-level=3, lto=thin, codegen-units=1, strip=symbols)
    Invoke-Checked "Building optimized release binary (sc-overlay.exe)" {
        cargo build --release --bin sc-overlay
    }

    if (-not (Test-Path $ExePath)) {
        throw "Expected release binary not found at $ExePath"
    }

    # 6. Smoke-check binary
    $versionOut = (& $ExePath --version | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw "Release binary smoke check failed with exit code $LASTEXITCODE."
    }

    $info = Get-Item $ExePath
    $sizeMb = [Math]::Round($info.Length / 1MB, 2)
    $sw.Stop()

    Write-Host "`nBuild succeeded in $([Math]::Round($sw.Elapsed.TotalSeconds, 1))s!" -ForegroundColor Green
    Write-Host "  Version : $versionOut"
    Write-Host "  Binary  : .\target\release\sc-overlay.exe ($sizeMb MB, $($info.LastWriteTime))"

    if ($Launch) {
        Write-Host "`n==> Launching .\target\release\sc-overlay.exe..." -ForegroundColor Cyan
        Start-Process -FilePath $ExePath -WorkingDirectory $RepoRoot
    } else {
        Write-Host "`nRun it anytime with: .\target\release\sc-overlay.exe" -ForegroundColor DarkCyan
    }
} finally {
    Pop-Location
}
