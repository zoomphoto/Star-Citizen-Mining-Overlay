<#
.SYNOPSIS
    Builds Windows and Linux (via WSL2) release binaries locally and publishes them
    directly to GitHub Releases — using 0 GitHub Actions minutes.

.DESCRIPTION
    One-time prerequisites:
      1. Linux builds via WSL2: run `.\release.ps1 -SetupWsl` once to install Rust and
         GTK/WebKitGTK/Wayland/X11 dev libraries in your WSL2 Ubuntu distro.
      2. GitHub Release upload auth (pick one):
         - Copy `github.local.env.example` to `github.local.env` (gitignored) and set
           `GITHUB_TOKEN=<fine-grained PAT with Contents: Read & write>`, OR
         - Set `$env:GITHUB_TOKEN`, OR
         - Sign in with GitHub CLI (`gh auth login`).

    Release workflow (`.\release.ps1 -Version 0.1.0`):
      1. Validates semver version, clean git working tree, branch sync, and auth.
      2. Runs workspace tests locally (unless -SkipTest).
      3. Builds the React/TypeScript UI bundle (`ui/dist`) once (unless -SkipUi).
      4. Builds the Windows release binary natively (`target\release\sc-overlay.exe`)
         with `firebase.local.env` embedded if present.
      5. Builds the Linux release binary inside WSL2 (`$WslDistro`) with
         `firebase.local.env` embedded if present, and packages the `.tar.gz` bundle
         with executable permissions preserved.
      6. Packages Windows `.exe`, Windows `.zip`, Linux `.tar.gz`, and `SHA256SUMS.txt`
         into `dist\release-vX.Y.Z\assets\`.
      7. Syncs version numbers (`Cargo.toml`, `Cargo.lock`, `tauri.conf.json`,
         `ui/package.json`, `ui/package-lock.json`), commits, tags `vX.Y.Z`, pushes
         to `origin`, and uploads all assets directly to GitHub Releases.

.EXAMPLE
    # One-time setup for local Linux builds in WSL2 Ubuntu
    .\release.ps1 -SetupWsl

    # Preview what a release will do (no files modified, no build, no upload)
    .\release.ps1 -Version 0.1.0 -DryRun

    # Build Windows + Linux locally, tag v0.1.0, and upload to GitHub Releases
    .\release.ps1 -Version 0.1.0

    # Build & package locally into dist\release-v0.1.0\assets without tagging/uploading
    .\release.ps1 -Version 0.1.0 -NoUpload

    # Build Windows-only release now, then attach Linux binary later
    .\release.ps1 -Version 0.1.0 -WindowsOnly
    .\release.ps1 -Version 0.1.0 -LinuxOnly -AttachExisting
#>
[CmdletBinding(DefaultParameterSetName = "Release")]
param(
    [Parameter(Mandatory = $true, ParameterSetName = "Release")]
    [string]$Version,

    [Parameter(Mandatory = $true, ParameterSetName = "SetupWsl")]
    [switch]$SetupWsl,

    [string]$WslDistro = "Ubuntu",

    [Parameter(ParameterSetName = "Release")]
    [string]$Branch = "main",

    [Parameter(ParameterSetName = "Release")]
    [switch]$WindowsOnly,

    [Parameter(ParameterSetName = "Release")]
    [switch]$LinuxOnly,

    [Parameter(ParameterSetName = "Release")]
    [switch]$SkipTest,

    [Parameter(ParameterSetName = "Release")]
    [switch]$SkipUi,

    [Parameter(ParameterSetName = "Release")]
    [switch]$NoUpload,

    [Parameter(ParameterSetName = "Release")]
    [switch]$AttachExisting,

    [Parameter(ParameterSetName = "Release")]
    [switch]$UploadOnly,

    [Parameter(ParameterSetName = "Release")]
    [string]$Notes,

    [Parameter(ParameterSetName = "Release")]
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$RepoRoot = $PSScriptRoot
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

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

function Run-WslScript {
    param(
        [Parameter(Mandatory = $true)][string]$Distro,
        [Parameter(Mandatory = $true)][string]$ScriptContent
    )
    $tmpFile = Join-Path ([System.IO.Path]::GetTempPath()) ("sc-overlay-wsl-" + [Guid]::NewGuid().ToString("N") + ".sh")
    try {
        $lfContent = $ScriptContent -replace "`r`n", "`n"
        [System.IO.File]::WriteAllText($tmpFile, $lfContent, $Utf8NoBom)
        $wslScriptPath = (& wsl -d $Distro -- wslpath -u ($tmpFile -replace '\\', '/')).Trim()
        if ($LASTEXITCODE -ne 0 -or -not $wslScriptPath) {
            throw "Failed to translate temp script path in WSL distro '$Distro'."
        }
        & wsl -d $Distro -- bash $wslScriptPath
        if ($LASTEXITCODE -ne 0) {
            throw "WSL script failed with exit code $LASTEXITCODE."
        }
    } finally {
        if (Test-Path $tmpFile) {
            Remove-Item $tmpFile -Force -ErrorAction SilentlyContinue
        }
    }
}

function Parse-DotEnvFile {
    param([string]$Path)
    $map = @{}
    if (-not (Test-Path $Path)) { return $map }
    foreach ($rawLine in [System.IO.File]::ReadAllLines($Path)) {
        $line = $rawLine.Trim()
        if (-not $line -or $line.StartsWith('#')) { continue }
        $idx = $line.IndexOf('=')
        if ($idx -lt 1) { continue }
        $k = $line.Substring(0, $idx).Trim()
        $v = $line.Substring($idx + 1).Trim()
        if (($v.StartsWith('"') -and $v.EndsWith('"') -and $v.Length -ge 2) -or
            ($v.StartsWith("'") -and $v.EndsWith("'") -and $v.Length -ge 2)) {
            $v = $v.Substring(1, $v.Length - 2)
        }
        if ($k -and $v) { $map[$k] = $v }
    }
    return $map
}

function Resolve-GitHubAuth {
    param([string]$RepoRootPath)
    foreach ($envName in @("GITHUB_TOKEN", "GH_TOKEN")) {
        $val = [System.Environment]::GetEnvironmentVariable($envName)
        if ($val -and $val.Trim() -and $val.Trim() -ne "github_pat_replace_me") {
            return @{ Mode = "Token"; Token = $val.Trim(); Source = "`$env:$envName" }
        }
    }

    $localEnvPath = Join-Path $RepoRootPath "github.local.env"
    $vars = Parse-DotEnvFile -Path $localEnvPath
    foreach ($key in @("GITHUB_TOKEN", "GH_TOKEN")) {
        if ($vars.ContainsKey($key) -and $vars[$key] -and $vars[$key] -ne "github_pat_replace_me") {
            return @{ Mode = "Token"; Token = $vars[$key]; Source = "github.local.env ($key)" }
        }
    }

    $ghCmd = Get-Command "gh" -ErrorAction SilentlyContinue
    if ($ghCmd) {
        & gh auth status *> $null
        if ($LASTEXITCODE -eq 0) {
            return @{ Mode = "GhCli"; Source = "gh CLI" }
        }
    }

    return $null
}

function Get-GitHubOwnerRepo {
    param([string]$RemoteUrl)
    if ($RemoteUrl -match '^https://github\.com/([^/]+/[^/]+?)(?:\.git)?$') {
        return $Matches[1]
    }
    if ($RemoteUrl -match '^git@github\.com:([^/]+/[^/]+?)(?:\.git)?$') {
        return $Matches[1]
    }
    return $null
}

function Update-FileRegex {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Pattern,
        [Parameter(Mandatory = $true)][string]$Replacement,
        [switch]$ReplaceAll
    )
    $content = [System.IO.File]::ReadAllText($Path)
    $regex = New-Object System.Text.RegularExpressions.Regex($Pattern)
    if (-not $regex.IsMatch($content)) {
        throw "Failed to locate version pattern in $Path"
    }
    if ($ReplaceAll) {
        $updated = $regex.Replace($content, $Replacement)
    } else {
        $updated = $regex.Replace($content, $Replacement, 1)
    }
    if ($updated -ne $content) {
        [System.IO.File]::WriteAllText($Path, $updated, $Utf8NoBom)
        return $true
    }
    return $false
}

function Publish-GitHubReleaseApi {
    param(
        [Parameter(Mandatory = $true)][string]$OwnerRepo,
        [Parameter(Mandatory = $true)][string]$Token,
        [Parameter(Mandatory = $true)][string]$Tag,
        [Parameter(Mandatory = $true)][bool]$IsPrerelease,
        [string]$CustomNotes,
        [Parameter(Mandatory = $true)][string]$AssetsDir
    )
    $apiHeaders = @{
        Authorization          = "Bearer $Token"
        Accept                 = "application/vnd.github+json"
        "X-GitHub-Api-Version" = "2022-11-28"
        "User-Agent"           = "sc-overlay-release-script"
    }

    $release = $null
    $tagUrl = "https://api.github.com/repos/$OwnerRepo/releases/tags/$Tag"
    try {
        $release = Invoke-RestMethod -Method Get -Uri $tagUrl -Headers $apiHeaders
        Write-Host "==> Found existing GitHub Release for $Tag (id: $($release.id)); updating assets..." -ForegroundColor Yellow
    } catch {
        $statusCode = $null
        if ($_.Exception.Response) {
            $statusCode = [int]$_.Exception.Response.StatusCode
        }
        if ($statusCode -ne 404) {
            throw "Failed querying GitHub Release '$Tag' (HTTP $statusCode): $($_.Exception.Message)"
        }
    }

    if (-not $release) {
        Write-Host "`n==> Creating GitHub Release $Tag on $OwnerRepo..." -ForegroundColor Cyan
        $payload = @{
            tag_name   = $Tag
            name       = "SC Overlay $Tag"
            draft      = $false
            prerelease = $IsPrerelease
        }
        if ($CustomNotes) {
            $payload.body = $CustomNotes
            $payload.generate_release_notes = $false
        } else {
            $payload.generate_release_notes = $true
        }
        $jsonBody = $payload | ConvertTo-Json -Depth 5
        $createUrl = "https://api.github.com/repos/$OwnerRepo/releases"
        $release = Invoke-RestMethod -Method Post -Uri $createUrl -Headers $apiHeaders -ContentType "application/json; charset=utf-8" -Body $jsonBody
    }

    # Index existing assets by name so re-uploads replace cleanly
    $existingByName = @{}
    if ($release.assets) {
        foreach ($asset in $release.assets) {
            $existingByName[$asset.name] = $asset.id
        }
    }

    $assetFiles = Get-ChildItem -Path $AssetsDir -File | Sort-Object Name
    foreach ($file in $assetFiles) {
        if ($existingByName.ContainsKey($file.Name)) {
            $oldId = $existingByName[$file.Name]
            Write-Host "  Replacing existing asset $($file.Name)..." -ForegroundColor DarkYellow
            $delUrl = "https://api.github.com/repos/$OwnerRepo/releases/assets/$oldId"
            try {
                Invoke-RestMethod -Method Delete -Uri $delUrl -Headers $apiHeaders | Out-Null
            } catch {
                $sc = if ($_.Exception.Response) { [int]$_.Exception.Response.StatusCode } else { 0 }
                if ($sc -eq 403) {
                    throw "GitHub returned 403 Forbidden deleting existing asset '$($file.Name)'. Your Personal Access Token needs 'Contents: Read and write' permission on '$OwnerRepo' (Fine-Grained PAT) or 'repo' scope (Classic PAT). Update your token in github.local.env, then re-run with -UploadOnly to upload without rebuilding."
                }
                throw
            }
        }

        $sizeMb = [Math]::Round($file.Length / 1MB, 2)
        Write-Host "  Uploading $($file.Name) ($sizeMb MB)..." -ForegroundColor Cyan
        $encodedName = [Uri]::EscapeDataString($file.Name)
        $uploadUrl = "https://uploads.github.com/repos/$OwnerRepo/releases/$($release.id)/assets?name=$encodedName"
        try {
            Invoke-RestMethod `
                -Method Post `
                -Uri $uploadUrl `
                -Headers $apiHeaders `
                -ContentType "application/octet-stream" `
                -InFile $file.FullName `
                -TimeoutSec 300 | Out-Null
        } catch {
            $sc = if ($_.Exception.Response) { [int]$_.Exception.Response.StatusCode } else { 0 }
            if ($sc -eq 403) {
                throw "GitHub returned 403 Forbidden uploading '$($file.Name)'. Your Personal Access Token needs 'Contents: Read and write' permission on '$OwnerRepo' (Fine-Grained PAT) or 'repo' scope (Classic PAT). Update your token in github.local.env, then re-run with -UploadOnly to upload without rebuilding."
            }
            throw
        }
    }

    return $release.html_url
}

function Publish-GitHubReleaseGhCli {
    param(
        [Parameter(Mandatory = $true)][string]$OwnerRepo,
        [Parameter(Mandatory = $true)][string]$Tag,
        [Parameter(Mandatory = $true)][bool]$IsPrerelease,
        [string]$CustomNotes,
        [Parameter(Mandatory = $true)][string]$AssetsDir
    )
    $assetPaths = @(Get-ChildItem -Path $AssetsDir -File | Sort-Object Name | ForEach-Object { $_.FullName })
    & gh release view $Tag --repo $OwnerRepo *> $null
    if ($LASTEXITCODE -eq 0) {
        Invoke-Checked "Uploading/updating assets on existing GitHub Release $Tag" {
            gh release upload $Tag @assetPaths --repo $OwnerRepo --clobber
        }
    } else {
        $argsList = @("release", "create", $Tag) + $assetPaths + @("--repo", $OwnerRepo, "--verify-tag", "--title", "SC Overlay $Tag")
        if ($CustomNotes) {
            $argsList += @("--notes", $CustomNotes)
        } else {
            $argsList += "--generate-notes"
        }
        if ($IsPrerelease) {
            $argsList += "--prerelease"
        }
        Invoke-Checked "Creating GitHub Release $Tag via gh CLI" {
            & gh @argsList
        }
    }
    return "https://github.com/$OwnerRepo/releases/tag/$Tag"
}

# ============================================================================
# Mode 1: One-time WSL2 Ubuntu setup for local Linux builds
# ============================================================================
if ($SetupWsl) {
    Write-Host "==> Setting up local Linux build environment in WSL2 distro '$WslDistro'..." -ForegroundColor Cyan
    Write-Host "    (You may be prompted for your WSL Ubuntu sudo password.)" -ForegroundColor Yellow

    $setupScript = @'
set -euo pipefail
echo "==> Installing Linux build dependencies (GTK3, WebKitGTK 4.1, Wayland, X11, OpenGL)..."
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential \
  pkg-config \
  curl \
  ca-certificates \
  libwayland-dev \
  libxkbcommon-dev \
  libx11-dev \
  libxcursor-dev \
  libxi-dev \
  libxrandr-dev \
  libgl1-mesa-dev \
  libgtk-3-dev \
  libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev

if [ -f "$HOME/.cargo/env" ]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "==> Installing Rust stable toolchain via rustup..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
else
  echo "==> Rust already installed: $(rustc --version)"
fi

echo "==> Verifying toolchain..."
rustc --version
cargo --version
pkg-config --modversion gtk+-3.0 webkit2gtk-4.1 wayland-client x11
echo "==> WSL2 Linux build environment is ready!"
'@
    Run-WslScript -Distro $WslDistro -ScriptContent $setupScript
    Write-Host "`nWSL2 setup complete! You can now build Windows + Linux releases with:" -ForegroundColor Green
    Write-Host "  .\release.ps1 -Version 0.1.0" -ForegroundColor Cyan
    return
}

# ============================================================================
# Mode 2: Local Build + Package + GitHub Release Upload
# ============================================================================
if ($WindowsOnly -and $LinuxOnly) {
    throw "Cannot specify both -WindowsOnly and -LinuxOnly."
}
$BuildWindows = -not $LinuxOnly
$BuildLinux = -not $WindowsOnly

$SemVer = $Version.Trim() -replace '^[vV]', ''
if ($SemVer -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') {
    throw "Invalid version '$Version'. Expected semantic version like 0.1.0 or 0.2.0-beta.1."
}
$Tag = "v$SemVer"
$IsPrerelease = $SemVer.Contains('-')

Push-Location $RepoRoot
try {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()

    $originUrl = (& git remote get-url origin).Trim()
    $ownerRepo = Get-GitHubOwnerRepo -RemoteUrl $originUrl
    if (-not $ownerRepo) {
        throw "Could not parse GitHub owner/repo from origin remote '$originUrl'."
    }

    # Check GitHub upload auth upfront so we fail fast before compiling
    $ghAuth = $null
    if (-not $NoUpload) {
        $ghAuth = Resolve-GitHubAuth -RepoRootPath $RepoRoot
        if (-not $ghAuth -and -not $DryRun) {
            throw @"
No GitHub upload authentication found.
Configure ONE of the following before uploading a release:
  1. Copy github.local.env.example to github.local.env (gitignored) and set:
       GITHUB_TOKEN=github_pat_...
     (Create a Fine-Grained PAT with Contents: Read and write for $ownerRepo at
      https://github.com/settings/personal-access-tokens/new)
  2. Or set `$env:GITHUB_TOKEN in this PowerShell session
  3. Or install GitHub CLI and run: gh auth login
(Or pass -NoUpload to only build & package locally into dist\release-$Tag\assets\.)
"@
        }
    }

    # Check git state (skipped when attaching additional binaries to an existing release)
    $cargoTomlPath = Join-Path $RepoRoot "Cargo.toml"
    $tauriConfPath = Join-Path $RepoRoot "crates\iris-app\tauri.conf.json"
    $uiPkgPath = Join-Path $RepoRoot "ui\package.json"
    $uiLockPath = Join-Path $RepoRoot "ui\package-lock.json"

    $cargoToml = [System.IO.File]::ReadAllText($cargoTomlPath)
    if ($cargoToml -notmatch '(?m)^\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"') {
        throw "Could not find [workspace.package] version in Cargo.toml"
    }
    $currentVersion = $Matches[1]

    if (-not $AttachExisting) {
        $currentBranch = (& git rev-parse --abbrev-ref HEAD).Trim()
        if ($LASTEXITCODE -ne 0) { throw "Failed to determine current git branch." }
        if ($currentBranch -ne $Branch) {
            throw "Current branch is '$currentBranch', expected '$Branch'. Switch to '$Branch' or pass -Branch '$currentBranch'."
        }

        $dirty = (& git status --porcelain | Out-String).Trim()
        if ($dirty) {
            throw "Working tree is not clean. Commit or stash changes before releasing:`n$dirty"
        }

        if (-not $NoUpload) {
            Invoke-Checked "Fetching latest refs and tags from origin" {
                git fetch origin --tags
            }
            $counts = (& git rev-list --left-right --count "origin/$Branch...HEAD").Trim() -split '\s+'
            if ($LASTEXITCODE -eq 0 -and $counts.Count -eq 2) {
                $behind = [int]$counts[0]
                if ($behind -gt 0) {
                    throw "Local '$Branch' is behind 'origin/$Branch' by $behind commit(s). Run 'git pull --ff-only origin $Branch' first."
                }
            }
            $localTag = (& git tag -l $Tag | Out-String).Trim()
            $remoteTag = (& git ls-remote --tags origin "refs/tags/$Tag" | Out-String).Trim()
            if ($localTag -eq $Tag -or $remoteTag) {
                throw "Git tag '$Tag' already exists. Choose a newer version, or pass -AttachExisting to upload assets to the existing $Tag release."
            }
        }
    }

    # Check WSL2 Linux toolchain upfront before starting slow builds
    if ($BuildLinux -and -not $DryRun -and -not $UploadOnly) {
        Write-Host "`n==> Checking WSL2 ($WslDistro) Linux build toolchain..." -ForegroundColor Cyan
        $wslCheck = @'
set -e
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
MISSING=""
for cmd in cargo rustc gcc pkg-config tar; do
  command -v "$cmd" >/dev/null 2>&1 || MISSING="$MISSING $cmd"
done
for pkg in gtk+-3.0 webkit2gtk-4.1 wayland-client x11 xkbcommon gl ayatana-appindicator3-0.1 librsvg-2.0; do
  pkg-config --exists "$pkg" 2>/dev/null || MISSING="$MISSING $pkg"
done
if [ -n "$MISSING" ]; then
  echo "MISSING:$MISSING"
  exit 2
fi
echo "OK: $(rustc --version)"
'@
        try {
            Run-WslScript -Distro $WslDistro -ScriptContent $wslCheck
        } catch {
            throw @"
WSL2 distro '$WslDistro' is missing Rust or Linux GTK/WebKitGTK dev packages.
Run this once to install them automatically:
  .\release.ps1 -SetupWsl
(Or pass -WindowsOnly to build and upload only the Windows binary for now.)
"@
        }
    }

    $firebaseEnv = Join-Path $RepoRoot "firebase.local.env"
    $hasFirebase = Test-Path $firebaseEnv

    $releaseRoot = Join-Path $RepoRoot "dist\release-$Tag"
    $stageDir = Join-Path $releaseRoot "stage"
    $assetsDir = Join-Path $releaseRoot "assets"

    $targetsList = New-Object System.Collections.Generic.List[string]
    if ($BuildWindows) { $targetsList.Add("Windows x86_64") }
    if ($BuildLinux) { $targetsList.Add("Linux x86_64 (WSL2: $WslDistro)") }
    $targetsDisplay = $targetsList -join ", "

    Write-Host "`nLocal Release Plan (0 GitHub Actions minutes):" -ForegroundColor Green
    Write-Host "  Repository      : $ownerRepo"
    Write-Host "  Current version : $currentVersion"
    Write-Host "  Target version  : $SemVer (tag: $Tag, $(if ($IsPrerelease) { 'pre-release' } else { 'stable' }))"
    Write-Host "  Targets         : $targetsDisplay"
    Write-Host "  Firebase env    : $(if ($hasFirebase) { 'firebase.local.env found (will be embedded in builds)' } else { 'not found (building without embedded defaults)' })"
    Write-Host "  Upload to GH    : $(if ($NoUpload) { 'No (-NoUpload)' } elseif ($ghAuth) { "Yes (via $($ghAuth.Source))" } else { 'NOT CONFIGURED (set github.local.env or gh auth login)' })"
    Write-Host "  Output folder   : dist\release-$Tag\assets\"

    if ($DryRun) {
        Write-Host "`n[DryRun] No files, builds, commits, tags, or uploads were performed." -ForegroundColor Yellow
        return
    }

    # 1. Optional unit tests before modifying versions or compiling release builds
    if (-not $SkipTest -and -not $AttachExisting -and -not $UploadOnly) {
        Invoke-Checked "Running workspace unit tests" {
            cargo test --workspace
        }
    }

    # 2. Bump version files if target version differs (before building so --version matches!)
    $changedFiles = New-Object System.Collections.Generic.List[string]
    if (-not $AttachExisting -and -not $NoUpload -and -not $UploadOnly) {
        $cargoChanged = Update-FileRegex `
            -Path $cargoTomlPath `
            -Pattern '(?m)(^\[workspace\.package\][\s\S]*?^version\s*=\s*")[^"]+(")' `
            -Replacement "`${1}$SemVer`${2}"
        if ($cargoChanged) { $changedFiles.Add("Cargo.toml") }

        $tauriChanged = Update-FileRegex `
            -Path $tauriConfPath `
            -Pattern '("version"\s*:\s*")[^"]+(")' `
            -Replacement "`${1}$SemVer`${2}"
        if ($tauriChanged) { $changedFiles.Add("crates/iris-app/tauri.conf.json") }

        $uiPkgChanged = Update-FileRegex `
            -Path $uiPkgPath `
            -Pattern '("version"\s*:\s*")[^"]+(")' `
            -Replacement "`${1}$SemVer`${2}"
        if ($uiPkgChanged) { $changedFiles.Add("ui/package.json") }

        $uiLockChanged = Update-FileRegex `
            -Path $uiLockPath `
            -Pattern '("name"\s*:\s*"sc-overlay-ui",\r?\n\s*"version"\s*:\s*")[^"]+(")' `
            -Replacement "`${1}$SemVer`${2}" `
            -ReplaceAll
        if ($uiLockChanged) { $changedFiles.Add("ui/package-lock.json") }

        if ($cargoChanged) {
            Invoke-Checked "Updating Cargo.lock for workspace version $SemVer" {
                cargo update --workspace
            }
            $changedFiles.Add("Cargo.lock")
        }
    }

    if ($UploadOnly) {
        if (-not (Test-Path $assetsDir)) {
            throw "-UploadOnly specified, but $assetsDir does not exist. Run without -UploadOnly first."
        }
        $existingFiles = @(Get-ChildItem -Path $assetsDir -File)
        if ($existingFiles.Count -eq 0) {
            throw "-UploadOnly specified, but no asset files were found in $assetsDir."
        }
        Write-Host "`n==> Reusing $($existingFiles.Count) pre-built asset(s) from dist\release-$Tag\assets\ (-UploadOnly)" -ForegroundColor Cyan
    } else {
        # Prepare clean output directories
        if (Test-Path $releaseRoot) {
            Remove-Item -Path $releaseRoot -Recurse -Force
        }
        New-Item -ItemType Directory -Force -Path $stageDir, $assetsDir | Out-Null

        # 3. Build React/TypeScript frontend UI once (embedded by both Windows & Linux Tauri builds)
        $uiDir = Join-Path $RepoRoot "ui"
        if (-not $SkipUi) {
            Push-Location $uiDir
            try {
                if (-not (Test-Path (Join-Path $uiDir "node_modules"))) {
                    Invoke-Checked "Installing UI dependencies (npm ci)" { npm ci }
                }
                Invoke-Checked "Building frontend UI bundle (ui/dist)" { npm run build }
            } finally {
                Pop-Location
            }
        } else {
            if (-not (Test-Path (Join-Path $uiDir "dist\index.html"))) {
                throw "-SkipUi specified, but ui\dist\index.html does not exist."
            }
            Write-Host "`n==> Skipping UI build (-SkipUi)" -ForegroundColor DarkGray
        }

        # 4. Build & package Windows binary
        if ($BuildWindows) {
            $running = Get-Process -Name "sc-overlay" -ErrorAction SilentlyContinue
            if ($running) {
                Write-Host "`n==> Stopping running sc-overlay.exe instance(s)..." -ForegroundColor Yellow
                $running | Stop-Process -Force
                Start-Sleep -Milliseconds 400
            }

            Invoke-Checked "Building Windows release binary (x86_64-pc-windows-msvc)" {
                cargo build --release --bin sc-overlay
            }

            $winExe = Join-Path $RepoRoot "target\release\sc-overlay.exe"
            if (-not (Test-Path $winExe)) {
                throw "Expected Windows release binary not found at $winExe"
            }

            $winVer = (& $winExe --version | Out-String).Trim()
            if ($LASTEXITCODE -ne 0) { throw "Windows binary smoke check failed." }
            Write-Host "  Verified Windows binary: $winVer" -ForegroundColor Green

            $winStage = Join-Path $stageDir "sc-overlay-windows-x86_64"
            New-Item -ItemType Directory -Force -Path $winStage | Out-Null
            Copy-Item $winExe, (Join-Path $RepoRoot "LICENSE"), (Join-Path $RepoRoot "THIRD-PARTY-NOTICES.md"), (Join-Path $RepoRoot "README.md") -Destination $winStage

            Copy-Item $winExe -Destination (Join-Path $assetsDir "sc-overlay-$Tag-windows-x86_64.exe")
            Compress-Archive -Path $winStage -DestinationPath (Join-Path $assetsDir "sc-overlay-$Tag-windows-x86_64.zip") -Force
        }

        # 5. Build & package Linux binary locally in WSL2
        if ($BuildLinux) {
            $wslRepoPath = (& wsl -d $WslDistro -- wslpath -u ($RepoRoot -replace '\\', '/')).Trim()
            $wslAssetsPath = (& wsl -d $WslDistro -- wslpath -u ($assetsDir -replace '\\', '/')).Trim()
            if ($LASTEXITCODE -ne 0 -or -not $wslRepoPath -or -not $wslAssetsPath) {
                throw "Failed to resolve repo/assets paths in WSL2 distro '$WslDistro'."
            }

            Write-Host "`n==> Building Linux release binary in WSL2 ($WslDistro)..." -ForegroundColor Cyan
            $linuxBuildScript = @"
set -euo pipefail
[ -f "`$HOME/.cargo/env" ] && source "`$HOME/.cargo/env"
cd "$wslRepoPath"

export CARGO_TARGET_DIR="`$HOME/.cache/sc-overlay-linux-target"
cargo build --release --bin sc-overlay

BIN="`$CARGO_TARGET_DIR/release/sc-overlay"
BIN_VER=`$("`$BIN" --version)
echo "  Verified Linux binary: `$BIN_VER"

STAGE_TMP=`$(mktemp -d)
trap 'rm -rf "`$STAGE_TMP"' EXIT

BUNDLE="`$STAGE_TMP/sc-overlay-linux-x86_64"
mkdir -p "`$BUNDLE/packaging/linux"
cp "`$BIN" "`$BUNDLE/sc-overlay"
cp packaging/linux/install-bazzite.sh "`$BUNDLE/packaging/linux/"
cp packaging/linux/sc-overlay.desktop "`$BUNDLE/packaging/linux/"
if [ -f packaging/linux/sc-overlay.png ]; then
  cp packaging/linux/sc-overlay.png "`$BUNDLE/packaging/linux/"
fi
cp LICENSE THIRD-PARTY-NOTICES.md README.md "`$BUNDLE/"
chmod +x "`$BUNDLE/sc-overlay" "`$BUNDLE/packaging/linux/install-bazzite.sh"

tar -czf "$wslAssetsPath/sc-overlay-$Tag-linux-x86_64.tar.gz" -C "`$STAGE_TMP" sc-overlay-linux-x86_64
"@
            Run-WslScript -Distro $WslDistro -ScriptContent $linuxBuildScript
        }

        # 6. Generate SHA256SUMS
        $checksumName = "SHA256SUMS.txt"
        if ($AttachExisting -and $LinuxOnly) {
            $checksumName = "SHA256SUMS-linux.txt"
        } elseif ($AttachExisting -and $WindowsOnly) {
            $checksumName = "SHA256SUMS-windows.txt"
        }
        Write-Host "`n==> Generating $checksumName..." -ForegroundColor Cyan
        $hashLines = New-Object System.Collections.Generic.List[string]
        foreach ($f in (Get-ChildItem -Path $assetsDir -File | Where-Object { $_.Name -notlike "SHA256SUMS*.txt" } | Sort-Object Name)) {
            $h = (Get-FileHash -Path $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
            $hashLines.Add("$h  $($f.Name)")
        }
        [System.IO.File]::WriteAllText((Join-Path $assetsDir $checksumName), ($hashLines -join "`n") + "`n", $Utf8NoBom)
        foreach ($line in $hashLines) { Write-Host "  $line" -ForegroundColor DarkGray }
    }

    if ($NoUpload) {
        $sw.Stop()
        Write-Host "`nLocal release assets built in $([Math]::Round($sw.Elapsed.TotalSeconds, 1))s (-NoUpload):" -ForegroundColor Green
        Get-ChildItem -Path $assetsDir -File | Format-Table Name, @{Label="MB"; Expression={[Math]::Round($_.Length / 1MB, 2)}} -AutoSize
        return
    }

    # 7. Commit version bump, tag, and push (unless -AttachExisting)
    if (-not $AttachExisting) {
        if ($changedFiles.Count -gt 0) {
            $filesToAdd = @($changedFiles)
            Invoke-Checked "Staging updated version files" {
                git add -- @filesToAdd
            }
            Invoke-Checked "Creating release commit" {
                git commit -m "chore(release): $Tag"
            }
        }

        Invoke-Checked "Creating annotated git tag $Tag" {
            git tag -a $Tag -m "SC Overlay $Tag"
        }

        Invoke-Checked "Pushing $Branch and tag $Tag to origin" {
            git push origin $Branch $Tag
        }
    }

    # 8. Publish GitHub Release & upload local binaries directly
    if ($ghAuth.Mode -eq "Token") {
        $releaseUrl = Publish-GitHubReleaseApi `
            -OwnerRepo $ownerRepo `
            -Token $ghAuth.Token `
            -Tag $Tag `
            -IsPrerelease $IsPrerelease `
            -CustomNotes $Notes `
            -AssetsDir $assetsDir
    } else {
        $releaseUrl = Publish-GitHubReleaseGhCli `
            -OwnerRepo $ownerRepo `
            -Tag $Tag `
            -IsPrerelease $IsPrerelease `
            -CustomNotes $Notes `
            -AssetsDir $assetsDir
    }

    $sw.Stop()
    Write-Host "`nRelease $Tag published in $([Math]::Round($sw.Elapsed.TotalSeconds, 1))s (0 GitHub Actions minutes used)!" -ForegroundColor Green
    Write-Host "  Release URL : $releaseUrl" -ForegroundColor Cyan
} finally {
    Pop-Location
}
