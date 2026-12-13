# Builds the self-contained TrailMix Windows NSIS installer (.exe).
# Automatically ensures dependencies, Rust target, and matching-architecture FFmpeg
# are ready before running `pnpm tauri build`.
#
# Examples:
#   powershell -ExecutionPolicy Bypass -File scripts/build-installer.ps1
#   powershell -ExecutionPolicy Bypass -File scripts/build-installer.ps1 -Arch arm64
#   powershell -ExecutionPolicy Bypass -File scripts/build-installer.ps1 -Arch arm64 -FfmpegTag autobuild-2026-12-10-12-58

param(
  [ValidateSet("x64", "arm64")] [string] $Arch = "x64",
  [string] $FfmpegTag = "latest",
  [switch] $RefreshFfmpeg,
  [switch] $SkipFrontendInstall
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$triple = if ($Arch -eq "arm64") { "aarch64-pc-windows-msvc" } else { "x86_64-pc-windows-msvc" }
$ffmpegPlatform = if ($Arch -eq "arm64") { "winarm64" } else { "win64" }

function Require-Command([string]$Name, [string]$Hint) {
  if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
    throw "Required tool '$Name' was not found on PATH. $Hint"
  }
}

Write-Host "==> Building TrailMix installer ($Arch / $triple)" -ForegroundColor Cyan

Require-Command "node" "Install Node.js LTS from https://nodejs.org/"
Require-Command "pnpm" "Install pnpm with 'corepack enable' or 'npm install -g pnpm'."
Require-Command "cargo" "Install Rust (rustup) from https://rustup.rs/"
Require-Command "rustup" "Install Rust (rustup) from https://rustup.rs/"

Push-Location $root
try {
  # 1. Frontend dependencies
  if (-not $SkipFrontendInstall -and -not (Test-Path (Join-Path $root "node_modules"))) {
    Write-Host "==> Installing JavaScript dependencies (pnpm install)" -ForegroundColor Cyan
    & pnpm install
    if ($LASTEXITCODE -ne 0) { throw "pnpm install failed with exit code $LASTEXITCODE" }
  }

  # 2. Rust target
  $installedTargets = & rustup target list --installed
  if ($LASTEXITCODE -ne 0) { throw "rustup target list failed" }
  if ($installedTargets -notcontains $triple) {
    Write-Host "==> Adding Rust target $triple" -ForegroundColor Cyan
    & rustup target add $triple
    if ($LASTEXITCODE -ne 0) { throw "rustup target add $triple failed" }
  }

  # 3. Matching-architecture FFmpeg bundle
  $ffmpegDir = Join-Path $root "src-tauri\resources\ffmpeg"
  $ffmpegBin = Join-Path $ffmpegDir "bin"
  $sourceFile = Join-Path $ffmpegDir "SOURCE.txt"
  $needFfmpeg = $RefreshFfmpeg.IsPresent

  if (-not $needFfmpeg) {
    $hasBins = (Test-Path (Join-Path $ffmpegBin "ffmpeg.exe")) -and (Test-Path (Join-Path $ffmpegBin "ffprobe.exe"))
    if (-not $hasBins -or -not (Test-Path $sourceFile)) {
      $needFfmpeg = $true
    } else {
      $sourceText = Get-Content $sourceFile -Raw
      if ($sourceText -notmatch [regex]::Escape("-$ffmpegPlatform-")) {
        Write-Host "==> Existing FFmpeg does not match $Arch ($ffmpegPlatform); fetching the right build" -ForegroundColor Yellow
        $needFfmpeg = $true
      } elseif ($FfmpegTag -ne "latest" -and $sourceText -notmatch [regex]::Escape("/$FfmpegTag/")) {
        Write-Host "==> Existing FFmpeg does not match tag '$FfmpegTag'; fetching pinned build" -ForegroundColor Yellow
        $needFfmpeg = $true
      }
    }
  }

  if ($needFfmpeg) {
    Write-Host "==> Fetching FFmpeg ($Arch, tag: $FfmpegTag)" -ForegroundColor Cyan
    & (Join-Path $PSScriptRoot "fetch-ffmpeg.ps1") -Arch $Arch -Tag $FfmpegTag
  } else {
    Write-Host "==> Using existing FFmpeg bundle for $Arch" -ForegroundColor Green
  }

  # 4. Build the Tauri app & NSIS installer
  Write-Host "==> Running pnpm tauri build --target $triple --bundles nsis" -ForegroundColor Cyan
  & pnpm tauri build --target $triple --bundles nsis
  if ($LASTEXITCODE -ne 0) {
    if ($Arch -eq "arm64") {
      Write-Host "Hint: Cross-compiling to ARM64 requires the Visual Studio 'MSVC ARM64 build tools' component." -ForegroundColor Yellow
    }
    throw "pnpm tauri build failed with exit code $LASTEXITCODE"
  }

  # 5. Report the built installer
  $nsisDir = Join-Path $root "src-tauri\target\$triple\release\bundle\nsis"
  $installer = Get-ChildItem $nsisDir -Filter "*-setup.exe" -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1

  if (-not $installer) {
    throw "Build succeeded, but no *-setup.exe was found in $nsisDir"
  }

  $sizeMB = [math]::Round($installer.Length / 1MB, 1)
  $hash = (Get-FileHash $installer.FullName -Algorithm SHA256).Hash

  Write-Host ""
  Write-Host "Installer ready!" -ForegroundColor Green
  Write-Host "  File:   $($installer.FullName)"
  Write-Host "  Size:   $sizeMB MB"
  Write-Host "  SHA256: $hash"
  Write-Host ""
  Write-Host "When run on a Windows PC, this installer automatically:"
  Write-Host "  - Installs TrailMix per-user (no admin password needed) with bundled FFmpeg"
  Write-Host "  - Ensures Microsoft Edge WebView2 Runtime is installed"
  Write-Host "  - Registers TrailMix to start quietly in the system tray at Windows sign-in"
  Write-Host "  - Sets Windows AutoPlay for SD cards & removable drives to 'Take no action' (restored on uninstall)"
  Write-Host "  - Creates the Videos\Trail Cam folder and launches TrailMix"
}
finally {
  Pop-Location
}
