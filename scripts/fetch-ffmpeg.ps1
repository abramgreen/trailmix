# Downloads the BtbN ffmpeg "gpl-shared" build into src-tauri/resources/ffmpeg/bin
# and checks it against the release's checksums file.
#
#   pwsh scripts/fetch-ffmpeg.ps1              # x64, for the dev machine
#   pwsh scripts/fetch-ffmpeg.ps1 -Arch arm64  # for Dad's Snapdragon laptop
#   pwsh scripts/fetch-ffmpeg.ps1 -Tag autobuild-2026-12-10-12-58   # pin a dated release
param(
  [ValidateSet("x64", "arm64")] [string] $Arch = "x64",
  [string] $Tag = "latest"
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$platform = if ($Arch -eq "arm64") { "winarm64" } else { "win64" }
$name = "ffmpeg-master-latest-$platform-gpl-shared"
$base = "https://github.com/BtbN/FFmpeg-Builds/releases/download/$Tag"
$root = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $root "src-tauri/resources/ffmpeg"
$tmp = Join-Path ([IO.Path]::GetTempPath()) "trailmix-ffmpeg-$([Guid]::NewGuid())"
New-Item -ItemType Directory -Force $tmp | Out-Null

try {
  $zip = Join-Path $tmp "$name.zip"
  Write-Host "Downloading $base/$name.zip"
  Invoke-WebRequest -UseBasicParsing "$base/$name.zip" -OutFile $zip
  Invoke-WebRequest -UseBasicParsing "$base/checksums.sha256" -OutFile (Join-Path $tmp "checksums.sha256")

  $expected = (Get-Content (Join-Path $tmp "checksums.sha256") |
    Where-Object { $_ -match "\s\*?$([regex]::Escape("$name.zip"))$" } |
    ForEach-Object { ($_ -split "\s+")[0] })
  if (-not $expected) { throw "No checksum listed for $name.zip" }
  $actual = (Get-FileHash $zip -Algorithm SHA256).Hash
  if ($actual -ne $expected.ToUpper()) { throw "Checksum mismatch: expected $expected, got $actual" }
  Write-Host "SHA-256 OK: $actual"

  Expand-Archive $zip -DestinationPath $tmp
  if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
  New-Item -ItemType Directory -Force (Join-Path $dest "bin") | Out-Null
  Get-ChildItem (Join-Path $tmp "$name/bin") |
    Where-Object { $_.Name -ne "ffplay.exe" } |
    Copy-Item -Destination (Join-Path $dest "bin")
  Set-Content (Join-Path $dest "SOURCE.txt") "$base/$name.zip`nsha256 $actual"
  Write-Host "Installed to $dest"
}
finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
