# Roadmap

- [x] **Phase 1, foundation.** Project, design system, navigation, settings, database, all pages. Inbox and local clipboard history are done early.
- [x] **Phase 2, local transfer.** Identity, discovery, pairing (digits, link and QR), encrypted sending with progress, pause, resume, cancel, SHA-256, history, permissions, removing devices, notifications.
- [x] **Phase 3, clipboard and inbox between devices.** Clipboard sharing, off by default and allowed per device on both sides, without loops; inbox items that wait for devices that are away; received files in the inbox; icon next to the clock.
- [x] **Phase 4, security and reliability.** Own review, hostile and random input, 6.5 GB file, 20,000 files, 200 broken connections, bad network, known vulnerabilities. **An outside review is still missing.**
- [x] **Phase 5, release preparation.** Windows installer, Linux package, guides, licence list, release workflow, Android plan. **Signing, publishing and the name are the owner's part**, see [RELEASE.md](RELEASE.md).

- [x] **Android app.** Pairing by camera, files from any app, receiving, clipboard, inbox. Used on a real phone by the developer.

Version 1.0 is for the day when the list "Before 1.0" in RELEASE.md is done.

## Changes

- **0.12.0** Pictures on the clipboard, in both directions and in the list (the last 20 are kept, and all pinned ones). Whole folders from the phone. Received files carry the Windows mark "from the internet", so Windows can warn before an unknown program runs.
- **0.11.0** The app was called NEXUS until here and is now TekaDrop, with a new logo. The two do not see each other. On a PC, notes, clipboard, history and settings of NEXUS are taken over at the first start; devices have to be paired again. On Android it is a new app. Prepared for the Microsoft Store. Fixes a wrong error text when both people answer a pairing at the same moment and one says no.
- **0.10.0** Android app. Fixes a device shown as "Removed this device" although it was only disconnected: it happened when Disconnect was pressed while a connection was just being made, or when too many were open.
- **0.9.0** Clipboard and inbox between devices. TekaDrop keeps running next to the clock. Transfers over weak Wi-Fi are many times faster (another congestion control). After a crash of the other device its new connection is used at once.
- **0.2.0** Devices can be paired and send files to each other.
- **0.1.1** Fixes the empty window on Windows when changing page. An effect returned the promise that Chromium's `scrollTo` gives, and React called it as a clean-up. WebKit on Linux returns nothing, so the click-through did not see it. Every page now also runs in Chromium in the tests, and an error on one page no longer empties the window.

## Measured in 0.9.0

On a small two-core server, both devices on the same machine:

| Test | Result |
|---|---|
| One file of 6.5 GB, one process | about 270 MB/s, memory grows by less than 50 MB |
| 1.5 GB between two real windows on a virtual cable | about 136 MB/s |
| 20,000 small files | 2.3 s |
| 700 MB while the connection breaks 200 times | arrives intact |
| 3 % packet loss, 20 ms each way | 6.6 MB/s (0.15 MB/s before) |
| Doing nothing, clipboard sharing on (Linux) | 0.07 % of one processor core |
| Memory (Linux) | 344 MB with the web view, of which about 110 MB is TekaDrop itself |

## Not verified

- **Between two real Windows PCs:** everything. Tested instead: two real windows on two Linux network namespaces, and the engine as a Windows program under Wine (with one socket option made optional, which Wine lacks).
- Windows: clipboard watching with real programs, tray icon, notifications, firewall question, sleep and wake.
- **Android:** 0.10.0 was used on one real phone. Other makers and versions are open; see the list in ANDROID.md.
- **The Microsoft Store package:** never installed. Start-up, notifications and the taken-over data have to be tried there.
- **The Windows mark** on a real Windows. Wine cannot keep such marks.
- macOS. Wayland desktops: clipboard watching there needs XWayland.
- An outside security review.
- The CI and release workflows have not run yet.

## Ideas noted on the way

- Files on the clipboard. The database and the protocol leave room for them.
- Scan the QR code with the webcam of a PC. PCs paste the link.
- Continue transfers after closing the app.
- A relay for devices that are not on the same network.
