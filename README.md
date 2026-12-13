<img src="assets/icon.svg" width="64" height="64" alt="">

# TrailMix

Created in [T3 Code](https://t3.codes).

## Windows updates

TrailMix checks GitHub Releases each time it creates the main window. A tray-only
launch stays quiet. Offline launches skip the check, and a failed check or a
four-second timeout lets you continue. When a newer version is available,
select **Update the app** to download it, verify its signature, install it
silently for the current user and reopen TrailMix.

### First release

Create a public GitHub repository. From the project root in PowerShell,
generate a signing key **once** and back it up securely outside the repository.
Keep the private key and its password private. Existing installations must be
able to verify every new release with the original public key.

```powershell
pnpm tauri signer generate -w "$HOME\trailmix.key"
```

### Build and publish

Set the repository and key path in each new PowerShell session. Replace
`OWNER/REPO` with the public repository name. Keep the generated
`trailmix.key.pub` beside the private key. The signing tool can prompt the
publisher for the password.

```powershell
$env:TRAILMIX_RELEASE_REPO = "OWNER/REPO"
$env:TAURI_SIGNING_PRIVATE_KEY = "$HOME\trailmix.key"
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

Builds without `TRAILMIX_RELEASE_REPO` have updates disabled. Anyone running
one of those builds or an older build without the updater must install the
first signed release manually.
