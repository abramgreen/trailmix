# Builds a fake trail camera card from ffmpeg test patterns, for testing
# without real footage. Copy the result onto a USB stick or SD card (so the
# DCIM folder is at its root), or point TrailMix at it directly:
#
#   pwsh scripts/make-test-card.ps1
#   $env:TRAILMIX_TEST_CARD = "$PWD/fixtures/test-card"; pnpm tauri dev
param([string] $Out = (Join-Path (Split-Path -Parent $PSScriptRoot) "fixtures/test-card"))
$ErrorActionPreference = "Stop"

$ffmpeg = Join-Path (Split-Path -Parent $PSScriptRoot) "src-tauri/resources/ffmpeg/bin/ffmpeg.exe"
if (-not (Test-Path $ffmpeg)) { throw "Run scripts/fetch-ffmpeg.ps1 first" }

$dir = Join-Path $Out "DCIM/100MEDIA"
if (Test-Path $Out) { Remove-Item -Recurse -Force $Out }
New-Item -ItemType Directory -Force $dir | Out-Null

$patterns = @("testsrc2", "smptehdbars", "mandelbrot", "life=mold=10:ratio=0.5", "cellauto=rule=110", "rgbtestsrc")
$start = (Get-Date).Date.AddDays(-6).AddHours(6)
$n = 0

# lavfi sources take "name=opt" or "name=opt1:opt2".
function Sep([string] $pattern) { if ($pattern -match "=") { ":" } else { "=" } }

function Make([string] $name, [string[]] $codecArgs, [int] $seconds, [string] $pattern, [bool] $audio = $true, [string] $size = "1920x1080", [int] $rate = 30) {
  $script:n++
  $file = Join-Path $dir $name
  $src = @("-f", "lavfi", "-i", "$pattern$(Sep $pattern)size=$($size):rate=$rate")
  $aud = if ($audio) { @("-f", "lavfi", "-i", "sine=frequency=$(200 + 40 * $script:n):sample_rate=8000") } else { @() }
  & $ffmpeg -hide_banner -loglevel error -y @src @aud -t $seconds -shortest @codecArgs $file
  if ($LASTEXITCODE -ne 0) { throw "ffmpeg failed for $name" }
  # Spread recordings over the last few days, like a real camera.
  (Get-Item $file).LastWriteTime = $script:start.AddHours(7 * $script:n).AddMinutes(13 * $script:n)
}

$h264mp4 = @("-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k")
$h264avi = @("-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "pcm_mulaw")
$mjpeg   = @("-c:v", "mjpeg", "-q:v", "5", "-pix_fmt", "yuvj422p", "-c:a", "pcm_mulaw")

for ($i = 1; $i -le 9; $i++) {
  Make ("IMG_{0:D4}.MP4" -f $i) $h264mp4 (6 + $i) $patterns[$i % $patterns.Count]
}
for ($i = 10; $i -le 12; $i++) {
  Make ("IMG_{0:D4}.AVI" -f $i) $h264avi 8 $patterns[$i % $patterns.Count]
}
Make "IMG_0013.MOV" $h264mp4 6 "testsrc2"
Make "IMG_0014.AVI" $mjpeg 5 "smptehdbars"
# Smaller and older cameras: 360p night-mode frame rate, and 4:3 VGA.
Make "IMG_0020.AVI" $mjpeg 6 "testsrc2" $true "640x360" 15
Make "IMG_0021.AVI" $mjpeg 6 "smptehdbars" $true "640x480" 30

# Photos
for ($i = 15; $i -le 17; $i++) {
  $script:n++
  $file = Join-Path $dir ("IMG_{0:D4}.JPG" -f $i)
  & $ffmpeg -hide_banner -loglevel error -y -f lavfi -i "$($patterns[$i % $patterns.Count])$(Sep $patterns[$i % $patterns.Count])size=2560x1440" -frames:v 1 -q:v 3 -update 1 $file
  (Get-Item $file).LastWriteTime = $start.AddHours(7 * $n).AddMinutes(13 * $n)
}

# Broken files: empty, and cut off mid-recording.
$empty = Join-Path $dir "IMG_0018.AVI"
New-Item -ItemType File $empty | Out-Null
(Get-Item $empty).LastWriteTime = $start.AddHours(1)
$bytes = [IO.File]::ReadAllBytes((Join-Path $dir "IMG_0001.MP4"))
$cut = Join-Path $dir "IMG_0019.MP4"
[IO.File]::WriteAllBytes($cut, $bytes[0..4095])
(Get-Item $cut).LastWriteTime = $start.AddHours(2)

# A camera settings file TrailMix must leave alone.
Set-Content (Join-Path $Out "SETUP.TXT") "camera settings"

Write-Host "Test card ready: $Out"
