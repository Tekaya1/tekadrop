# TekaDrop protocol, version 1

What two devices say to each other. It is written so that another implementation needs no Rust. The Android app uses the Rust engine. Worked examples are in [protocol-examples.json](protocol-examples.json). The reference is `crates/tekadrop-core/src/net/`.

## Transport

- QUIC version 1 over UDP, port 47823 by default, IPv4.
- TLS 1.3 only. ALPN `tekadrop/1`. No session tickets, no resumption, no 0-RTT.
- Both sides present a self-signed X.509 certificate with an Ed25519 key. Only the key matters; names and dates in the certificate are ignored. Both check the TLS signature.
- **Fingerprint**: SHA-256 of the DER `SubjectPublicKeyInfo`, 64 lower-case hex digits. It is the id of a device.
- Keep-alive 4 s. A connection without a sign of life for 12 s is lost.

Connection close codes: 0 goodbye, 1 not trusted, 2 busy, 3 protocol broken, 4 disconnected by the person.

## Frames

Every bidirectional stream is a sequence of frames:

| Bytes | Meaning |
|---|---|
| 1 | 0 message, 1 file data |
| 4 | length, big endian, never 0 |
| n | UTF-8 JSON (at most 256 KiB) or raw data (at most 1 MiB) |

Messages have a `type`. The first one says what the stream is for: `hello`, `pair`, `transfer`, `clipboard` or `item`.

## Discovery

DNS-SD service `_tekadrop._udp.local.`. The instance name is the first 32 digits of the fingerprint. TXT: `id` (fingerprint), `name`, `os`, `color`, `v`. All of it is an unproven hint.

## Greeting

The caller opens a stream and sends `{"type":"hello","profile":{"name","os","color","version","features"}}`. `features` lists what the device understands beyond pairing and files: `clipboard`, `inbox`. **Never send a message of a feature that the other side did not list.** Unknown fields are ignored. A device that trusts the caller's key answers with its own `hello`; otherwise it closes with code 1. The same message later announces a new name or colour. Before a greeting, nothing but `pair` is accepted.

## Pairing

The answering side refuses (`refuse` with `notReady`, `busy` or `badLink`) unless its pairing window is open.

`channel` is 32 bytes of TLS exporter, label `EXPORTER-tekadrop-pairing-1`, empty context. `H` is SHA-256, `|` joins bytes.

**With digits** (A starts, B answers):

1. A: `pair` with `profile` and `linkProof: null`
2. B: picks 32 random bytes `Nb`, sends `ready` with `profile` and `commitment = hex(H("tekadrop/1 commitment" | channel | Nb))`
3. A: sends `nonce` with 32 random bytes `Na`
4. B: sends `reveal` with `Nb`; A checks the commitment
5. Both show `H("tekadrop/1 digits" | channel | Na | Nb)`: the first 8 bytes as a big-endian number, modulo 1 000 000, six digits

**With a link** `tekadrop://pair/1/<fingerprint>/<secret>/<ip:port>[,<ip:port>…]`, where the secret is 32 bytes in base64url without padding, valid once, for 120 s:

1. A requires the fingerprint during the handshake, then sends `pair` with `linkProof = hex(HMAC-SHA256(secret, "tekadrop/1 link" | channel))`
2. B checks it and sends `ready` with `commitment: null`

**Then, always:** each side sends `decision` with `accept`. After two times true each stores the other's key, starts accepting it, and sends `stored`. The person at B decides in both cases.

## Transfer

One stream per transfer, opened by the sender.

1. `transfer` with `id` (UUID), `files`, `bytes`, `entries` (their number)
2. `entries` messages until all entries were sent. An entry is `{"path":["Photos","1.jpg"],"folder":false,"size":123,"modified":<ms since 1970 or null>}`. A folder comes before its contents and has size 0.
3. Receiver: `accept` with `index` and `offset` (where to continue), or `decline` with `declined`, `notAllowed`, `diskFull` or `busy`
4. For each file from there on: `file` with `index` and `offset`, data frames, `fileEnd` with `sha256` of the **whole** file in hex, or null if it changed or could not be read
5. Receiver: `done` with `failed` (number of files) and `mismatch`

`pause` and `resume` go both ways between frames. Cancelling resets the stream with code 1.

**After a lost connection** the sender repeats steps 1 and 2 with the same id and content. The receiver does not ask the person again and answers with the place to continue. Both give up after 15 minutes.

**The receiver must:**

- close the connection if a path has no names, more than 64, or a name that is empty, `.`, `..`, longer than 1024 bytes, or contains `/`, `\` or NUL
- check that numbers and sizes add up to what was announced, and that no file brings more data than its entry says
- make names harmless for every system (see `names.rs`) and never overwrite anything
- let a file appear under its name only after its hash was checked

## Clipboard

One stream per text: `clipboard` with `at` and `bytes`, then the UTF-8 text as data frames. The receiver answers `accepted` or `refused`. It refuses unless the person turned sharing on and allowed this device.

- `at` grows with every text of one sender. The receiver ignores a text whose `at` is not above the last one of that sender. A new connection starts afresh.
- **Send only what was copied on this device.** Never pass on what arrived. Remember the hash of arrived texts, so that putting one on the clipboard is not mistaken for a new copy. Compare after turning CR LF into LF.
- At most 1 MiB. Nothing is kept for devices that are away.
- Leave out what the system marks as confidential.

**Pictures** use `picture` with `at` and `bytes`, then one PNG file as data frames. The same rules hold, with the same `at` counter, and only for devices that announce the feature `pictures`. At most 32 MiB and 40 million pixels; check the size in the header before decoding. Compare pictures by their pixels, not by the file, and ignore the colour of fully transparent ones: systems change it.

## Inbox

One stream per item: `item` with `id` (UUID), `snippet`, `tags`, `createdAt`, `bytes`, then the text. The answer is `accepted` or `refused`.

- The receiver stores the item under the same `id`. If it has it already, it answers `accepted` and changes nothing, so an unclear delivery may be repeated.
- Whether a text is a link or a note is decided by the receiver. `snippet` means: keep the layout.
- At most 256 KiB.
