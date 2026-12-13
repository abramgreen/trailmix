# TrailMix plan

A Christmas 2026 gift. The user is Dad, on a **Snapdragon X laptop (Windows 11 on ARM64)**. He gets the laptop on Dec 16. TrailMix must be finished by **Dec 25**.

## Goal

Dad inserts an SD card from one of his trail cameras. TrailMix pops up on its own and shows his videos. Behind the scenes it turns the cameras' MJPEG AVI files (or whatever a camera wrote) into H.264 MP4s that play anywhere. He keeps the ones he wants. Everything else is cleaned up. He never sees the words "convert", "cache", "codec", or "DCIM".

## Decisions

| Area | Decision |
|---|---|
| Target | `aarch64-pc-windows-msvc`, NSIS installer, per-user (no admin), starts at login. Develop on x64 (Intel); test on Dad's laptop from Dec 16. |
| Background listener | The same process, with a tray icon and no window. Destroy the window on close (the WebView2 browser engine shuts down with it); create a new one when a card arrives. |
| Card detection | Poll `GetLogicalDrives()` every 2 s. A new drive letter that is removable and has `\DCIM` starts a session. |
| Media engine | Bundled ffmpeg + ffprobe (BtbN **gpl-shared** build, pinned to a release, with SHA-256 checked). The exact steps for each file depend on what ffprobe finds, not on the file extension. |
| Encoder | `h264_mf -hw_encoding 1` (the Qualcomm hardware encoder, via Media Foundation). Falls back to `libx264` if it fails. |
| Card removed mid-session | Keep the window and the converted files until Dad closes the window. Unfinished tiles grey out. Putting the same card back in resumes the queue. |
| "Format" | **Erase card** deletes only the media files TrailMix found. It does not format the card. |
| Photos | Included, with no conversion. *(Not yet confirmed by the user; this is the default.)* |
| Frontend | Svelte 5 + TypeScript, running as SvelteKit in single-page mode (adapter-static), built with Vite |

## Architecture

```
TrailMix.exe (always running, tray icon)
 watcher ──card in──► session ──► job queue ──► ffprobe / ffmpeg
 (2s poll)            (scan DCIM,  (probe+thumb ×4,  (no console window,
                       cache dir)   convert ×1–2)     low priority, Job Object)
                          │ events ▲ commands
                          ▼        │
                 window (created only when a card arrives)
```

`src-tauri/src/`:
- `watcher.rs`: drive polling. Emits `CardInserted` and `CardRemoved`. Sits behind a trait so other platforms could be added.
- `scan.rs`: walks `DCIM\**` for video and photo files. Records size and modified time, then sorts newest first.
- `probe.rs`: runs `ffprobe -of json -show_streams -show_format` and turns the result into a `Recipe`.
- `media.rs`: ffmpeg command builders (thumbnail, copy, remux, encode). Parses progress. Runs the encoder check at startup.
- `jobs.rs`: a priority queue and workers. Clicking a tile moves it to the front.
- `session.rs`: per-card state, the cache folder, card removal and resume, cleanup.
- `library.rs`: saves files and keeps the saved-files index.
- `card.rs`: erases and ejects the card.
- `tray.rs`, `lib.rs`: app lifecycle and plugins.

Window → app commands: `prioritize(id)`, `save(ids)`, `save_all`, `save_original(id)`, `erase_card`, `eject`, `open_library`, `list_saved` (Saved Videos view: walks the library folder; thumbnails and lengths kept in `thumbs\`, which survives restarts), `set_library_dir`.

App → window events: `session-started`, `item-thumb`, `item-progress`, `item-ready`, `item-failed`, `item-saved`, `card-removed`, `card-returned`.

Per-file states: `found → probed → thumb → queued → working(%) → ready → saved`, or `failed`.

## Media pipeline

### Choosing what to do with each file

The cameras vary. Most write MJPEG AVI; a few fancier ones may write H.264. ffprobe decides the steps for each file:

| What ffprobe finds | What TrailMix does | Cost |
|---|---|---|
| H.264, 8-bit 4:2:0, in MP4/MOV, with AAC audio or none | **Copy** to the cache unchanged | Instant |
| H.264, 8-bit 4:2:0, in AVI/MKV/MOV, or with non-AAC audio | **Remux** to MP4: keep the video as-is (`-c:v copy`), convert the audio to AAC | Seconds |
| MJPEG, HEVC, H.264 4:2:2 or 10-bit, or anything else ffmpeg can decode | **Re-encode** (hardware first, then x264) | Main work |
| JPG/JPEG photo | No conversion | Instant |
| ffprobe fails, zero bytes, or no video stream | **Failed** tile with a plain explanation. "Save original" is still offered. | — |

HEVC is re-encoded because Windows needs a paid add-on to play it, and it isn't certain to play inside the app's window.

### Encoder selection
- **When:** once per launch, before the first encode.
- **Test:** encode 1 s of `testsrc2` at 720p with `h264_mf -hw_encoding 1` and nv12 input.
- **Result:** if it succeeds and the output decodes, use hardware. Otherwise use `libx264`.
- **Logging:** record the encoder name Windows reports. Expect "QCOM Hardware Encoder – H264" on Snapdragon and Intel's encoder on the dev machine.
- **Per file:** if the hardware encoder fails on a file, retry it once with `libx264` before marking it failed.

### Commands
Thumbnail (4 at a time; reading the card is the bottleneck):
```
ffmpeg -hide_banner -nostdin -y -ss 0.5 -i IN -frames:v 1 -vf scale=480:-2 -q:v 4 thumb.jpg
```
If the clip is shorter than 0.5 s, run the same command without `-ss`.

Re-encode (hardware):
```
ffmpeg -hide_banner -nostdin -y -i IN -map 0:v:0 -map 0:a:0? \
  -vf "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=nv12" \
  -c:v h264_mf -hw_encoding 1 -b:v <bitrate> \
  -c:a aac -b:a 128k -ar 48000 -movflags +faststart \
  -progress pipe:1 -nostats OUT.tmp.mp4
```
- **Picture format:** `nv12` plus `-hw_encoding 1` are both required to reach the Qualcomm encoder. Without them, Windows silently uses its software encoder. `nv12` also turns MJPEG's 4:2:2 colour into 4:2:0, which every player handles.
- **Bitrate:** ≈ `w × h × max(fps, 24) × 0.25`, clamped to 2–24 Mbps. That's about 7 Mbps at 720p30 and 15.5 Mbps at 1080p30. Use a plain bitrate, not quality-based modes, because no source confirms which modes Qualcomm's encoder accepts. Measured on a real Muddy card (720p MJPEG, Dec 12): 0.13 visibly smeared trees (SSIM 0.923); 0.25–0.3 gets close to x264 CRF 23 (0.942 vs 0.954).
- **Colour:** `scale=...:in_color_matrix=<from ffprobe>:out_color_matrix=bt709:out_range=tv`, output tagged BT.709. MJPEG is full-range BT.601; untagged sources go by codec and size. Interlaced sources get `bwdif` first.
- **Running 2 at once:** about 2× faster on the Intel dev box (one ffmpeg can't keep the CPU-side MJPEG decode and the GPU encoder both busy). 93 ten-second clips took 91 s. Re-check on Snapdragon.
- **x264 fallback:** the same command, but with `-vf ...,format=yuv420p -c:v libx264 -preset veryfast -crf 23`.
- **Remux:** `-c:v copy`, with audio either copied (if already AAC) or converted to AAC.
- **Progress:** duration from ffprobe, current position from `out_time_us`.
- **Partial files:** output goes to `*.tmp.mp4` and is renamed only on success.

### Running ffmpeg on Windows
- Spawn it with `tokio::process`, using `CREATE_NO_WINDOW` and `BELOW_NORMAL_PRIORITY_CLASS`.
- Put every child process in a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, so a TrailMix crash also kills ffmpeg.
- Run 2 conversions at once (see Commands). On Snapdragon, check that 2 is still faster than 1.

### Cache
- **Location:** `%LOCALAPPDATA%\TrailMix\cache\<session>\`. That's usually the same drive as the library, so Save is an instant move.
- **Startup:** delete the whole cache folder (cleans up after crashes).
- **Free space:** check before starting. H.264 output is roughly 10–20% the size of the MJPEG originals.

## Session lifecycle

| Event | Behavior |
|---|---|
| Login | Start automatically, tray icon only, clear the cache. |
| Card inserted (removable, has DCIM) | Create the window and bring it to the front. Windows sometimes blocks this and only flashes the taskbar; the workaround is to show the window, turn on always-on-top, focus it, then turn always-on-top off. |
| Card removed | Cancel jobs that are reading the card. Finished videos stay playable and savable. A banner says: "Card removed. Put it back in to finish the rest." |
| Same card back in (matching volume serial number) | Resume the queue. Hide the banner. |
| Different card while a session is open | Show "Close this card's videos first" and do nothing else. |
| Window closed | Cancel all jobs, kill ffmpeg, delete the session cache, destroy the window, go back to the tray. |
| Tray → Quit | Same cleanup, then exit. |

## What Dad sees

1. He inserts the card. About 2 s later a window opens: **"Trail camera card — 87 videos"**, with a grid of grey boxes.
2. The boxes fill in with dimmed pictures. A bar at the top says **"Getting videos ready… 12 of 87"**.
3. Tiles brighten one at a time.
   - Clicking a bright tile plays it in the window, with the app reading the converted MP4 from disk.
   - Clicking a dim tile moves it to the front of the line.
4. He ticks the ones he wants and clicks **Save 5 videos** (or **Save all**). A message says "Saved to Videos › Trail Cam" with a **Show me** button.
5. He clicks **Erase card**. If anything isn't saved, it asks: "3 videos aren't saved and will be gone. Erase anyway?" Then: "Card is empty. You can take it out."
6. He closes the window.

UI rules:
- Big tiles and big text, grouped under a header for each day.
- One main button.
- Saved videos show a **Saved ✓** badge.
- Every error is a plain sentence with something to do next. For example:
  - "This video is damaged — the camera may have run out of battery while recording. [Save original]"
  - "The card is locked. Slide the little switch on the side of the card up, then try again."

## Library and saved tracking
- **Folder layout:** `Videos\Trail Cam\YYYY\YYYY-MM-DD\YYYY-MM-DD HH.MM.SS.mp4` (photos keep `.jpg`). If two files have the same name, add ` (2)`. The folder can be changed in a small settings popover.
- **Dates:** each saved file's modified time is set to the original file's modified time, so Explorer and Photos sort correctly.
- **Saved index:** `%APPDATA%\TrailMix\saved.json`. Each entry is keyed by card volume serial number, relative path, size and modified time. When a card comes back, already-saved files show **Saved ✓** and skip the queue.

## Erase and eject
- **What's deleted:** only the media files the scan found. Camera folders and the camera's own files on the card (settings and so on) are left alone.
- **Locked card:** a write-protect error shows the "card is locked" message.
- **Eject (nice to have):** lock and dismount the volume (`FSCTL_LOCK_VOLUME` → `FSCTL_DISMOUNT_VOLUME` → `IOCTL_STORAGE_EJECT_MEDIA`).

## Building and packaging
- **Toolchain:**
  - `rustup target add aarch64-pc-windows-msvc`
  - The Visual Studio component "MSVC ARM64 build tools"
  - LLVM/clang, for crates with C code such as `ring`
- **Release build:** `pnpm tauri build --target aarch64-pc-windows-msvc`. NSIS installer, `installMode: currentUser`.
- **Dev build:** x86_64. The same `h264_mf -hw_encoding 1` path runs on the Intel GPU.
- **ffmpeg:**
  - `scripts/fetch-ffmpeg` downloads the BtbN `gpl-shared` zip for the target architecture from a **dated** release tag (not `latest`), checks its SHA-256, and unpacks it into `src-tauri/resources/ffmpeg/` (gitignored).
  - It's shipped through `bundle.resources` and run by its full path.
  - The shared build means ffmpeg and ffprobe share one set of DLLs. Two static builds would be about 100 MB each.
- **Updater:** `tauri-plugin-updater` with GitHub Releases. Keep the updater signing key out of the repo.
- **Logs:** `tauri-plugin-log` writes to `%LOCALAPPDATA%\TrailMix\logs`. Log the chosen encoder, each file's ffprobe summary and recipe, and the full ffmpeg error output when something fails.
- **Plugins:** single-instance, autostart, log, updater, opener, dialog.

## Testing
- **Sample corpus:** `fixtures/<camera>/…` holds real samples from every camera (gitignored). Include day clips, night infrared clips, and any H.264 cameras.
- **Generated edge cases:**
  - a truncated AVI
  - a zero-byte file
  - MJPEG with 8 kHz μ-law audio, and MJPEG with no audio
  - an odd resolution
  - H.264 inside an AVI
  - HEVC MP4
  - 10-bit H.264
- **`pipeline-check` binary:** runs the real probe → recipe → convert code over a folder. It checks that each output is H.264 / yuv420p / AAC-or-silent, that its duration is within 0.5 s of the source, and that it decodes cleanly. Run it on both machines.
- **Rust unit tests:** recipe selection (from saved ffprobe JSON), scanning, queue order, state changes, saved-index keys.
- **Physical test:** a USB stick or SD card with `DCIM\100MEDIA`, for detection, removal and resume.

## Schedule

| Dates | Work |
|---|---|
| Dec 12 | **M0:** scaffold (`pnpm create tauri-app`, Svelte/TS). ARM64 toolchain and the first ARM64 NSIS build. The ffmpeg fetch script. Copy sample files into `fixtures/`. Run each recipe by hand on the Intel machine. |
| Dec 13–14 | **M1:** app shell (tray, single instance, autostart, create/destroy window, keep running after the last window closes). Start M2. |
| Dec 14–15 | **M2:** media core: probe → recipe, thumbnails, encoder check and fallback, Job Object, cache, `pipeline-check`, and a dev `simulate_card(path)` command. |
| Dec 16–17 | **Snapdragon test #1** once the laptop is set up: run the ARM64 `pipeline-check` over the fixtures. Confirm the QCOM encoder, measure speed, check night-video quality, compare 1 vs 2 conversions at once. **M3:** detection, session and grid UI (grey → dim → lit, progress, player, click to prioritize). |
| Dec 18–19 | **M4:** save and save all, library, saved index, card removal and resume, erase, eject. |
| Dec 20–21 | **M5:** installer, updater, logs. **Snapdragon test #2:** full run with a real card reader and each camera's card. |
| Dec 22–24 | Spare time, bug fixes, a final pass to make everything obvious for Dad. |
| Dec 25 | Install and show it to him with a card full of footage. |

If behind, cut in this order: eject, running 2 conversions at once, the in-app player (open the default player instead). **Never cut** the updater, logs, or libx264 fallback.

## Setting up Dad's laptop
- Settings → Bluetooth & devices → AutoPlay → Memory card: **Take no action**.
- The app isn't signed, so Windows SmartScreen will warn once. Click "Run anyway" yourself during setup.
- Check that the tray icon appears and that TrailMix starts at login.

## Risks
| Risk | Mitigation |
|---|---|
| `h264_mf` on Snapdragon **X1** is untested. Public reports cover the X2 through ffmpeg, and the X1 only in an app that doesn't use ffmpeg. | libx264 fallback, plus testing on Snapdragon from Dec 16. |
| Unknown quirks in individual cameras | Steps chosen by ffprobe, the sample corpus, failed tiles that still offer "Save original", and full logs. |
| Cross-compiling to ARM64 fails partway | Build for ARM64 on day 1. |
| Windows won't let the window jump to the front | The always-on-top workaround. Test it on the Snapdragon laptop. |
| Installer size | The shared ffmpeg build now; a slimmed-down custom ffmpeg after Christmas. |

## After Christmas
- Let Dad name each card's camera ("Creek cam") and save into a folder for each camera.
- Remember files he saw but didn't save, and process new files first.
- A slimmed-down ffmpeg build (MJPEG/H.264/HEVC decode, MF encoder, AAC, MP4 only).
- A library browser inside the app.
