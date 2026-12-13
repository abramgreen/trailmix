<img src="assets/icon.svg" width="64" height="64" alt="">

# TrailMix

Created in [T3 Code](https://t3.codes).

## Windows updates

TrailMix checks GitHub Releases each time it creates the main window. A tray-only
launch stays quiet. Offline launches skip the check, and a failed check or a
four-second timeout lets you continue. When a newer version is available,
select **Update the app** to download it, verify its signature, install it
silently for the current user and reopen TrailMix.

### Build and publish

Official installers use [GitHub Releases](https://github.com/abramgreen/trailmix/releases).
The Windows build script looks for the signing key at `$HOME\trailmix.key`
and the matching `trailmix.key.pub` beside it. To use another location,
set `TAURI_SIGNING_PRIVATE_KEY` to the private key path. Back up the original key
securely outside the repository. The public key must match
[updater.pub](src-tauri/updater.pub) for existing installations to accept updates.

Without a signing key, the script builds a local installer with updates disabled.
For a fork, set `TRAILMIX_RELEASE_REPO` to your own public `OWNER/REPO` and
`TAURI_SIGNING_PRIVATE_KEY` to your own key path.

```powershell
pnpm build:installer
# For Windows on ARM, also run
pnpm build:installer:arm64
```

1. For each subsequent release, first increase the version in
   [tauri.conf.json](src-tauri/tauri.conf.json) and rebuild each supported architecture.
2. Draft a GitHub release tagged with `v` and that exact version, such as
   `v0.1.0`. Attach each printed installer and its matching
   `latest-x86_64.json` or `latest-aarch64.json`. The JSON includes the signature.
3. Publish it as the latest stable release once all files are attached.
   Keep the filenames unchanged. Never upload the signing key.

Install the first signed release manually to enable future in-app updates.
