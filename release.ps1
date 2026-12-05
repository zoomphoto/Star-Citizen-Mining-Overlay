<#
.SYNOPSIS
    Cuts a versioned release of SC Overlay and triggers GitHub Actions to build
    and publish Windows + Linux binary releases on GitHub.

.DESCRIPTION
    1. Validates the requested semver version (e.g. 0.1.0, 0.2.0, 0.2.0-beta.1).
    2. Verifies the git working tree is clean, on the expected branch (default: main),
       up to date with origin, and that the target tag does not already exist.
    3. Syncs the version across Cargo.toml, Cargo.lock, crates/iris-app/tauri.conf.json,
       ui/package.json, and ui/package-lock.json (when changing version).
    4. Runs workspace tests unless -SkipTest is specified.
    5. Commits any version bump, creates an annotated git tag (vX.Y.Z), and pushes
       the branch and tag to origin — which triggers .github/workflows/ci.yml to
       compile both Windows and Linux binaries and publish the GitHub Release.

.EXAMPLE
    .\release.ps1 -Version 0.1.0 -DryRun
    .\release.ps1 -Version 0.1.0
    .\release.ps1 -Version 0.2.0-beta.1 -SkipTest
    .\release.ps1 -Version 0.2.0 -NoPush
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [string]$Branch = "main",

    [switch]$SkipTest,

    [switch]$NoPush,

    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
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

function Get-GitHubRepoUrl {
    param([string]$RemoteUrl)
    if ($RemoteUrl -match '^https://github\.com/([^/]+/[^/]+?)(?:\.git)?$') {
        return "https://github.com/$($Matches[1])"
    }
    if ($RemoteUrl -match '^git@github\.com:([^/]+/[^/]+?)(?:\.git)?$') {
        return "https://github.com/$($Matches[1])"
    }
    return $null
}

# Normalize version (strip optional leading 'v') and validate SemVer
$SemVer = $Version.Trim() -replace '^[vV]', ''
if ($SemVer -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') {
    throw "Invalid version '$Version'. Expected semantic version like 0.1.0 or 0.2.0-beta.1."
}
$Tag = "v$SemVer"
$IsPrerelease = $SemVer.Contains('-')

Push-Location $RepoRoot
try {
    # 1. Verify git repository state
    $currentBranch = (& git rev-parse --abbrev-ref HEAD).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to determine current git branch."
    }
    if ($currentBranch -ne $Branch) {
        throw "Current branch is '$currentBranch', expected '$Branch'. Switch to '$Branch' or pass -Branch '$currentBranch'."
    }

    $dirty = (& git status --porcelain | Out-String).Trim()
    if ($dirty) {
        throw "Working tree is not clean. Commit or stash changes before releasing:`n$dirty"
    }

    Invoke-Checked "Fetching latest refs and tags from origin" {
        git fetch origin --tags
    }

    # Ensure local branch is synced with origin/$Branch
    $counts = (& git rev-list --left-right --count "origin/$Branch...HEAD").Trim() -split '\s+'
    if ($LASTEXITCODE -eq 0 -and $counts.Count -eq 2) {
        $behind = [int]$counts[0]
        $ahead = [int]$counts[1]
        if ($behind -gt 0) {
            throw "Local '$Branch' is behind 'origin/$Branch' by $behind commit(s). Run 'git pull --ff-only origin $Branch' first."
        }
        if ($ahead -gt 0) {
            Write-Host "Note: Local '$Branch' is ahead of 'origin/$Branch' by $ahead commit(s); they will be pushed with the release." -ForegroundColor Yellow
        }
    }

    # Check tag doesn't already exist locally or on origin
    $localTag = (& git tag -l $Tag | Out-String).Trim()
    if ($localTag -eq $Tag) {
        throw "Git tag '$Tag' already exists locally. Choose a newer version."
    }
    $remoteTag = (& git ls-remote --tags origin "refs/tags/$Tag" | Out-String).Trim()
    if ($remoteTag) {
        throw "Git tag '$Tag' already exists on origin. Choose a newer version."
    }

    # Read current workspace version
    $cargoTomlPath = Join-Path $RepoRoot "Cargo.toml"
    $tauriConfPath = Join-Path $RepoRoot "crates\iris-app\tauri.conf.json"
    $uiPkgPath = Join-Path $RepoRoot "ui\package.json"
    $uiLockPath = Join-Path $RepoRoot "ui\package-lock.json"

    $cargoToml = [System.IO.File]::ReadAllText($cargoTomlPath)
    if ($cargoToml -notmatch '(?m)^\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"') {
        throw "Could not find [workspace.package] version in Cargo.toml"
    }
    $currentVersion = $Matches[1]

    $originUrl = (& git remote get-url origin).Trim()
    $repoWebUrl = Get-GitHubRepoUrl -RemoteUrl $originUrl

    Write-Host "`nRelease Plan:" -ForegroundColor Green
    Write-Host "  Current version : $currentVersion"
    Write-Host "  Target version  : $SemVer (tag: $Tag)"
    Write-Host "  Release type    : $(if ($IsPrerelease) { 'Pre-release' } else { 'Stable release' })"
    Write-Host "  Branch          : $Branch"
    Write-Host "  Run local tests : $(-not $SkipTest)"
    Write-Host "  Push to origin  : $(-not $NoPush)"

    $firebaseEnvPath = Join-Path $RepoRoot "firebase.local.env"
    if (Test-Path $firebaseEnvPath) {
        Write-Host "`nNote: firebase.local.env is present locally (gitignored)." -ForegroundColor DarkYellow
        Write-Host "      GitHub Actions embeds Firebase defaults from Repository Secrets:" -ForegroundColor DarkYellow
        Write-Host "      SC_OVERLAY_FIREBASE_URL and SC_OVERLAY_FIREBASE_API_KEY." -ForegroundColor DarkYellow
    }

    if ($DryRun) {
        Write-Host "`n[DryRun] No files, commits, tags, or pushes were performed." -ForegroundColor Yellow
        if ($currentVersion -ne $SemVer) {
            Write-Host "[DryRun] Would update version to $SemVer in:" -ForegroundColor Yellow
            Write-Host "  - Cargo.toml (+ Cargo.lock via cargo update --workspace)" -ForegroundColor Yellow
            Write-Host "  - crates/iris-app/tauri.conf.json" -ForegroundColor Yellow
            Write-Host "  - ui/package.json" -ForegroundColor Yellow
            Write-Host "  - ui/package-lock.json" -ForegroundColor Yellow
            Write-Host "[DryRun] Would commit: chore(release): $Tag" -ForegroundColor Yellow
        } else {
            Write-Host "[DryRun] Version files already at $SemVer (no version bump commit needed)." -ForegroundColor Yellow
        }
        Write-Host "[DryRun] Would create annotated tag: $Tag" -ForegroundColor Yellow
        if (-not $NoPush) {
            Write-Host "[DryRun] Would push: git push origin $Branch $Tag" -ForegroundColor Yellow
        }
        return
    }

    # 2. Optional local test gate before modifying files or tagging
    if (-not $SkipTest) {
        Invoke-Checked "Running workspace unit tests" {
            cargo test --workspace
        }
    }

    # 3. Update version files
    $changedFiles = New-Object System.Collections.Generic.List[string]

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

    # 4. Commit version bump (if any files changed)
    if ($changedFiles.Count -gt 0) {
        $filesToAdd = @($changedFiles)
        Invoke-Checked "Staging updated version files" {
            git add -- @filesToAdd
        }
        Invoke-Checked "Creating release commit" {
            git commit -m "chore(release): $Tag"
        }
    } else {
        Write-Host "`n==> All version files already at $SemVer (skipping version bump commit)" -ForegroundColor DarkGray
    }

    # 5. Create annotated tag
    Invoke-Checked "Creating annotated git tag $Tag" {
        git tag -a $Tag -m "SC Overlay $Tag"
    }

    # 6. Push branch & tag to trigger GitHub Actions release build
    if ($NoPush) {
        Write-Host "`nRelease tagged locally as $Tag (-NoPush specified)." -ForegroundColor Yellow
        Write-Host "Review with: git show $Tag" -ForegroundColor DarkCyan
        Write-Host "Push when ready: git push origin $Branch $Tag" -ForegroundColor DarkCyan
        return
    }

    Invoke-Checked "Pushing $Branch and tag $Tag to origin" {
        git push origin $Branch $Tag
    }

    Write-Host "`nRelease $Tag pushed!" -ForegroundColor Green
    Write-Host "GitHub Actions is now building Windows + Linux binaries and publishing the release." -ForegroundColor Green
    if ($repoWebUrl) {
        Write-Host "  Actions : $repoWebUrl/actions" -ForegroundColor Cyan
        Write-Host "  Release : $repoWebUrl/releases/tag/$Tag" -ForegroundColor Cyan
    }
} finally {
    Pop-Location
}
