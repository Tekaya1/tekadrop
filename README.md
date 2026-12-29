<p align="center">
  <img src="docs/screenshots/banner.png" alt="TekaDrop on a PC and a phone, moving a 1.4 GB video between them">
</p>

<p align="center">
  <img alt="Version 0.12.0" src="https://img.shields.io/badge/version-0.12.0-ffaa85">
  <img alt="Windows 10, 11 and Android 8 or newer" src="https://img.shields.io/badge/Windows%20%7C%20Android-82c0fa">
  <img alt="Made with Rust, Tauri and React" src="https://img.shields.io/badge/Rust%20%C2%B7%20Tauri%202%20%C2%B7%20React%2019-222a41">
  <a href="LICENSE"><img alt="Source available, all rights reserved" src="https://img.shields.io/badge/licence-source%20available-222a41"></a>
</p>

TekaDrop moves files, folders, copied text, pictures and notes between your own devices. They talk to each other directly, encrypted, on your own network. No account, no server, no ads.

**[User guide](docs/GUIDE.md)** · **[Guide en français](docs/GUIDE.fr.md)** · **[Security](docs/SECURITY.md)** · **[Roadmap](docs/ROADMAP.md)**

## Download

**[Get the latest version](https://github.com/Tekaya1/tekadrop/releases)**: the `setup.exe` for Windows 10 and 11, the `.apk` for Android 8 and newer.

The Windows installer is not signed yet, so SmartScreen may warn: choose **More info**, then **Run anyway**.

## What it does

| | |
|---|---|
| **Files and folders** | Any size, with pause and resume. A transfer goes on where it stopped if the connection is back within 15 minutes, and every file is checked with SHA-256. |
| **Shared clipboard** | Copy text or a screenshot on the PC, paste it on the phone. Off until you turn it on, and only for the devices you choose. |
| **Personal inbox** | Notes and links to yourself, with #tags and search. They wait while the other device is away. |
| **Pairing** | Scan a QR code, or compare six digits. Both sides have to say yes. |
| **On Android** | Send from the Share button of any app. Received files land in Download/TekaDrop. |
| **Languages** | English and French, light and dark. |

<table>
  <tr>
    <td width="25%"><img src="docs/screenshots/phone-02-overview.png" alt="Overview on the phone"></td>
    <td width="25%"><img src="docs/screenshots/phone-07-folder.png" alt="A folder of 60 photos ready to send"></td>
    <td width="25%"><img src="docs/screenshots/phone-10-pictures.png" alt="Copied pictures on the phone"></td>
    <td width="25%"><img src="docs/screenshots/phone-11-inbox.png" alt="Personal inbox on the phone"></td>
  </tr>
</table>

## Start

1. Open TekaDrop on both devices, on the same Wi-Fi. If Windows asks about the firewall, allow **private networks**.
2. On the PC: **Devices**, **Pair a device**. A code appears.
3. On the phone: **Pair a device**, **Scan the code on the PC**. Confirm on the PC.

Two PCs: open **Pair a device** on both, click the other one, and compare the six digits.

## How it is built

One engine in Rust does everything that matters: identity, pairing, encryption, transfers and storage. Windows and Android both run this same engine, and both show the same React interface.

```mermaid
flowchart LR
  subgraph PC
    A[React interface] <--> B[Tauri shell] <--> C[Rust engine]
  end
  subgraph Phone
    D[React interface] <--> E[Android app, Java] <--> F[Rust engine]
  end
  C <-- "QUIC, TLS 1.3, your Wi-Fi" --> F
```

- **Encryption:** QUIC with TLS 1.3. Each device has its own key, and only paired keys are accepted. Pairing is bound to the connection, so the six digits show if someone sits in between.
- **Nothing by itself:** a stranger on the network cannot send you anything, and a received file is never opened by TekaDrop.
- **Honest limits** are written down: see [what it does not protect against](docs/SECURITY.md) and [what is not verified yet](docs/ROADMAP.md).

TekaDrop has not been reviewed by an outside security expert yet. Until then, it stays below version 1.0.

## Build it

You need Rust 1.94+, Node.js 22+ and the [Tauri system packages](https://v2.tauri.app/start/prerequisites/). On Windows these are the Visual Studio C++ Build Tools and WebView2, which Windows 11 has.

```sh
npm install
npm run app         # development, reloads on change
npm run app:build   # installer, in target/release/bundle
```

The Android app has its own steps in [ANDROID.md](docs/ANDROID.md).

<details>
<summary><b>Tests</b></summary>

```sh
npm run typecheck && npm test          # interface
npm run build && npm run e2e:chromium  # every page in Chromium, as on Windows
cargo test --workspace                 # engine
cargo clippy --workspace --all-targets
npm run e2e:two                        # two windows on two networks (Linux, see the file)
cargo test --release -p tekadrop-core --lib -- --ignored --test-threads 1 --nocapture   # endurance, needs 7 GB
```

`tests/e2e` clicks through the real window. `tests/phone` runs the Android engine against it.
</details>

<details>
<summary><b>Where things are</b></summary>

```
crates/tekadrop-core/    the engine: storage, inbox, clipboard, and in src/net
                         pairing, encryption and transfers
crates/tekadrop-phone/   the engine as a program for Android
android/                 the Android app around it
src-tauri/               the desktop shell: windows, dialogs, tray, log
src/                     the interface, English and French
site/                    the website
windows/                 packing for the Microsoft Store
docs/                    guides, protocol, security, architecture
tests/                   click-through of the real window, and the phone against it
```
</details>

More: [architecture](docs/ARCHITECTURE.md) · [protocol](docs/PROTOCOL.md) · [making a release](docs/RELEASE.md) · [libraries used](THIRD_PARTY.md)

## Licence

Copyright © 2026 [Tekaya](https://github.com/Tekaya1). All rights reserved.

The source is public so that you can check what TekaDrop does. **It is not open source:** you may read it and build it unchanged for yourself, but not copy it into other projects, publish changed versions or sell it. The finished app is free to use, also at work. The full terms are in [LICENSE](LICENSE).

Found a problem? Open an issue. Code contributions are not accepted, see [CONTRIBUTING.md](CONTRIBUTING.md).
