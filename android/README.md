# Qoin.me and QoinWeaver for Android

Two arm64 apps for the QTST v3 test network (zero value). Both use one Rust
library, `apps/qoin-android`, through JNI.

| App | Package | Does |
| --- | --- | --- |
| Qoin.me | `tech.finux.qoinme` | Creates or imports an ML-DSA-65 wallet (QoinLocker's encrypted 4096-byte file), shows the address, balance, coins and name; looks up `name.qoin.me`; exports the wallet or a name bundle; hands the wallet to QoinWeaver |
| QoinWeaver | `tech.finux.qoinweaver` | Weaves QTST blocks on a remote node with `hello` / `job` / `seal` / `share` / `finish`, in a foreground service with a wake lock and a Stop action |

Both default to `rpc.finux.tech:18731` (raw QDEV over TCP, not HTTPS). Change it on the Node card.
The VPS must run `setup-vps.sh` with `WEAVERS=1` for port 18731 to be open.

## Build

```sh
rustup target add aarch64-linux-android
ANDROID_HOME=~/Android/Sdk android/build-apks.sh   # needs an NDK under $ANDROID_HOME/ndk
```

APKs land in `android/dist/`. Signing uses `android/keystore.properties` if present
(`storeFile`, `storePassword`, `keyAlias`, `keyPassword`; git-ignored), else the debug key.
Keep the same key for updates: Android refuses to update an app signed with a different key.

## Tested

- `cargo test -p qoin-android`: wallet round trip; with `QOIN_TEST_NODE=127.0.0.1:PORT`,
  one full signed round (Part A, seal, Part B with a share, finish) wins a block on a local QTST node.
- The JNI surface was called from a host JVM with the same class and method signatures:
  wallet calls, errors as `IllegalStateException`, weave callbacks, `stop()`, and a throwing listener.
- APKs: `apksigner verify`, 16 KB `zipalign -c -P 16`.
- Not yet run on a phone: RandomX JIT on the device and the screens themselves are untested.

## Limits

- Light-mode RandomX (256 MiB). Part B keeps one core busy; "Balanced" and "Cool" rest between hashes.
- Shares are counted by the node, not paid (see HANDOFF.md, Known limits 1).
- Port 18731 is unencrypted TCP. Jobs are signed; the wallet key never leaves the phone.
- No sending yet: QTST has no mempool, so a payment has to be mined by the weaver that made it.
