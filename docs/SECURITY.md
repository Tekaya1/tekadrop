# Security

## What protects a connection

| Threat | Protection |
|---|---|
| Someone on the same network listens | QUIC with TLS 1.3 (`rustls`, `quinn`, `ring`) |
| A stranger connects | Only keys stored by a confirmed pairing get past the greeting. Requests to pair are refused unless the pairing window is open |
| Someone sits in the middle during pairing | Six digits bound to the TLS connection, with a commitment, compared by the people. One blind try in a million, and each try needs both people. This is Bluetooth's numeric comparison, not our own invention |
| A pairing link is seen by others | 256-bit secret, one use, two minutes, and the person who shows it still has to agree |
| Files nobody asked for | Each transfer has to be accepted, unless that device was allowed to send without asking |
| Names such as `../../x`, `C:\x`, `NUL`, `a:b`, `photo‮gpj.exe` | Paths that leave the folder end the connection. Other odd names are made harmless |
| Overwriting | Files are created exclusively. An existing name gives `name (2)` |
| Damaged or incomplete files | SHA-256 of every file; it appears under its name only after the check |
| Running an unknown program by accident | Received files are never opened by TekaDrop and carry the Windows mark for files from elsewhere (only on NTFS disks) |
| Pictures made to crash or fill the memory | Size checked in the header first; decoded in safe Rust; limits of 32 MiB and 40 million pixels |
| Filling the disk | Checked before accepting, twice; 100 MB always stay free |
| Clipboard text that should stay private | Off by default. Both people allow it, per device. Marks of password managers are honoured (Windows, macOS and KDE), and card numbers, private keys and common tokens are recognized. The text is not even recorded |
| Unwanted inbox items | Permission per device; sizes and dates are checked |
| Floods | Limits on connections per address and minute, handshakes, streams, frame sizes, entries, open questions |
| A lost device | "Remove device" closes its connection at once and refuses its key |
| A compromised interface | It never sees paths and cannot reach any plugin. It works with ids |

Nothing received is ever opened or run. "Show in folder" only shows it.

**About the words "end-to-end encrypted".** On the local network two devices talk directly, so encryption runs from one to the other with nobody between. The protocol and key handling are implemented and tested, but **no outside expert has reviewed them**. Until then, say "encrypted between your devices" and do not advertise "end-to-end encryption". A future relay must be checked again.

## Keys

- One Ed25519 key per device, made on first start.
- Windows: Credential Manager. macOS: Keychain. Linux: a file only its owner can read, because not every desktop has a secret service.
- Android: a file in the private storage of the app, excluded from backups. Not in the Keystore.
- If the store fails to answer, TekaDrop does not make a new key. The network part stays off and the rest of the app works.

## Known limits

- **An ordinary password that a person copies by hand is shared like any text** while clipboard sharing is on. Nothing can recognize it. The app says so next to the switch.
- **A device allowed to share the clipboard can put text on it at any time.** Someone who controls that device could replace a copied bank account number. Allow only your own devices.
- **The local database is not encrypted.** Programs running as the same user can read it. Settings says so.
- **Discovery shows the device name and system to everyone on the network.** It can be turned off in Settings.
- No post-quantum key exchange: recorded traffic could be read by a future quantum computer. The reason is the `ring` library, which builds everywhere; changing it does not change the protocol.
- A trusted device with "accept without asking" can fill the disk down to the reserve.
- Received files carry no Windows "from the internet" mark, so Windows does not warn before opening a program sent by a paired device.
- Erasing cannot reach older copies kept by an SSD, a backup or a snapshot.

- **On Android** the clipboard can be read only while TekaDrop is in front. Text marked as secret is held back since Android 13; older keyboards and password managers do not always mark it.
- On Android 10 and older, other apps with storage permission can read `Download/TekaDrop`, as with every download.

## The Android app

The page has no network access (`connect-src 'none'`) and cannot name files, as on the desktop. Messages meant for Java alone (`shell_...`) are refused when they come from the page. Only files that another app shares on purpose are accepted, never paths. The socket between app and engine has a random name, and the app accepts only its own user id on it. A received APK is never opened from TekaDrop.

## How it is tested

`src/net/tests.rs` runs real devices over real sockets, including hostile ones: strangers, escaping paths, false sizes, damaged data, too much data, nonsense and random frames, and a middleman. `cargo audit` and `npm audit` found no known vulnerabilities on 2026-12-28; three Linux-only helper libraries are no longer maintained (`zvariant`, `zvariant_derive`, `zbus_names`). The click-through tries forbidden calls from the interface and searches the logs for personal text.
