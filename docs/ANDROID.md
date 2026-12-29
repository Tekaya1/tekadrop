# The Android app

Android 8 or newer, on ARM phones (32 and 64 bit). One APK, installed directly.

## Shape

```
 WebView: the React interface   ──JSON──▶  Java (the app)  ──socket──▶  tekadrop-phone (the engine)
        ◀─────────────────────────────────────┴────────────────────────────┘       └─ QUIC ──▶ PC
```

**The engine is the same Rust code as on the PC**, built as a program for ARM (`crates/tekadrop-phone`). The app starts it as a child process, as Syncthing does. The original brief asked for Kotlin with Compose. This was changed because no QUIC library for Android offers what pairing needs (accepting connections, showing a client certificate, the TLS exporter), and a second implementation of the security code would have to be tested and reviewed a second time.

**The interface is the same too**, with a layout for small screens (`phone:` in the class names). It is loaded from the app itself; the page policy forbids any network access.

**Java does what only an app may do:** permissions, notification, clipboard, file picker, Share button, camera, wake locks. About 1,200 lines in `android/src`, without any library.

| Piece | How |
|---|---|
| Interface to Java | `window.TekaDropPhone.call(json)`, answers through `window.__tekadrop(message)`. The names of the commands are those of the desktop |
| Java to engine | One JSON message per line over an abstract Unix socket. The name of the socket is new and random at each start, and Java accepts only a program with its own user id |
| Files to send | Java passes the open file itself through the socket. No copy is made, and the engine needs no permission to read the phone |
| Folders to send | Java lists the chosen folder and passes the list. The engine asks for each file when its turn comes (`open_file`), because thousands cannot be open at once |
| Pictures on the clipboard | Android keeps only an address there. `Clips.java` gives the picture to the app in which it is pasted, read-only, and only if Android allowed that app |
| Received files | `Download/TekaDrop`, announced to the gallery |
| Network addresses | Android does not let a program ask for them. Java writes them to a file, and `patch-if-addrs.py` makes the library read it |
| Old Android versions | They end a program that uses an unknown system call. `refused_calls.c` turns that into an ordinary error |

## Limits set by Android

- **Clipboard, phone to PC:** Android lets an app read it only while its window is in front. TekaDrop takes it when it is opened, if it was copied in the last five minutes, or when "Send clipboard" is pressed in the notification. PC to phone needs nothing.
- **A permanent notification** is the condition for staying reachable.
- **Battery savers** of some makers end apps anyway. The person has to allow TekaDrop to run without restriction.
- The key of the device is a file in the private storage of the app, not in the Android Keystore. Other apps cannot read it; a rooted phone can. It is excluded from backups.
- **Folders:** Android does not let apps choose the whole storage or the Download folder itself, only folders inside. Files of online drives without a known size are left out.
- **Copied pictures** above 24 million pixels are halved, so that any phone has enough memory.

## Build it

Everything comes from Ubuntu packages, crates.io, npm and PyPI. No Android Studio, no Gradle.

```sh
sudo apt install aapt apksigner zipalign dalvik-exchange libandroid-23-java default-jdk librsvg2-bin
pip install ziglang cargo-zigbuild
npm install && npm run build

python3 android/patch-if-addrs.py <version in Cargo.lock> /tmp/if-addrs
for target in aarch64-unknown-linux-musl armv7-unknown-linux-musleabihf; do
  rustup target add $target
  RUSTFLAGS="-C target-feature=+crt-static" cargo zigbuild --release -p tekadrop-phone --target $target \
    --config 'patch.crates-io.if-addrs.path="/tmp/if-addrs"'
done

ENGINE64=target/aarch64-unknown-linux-musl/release/tekadrop-phone \
ENGINE32=target/armv7-unknown-linux-musleabihf/release/tekadrop-phone \
KEYSTORE=~/keys/tekadrop-release.p12 KEYPASS=~/keys/tekadrop-password.txt android/build.sh TekaDrop.apk
```

Cargo changes `Cargo.lock` because of the patch; put it back afterwards.

**The signing key** decides who may publish updates. Android installs a new version over an old one only if both have the same signature. Without the key, everyone would have to uninstall and pair again. Never put it in the repository.

The platform files of Ubuntu are those of Android 6. Newer calls go through `Newer.java`, two newer entries of the manifest through `patch-manifest.py`.

## Test it

| Test | What is real |
|---|---|
| `tests/phone/phone.mjs` | The ARM engine under qemu, the interface at phone size, a real TekaDrop window as the PC, two networks, the QR code through a camera |
| `tests/phone/java` | `Engine.java` with the real engine: start, messages, crash, end |
| `tests/phone/android-rules.c` | Runs the engine under rules like those of Android 8 |

**None of this replaces a phone.** Check there, on each new version: installing, all permissions, pairing by camera, sending from the gallery, sending a folder, a picture copied in both directions, receiving with the screen off, the clipboard both ways, Quit, and an update over the old version.

## For the Play Store

Not needed for direct installation. It would ask for the current target version (this is 34), a declaration for the background service, and an account.
