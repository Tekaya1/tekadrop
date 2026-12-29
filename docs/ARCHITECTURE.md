# Architecture

```
 React interface  ──commands, ids──▶  src-tauri (shell)  ──▶  tekadrop-core (engine)  ──▶  SQLite
        ◀──────────── events ───────────────┘                     └─ QUIC ──▶ other devices
```

## Decisions

**The engine is its own crate, without Tauri.** The brief suggested modules inside `src-tauri`. A separate crate cannot use a window or Tauri by accident, builds and tests in seconds, and stays usable by a command-line tool or a service. OS features (clipboard, dialogs, start-up) belong to the shell.

**The interface never sees or names a file path to act on.** Dialogs and dropped files are handled in Rust. The interface receives a name, a size and an id. Even a compromised interface can therefore not ask for `/etc/passwd`. The download folder is shown but can only be changed through the system dialog.

**No plugin is open to the interface.** `capabilities/main.json` allows listening to events and nothing else. Links are opened by id and checked again in Rust (http and https only).

**Errors are codes.** Rust logs the technical detail once and sends a code. The interface explains it in the person's language.

**Settings are one JSON document.** New settings take their default when missing, so they need no migration. Rust validates every change; unknown fields are refused.

**Search text is stored folded** (lower case, no accents), so "hotel" finds "Hôtel" in both languages without a search engine.

**No polling.** Views reload when their topic changes. The engine sends an event when the outbox changes.

**Native title bar.** Windows snap layouts, macOS buttons and accessibility work without our own code.

**Small dependency set in the interface:** React, zustand (state), Radix (menus and dialogs, shadcn/ui style), cmdk (command bar), Lucide (icons). The font is inside the app; nothing is loaded from the internet.

**The phone app reuses engine and interface.** `services/transport.ts` is the only place that knows whether Tauri or Java is on the other side. Details in [ANDROID.md](ANDROID.md).

## Look

One colour per device: `data-tone` on any element gives it that device's colour, and content carries the colour of where it came from. The interface takes the colour of the computer it runs on. The cable on the overview ends in a loose plug as long as nothing is connected. Tokens are at the top of `src/index.css`.

## The network part

`tekadrop-core/src/net/`. The wire format is in [PROTOCOL.md](PROTOCOL.md), the reasoning about threats in [SECURITY.md](SECURITY.md).

| Module | Task |
|---|---|
| `identity` | The device key and the TLS rules |
| `wire` | Frames and messages |
| `discovery` | mDNS |
| `pairing` | Digits and links |
| `node` | The port, trusted devices, keeping them connected |
| `transfer` | Sending and receiving files |
| `share` | Clipboard text and inbox items |
| `names` | File names that come from outside |

**QUIC** gives encryption, many streams on one port, and flow control. Pausing at the receiver simply stops reading.

**Either side can call.** Windows firewalls often block incoming traffic. As long as one of two devices accepts it, they connect, because both try. If both succeed there are two connections, which does no harm.

**No polling.** A lost device is tried again after 0, 1, 3, 10, 30 and 60 seconds, then every 5 minutes. A device that comes back calls by itself, and mDNS wakes the attempt too.

**A transfer outlives its connection.** The receiver owns the position. A new connection asks "where were we?", so sender and receiver cannot disagree. It does not outlive the app: closing TekaDrop ends transfers, after a warning.

**Clipboard without loops.** A device sends only what was copied on it, never what arrived. Arrived texts are remembered by hash, so writing one to the clipboard is not taken for a new copy. Every text has a rising number; an older one that comes late is ignored. If many texts are copied quickly, only the newest is sent.

**Inbox items are copies, not a shared list.** Deleting or editing one changes nothing elsewhere. That avoids conflicts and surprises. Waiting items are in the database, so they survive a restart.

**The newest connection wins.** After a crash the old connection looks alive for up to 12 seconds.

**BBR instead of the usual congestion control.** It does not take each lost packet for a full network. On a simulated weak Wi-Fi transfers became 45 times faster. On a very fast, perfect link it is slower: 136 instead of 265 MB/s between two windows on a virtual cable. A gigabit cable carries at most 118 MB/s, so only faster networks would notice.

**Devices of different versions** announce their `features`. Nothing is sent that the other side did not list.

**Memory stays flat.** Files move in chunks of 256 KB (`Config::chunk_size`), a few at a time. Reading, writing and hashing run on their own threads.

**A future relay** would forward QUIC packets between devices that already know each other's keys. It never holds a key, so it cannot read contents.
