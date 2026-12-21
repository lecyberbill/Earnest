<#
.SYNOPSIS
    Compile tous les binaires Release de la suite Earnest et assemble un pack d'installation
    pret a distribuer (dossier + archive ZIP + installeur .exe auto-extractible via iexpress).
#>
param(
    [switch]$SkipBuild,
    [switch]$AlsoTauriBundles
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$DistRoot = Join-Path $RepoRoot "dist"
$StageDir = Join-Path $DistRoot "Earnest-Suite-Setup"
$StageBin = Join-Path $StageDir "bin"

if (-not $SkipBuild) {
    Write-Host "=== 1/5 Compilation earnest-ide-desktop (Release) ===" -ForegroundColor Cyan
    cargo build --release --manifest-path (Join-Path $RepoRoot "earnest-ide\src-tauri\Cargo.toml")

    Write-Host "=== 2/5 Compilation earnest-desktop Cockpit (Release) ===" -ForegroundColor Cyan
    cargo build --release --manifest-path (Join-Path $RepoRoot "src-tauri\Cargo.toml")

    Write-Host "=== 3/5 Compilation kb.exe BCPE (Release) ===" -ForegroundColor Cyan
    cargo build --release --manifest-path (Join-Path $RepoRoot "earnest-bcpe\Cargo.toml")

    Write-Host "=== 4/6 Compilation earnest_gov_mcp.exe (Release) ===" -ForegroundColor Cyan
    cargo build --release --manifest-path (Join-Path $RepoRoot "earnest-ide\core\Cargo.toml") --bin earnest_gov_mcp

    Write-Host "=== 5/6 Compilation earnest.exe CLI (Release) ===" -ForegroundColor Cyan
    cargo build --release --manifest-path (Join-Path $RepoRoot "earnest-ide\core\Cargo.toml") --bin earnest

    Write-Host "=== 6/6 Compilation wf-mcp.exe (Release) ===" -ForegroundColor Cyan
    cargo build --release --manifest-path (Join-Path $RepoRoot "earnest-wf-engine\Cargo.toml") -p wf-mcp
}

if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Force -Path $StageBin | Out-Null

$bins = @(
    (Join-Path $RepoRoot "earnest-ide\src-tauri\target\release\earnest-ide-desktop.exe"),
    (Join-Path $RepoRoot "src-tauri\target\release\earnest-desktop.exe"),
    (Join-Path $RepoRoot "earnest-bcpe\target\release\kb.exe"),
    (Join-Path $RepoRoot "earnest-ide\core\target\release\earnest_gov_mcp.exe"),
    (Join-Path $RepoRoot "earnest-ide\core\target\release\earnest.exe"),
    (Join-Path $RepoRoot "earnest-wf-engine\target\release\wf-mcp.exe"),
    "D:\Projet\earnest-env\target\release\earnest-env.exe",
    "D:\Projet\earnest-diff-check\target\release\earnest-diff-check.exe"
    "D:\Projet\earnest-doctor\target\release\earnest-doctor.exe"
    "D:\Projet\earnest-deliveries\target\release\earnest-deliveries.exe"
)

foreach ($b in $bins) {
    if (Test-Path $b) {
        Copy-Item -Force $b $StageBin
        Write-Host "  [+] $(Split-Path -Leaf $b)" -ForegroundColor Green
    } else {
        Write-Warning "  [!] Binaire introuvable : $b"
    }
}

Copy-Item -Force (Join-Path $PSScriptRoot "Install-EarnestSuite.ps1") $StageDir
Copy-Item -Force (Join-Path $PSScriptRoot "Installer-Earnest.bat") $StageDir

$kbDb = Join-Path $RepoRoot "earnest-bcpe\kb.db"
if (Test-Path $kbDb) {
    Copy-Item -Force $kbDb $StageDir
}

$zipPath = Join-Path $DistRoot "Earnest-Suite-Setup.zip"
if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $zipPath -CompressionLevel Optimal
Write-Host "Archive creee : $zipPath" -ForegroundColor Green

if ($AlsoTauriBundles) {
    Write-Host "=== Packaging Tauri NSIS/MSI (Earnest IDE) ===" -ForegroundColor Cyan
    Push-Location (Join-Path $RepoRoot "earnest-ide")
    cargo tauri build
    Pop-Location
}

Write-Host "Pack pret dans : $StageDir" -ForegroundColor Green
