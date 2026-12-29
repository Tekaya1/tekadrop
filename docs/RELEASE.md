# Making a release

1. Set the version in `Cargo.toml` and `package.json`, and describe it in `docs/ROADMAP.md`.
2. Run all checks from the README. **Always include `npm run e2e:chromium`**: Windows uses Chromium, and version 0.1.0 worked on Linux only.
3. Refresh the licence list: `scripts/third-party.sh`.
4. Publish a release on GitHub with the tag `v` and the version, and attach the installer and the APK. For fresh builds for Windows, Linux and macOS, start **Actions, Release, Run workflow** by hand: it prepares a **draft** release, and nothing is public until you publish it.
5. Build the APK as described in [ANDROID.md](ANDROID.md). The workflow does not, because it must not hold the key.

## Microsoft Store

The Store signs the app without charge. `windows/msix.py` packs it.

1. Open a free individual account at developer.microsoft.com/store/register and reserve the name TekaDrop (MSIX).
2. Copy the three values under "Product identity" and pack the program with them.
3. Publish [PRIVACY.md](PRIVACY.md) at an address of your own; the Store asks for it.
4. The Store asks why `runFullTrust` is needed: it is an ordinary desktop program that shares the clipboard and stays reachable next to the clock.
5. Try it first as a private audience submission: start with Windows, notifications, firewall question, moving over old data.

## Signing

Unsigned programs make Windows SmartScreen warn, and macOS refuses them.

- **Windows:** buy an OV or EV code-signing certificate, or use Azure Artifact Signing if it is offered in your country (not in Tunisia in December 2026). Then set `bundle.windows.signCommand` in `tauri.conf.json`. Keep the key out of the repository.
- **macOS:** an Apple Developer account; the workflow reads `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` and `APPLE_TEAM_ID` from the repository's secrets.

## Automatic updates

Not built, because they need two things that only the owner can decide: a permanent address for the files, and a signing key that must never get lost. With both, `tauri-plugin-updater` adds them. A lost update key means that installed copies can never be updated again.

## Systems

| System | State |
|---|---|
| Windows 10, 11 | Installer for one user, no administrator needed |
| Linux | `.deb` built and tested on Ubuntu 24.04; AppImage through the workflow |
| Android 8 and newer | APK for direct installation, signed with its own key |
| macOS | Compiles only on a Mac, never tried. Check there: the keychain question, the menu bar icon, clipboard marks, the local network permission (`NSLocalNetworkUsageDescription`, `NSBonjourServices` with `_tekadrop._udp`) |

## Before 1.0

- [ ] Two real Windows PCs: pairing, large file, clipboard, sleep and wake, firewall question
- [ ] Real Android phones of two makers: the list in ANDROID.md
- [ ] Outside security review
- [ ] Signed installer
- [ ] Name checked against trademarks; "TekaDrop" is widely used in software
- [ ] Licence of TekaDrop itself chosen, privacy notice and terms for the public

## Website

`site/build.py out-folder setup.exe app.apk` writes the pages with sizes and fingerprints of these files. Keep the filled-in `config.js` of the published site.
