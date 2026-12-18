# Handoff: remote QoinWeavers, rpc.finux.tech, IceLynx

Branch `remote-weavers` on `FrosTether/Frostnote`. Base commit `3641ad0`.
QTST v3 is a zero-value development network. Nothing here is mainnet.

## Status

| Piece | State |
| --- | --- |
| DNS `rpc.finux.tech` A `149.28.63.221`, DNS only | **Done** (Cloudflare, 2026-12-18) |
| `see.finux.tech` | Still on Worker `finux-icelynx-demo`. Deploy `deploy/cloudflare/` to switch it (step 3). |
| Read-only gateway `deploy/vps/qoin-gateway.py` | Written and tested against a mock node |
| IceLynx page `deploy/vps/icelynx-web/index.html` | Written and rendered against the mock node |
| Node, p2p and FrostWeaver changes (Rust) | Compiled and tested (`cargo build --locked --release`, `cargo test` for qoin-node, qoin-p2p, frostweaver: all pass) |
| VPS setup `deploy/vps/setup-vps.sh` | Written, syntax-checked, not run |
| Android Qoin.me (wallet) and QoinWeaver | Built: `android/`, see `android/README.md`. Native core tested against a local QTST node; not yet run on a phone |
| Smart TV node apps | Not started |

## Build order

### 1. Compile and test (any Linux box with Rust 1.88, CMake, a C++ compiler)

```sh
git checkout remote-weavers
cargo build --locked --release -p qoin-node -p frostweaver -p icelynx
cargo test --locked -p qoin-node -p qoin-p2p -p frostweaver
```

`Cargo.lock` was edited by hand: `qoin-crypto` was added to the `qoin-node` and `frostweaver` dependency lists. If `--locked` still complains, run `cargo update -w` once and commit the lockfile.

Likely compile issues to check first:
- `crates/qoin-node/src/main.rs`, `handle()`: borrows. `let s = self.state()` is followed by arms that call `self.prune()` / `self.start_round()`. They rely on non-lexical lifetimes ending `s` before the `&mut self` call. If borrowck objects, copy `s.net` into a local before the match.
- `apps/frostweaver/src/phase.rs` uses `Option::is_none_or` (Rust 1.82+).
- `qoin_crypto` errors are `&'static str`. `?` into `Box<dyn Error>` is fine.

### 2. VPS (`149.28.63.221`, Ubuntu/Debian, as root)

```sh
gh auth login
git clone https://github.com/FrosTether/Frostnote && cd Frostnote && git checkout remote-weavers
sudo bash deploy/vps/setup-vps.sh             # node + rpc.finux.tech only
sudo WEAVERS=1 bash deploy/vps/setup-vps.sh   # also opens port 18731 to weavers
```

What the script does:
- stops if 80, 443, 18731 or 8787 is held by another program (the old QNR explorer is on this box)
- adds 4 GiB of swap if RAM is under 3.6 GB
- installs Caddy and Rust 1.88, builds, and runs `cargo test -p qoin-node` before switching over
- installs the systemd units `qoin-node` and `qoin-gateway`, and writes the Caddyfile

Caddy serves only `rpc.finux.tech`, because see is on the Cloudflare Worker. Set `SEE_HOST=see.finux.tech` only if you'd rather host the page on the VPS.

Check: `curl https://rpc.finux.tech/status`

### 3. see.finux.tech on Cloudflare

```sh
cd deploy/cloudflare
npx wrangler deploy   # or: cf deploy
```

This creates Worker `finux-icelynx` and moves the `see.finux.tech` custom domain to it. `finux-icelynx-demo` stays in the account; you can point the domain back at it if needed. The page imports `../vps/icelynx-web/index.html` as text, so there is one copy of the page.

## Design

### Read-only gateway (rpc.finux.tech)

Caddy (TLS) → `127.0.0.1:8787` `qoin-gateway.py` → QDEV frames → `127.0.0.1:18731` `qoin-node`.

It forwards only `status`, `get N`, `tape N` and `weavers`. Everything else returns 404. There are no wallet or mining commands.

| GET | Returns |
| --- | --- |
| `/status` | network, network_id, next_height, tip, issued_qoin, chainwork, stored_blocks |
| `/qtst/status.json` | `qtst-public-status-v1` snapshot with last_block_utc and updated_utc |
| `/block/<h>` | decoded block: height, block id, prev, time_utc, target_bits, nonce, miner, payout_qoin, salt, has_payment, size |
| `/blocks?from=N&count=K` | up to 24 decoded blocks |
| `/tape/<h>` | Tape B record hash |
| `/weavers` | `{supported, weavers:[{miner,height,phase,elapsed_s,shares,last_share_s}]}`. `supported:false` on an old node |

Other details:
- 40 requests per 10 s per IP, keyed on `CF-Connecting-IP` / `X-Forwarded-For`.
- `no-store` on every response.
- CORS allows only `https://see.finux.tech`.
- Block decoding mirrors `qoin_consensus::Block::parse`: header 104 B, miner 32, payout u64 LE, then the salt (32 B) on QTST. Block id = `SHA3-256("WAVENOTE_TAPE_A_HDR_V2" || header)`, which matches the Rust code.

### IceLynx (see.finux.tech)

- Polls `/status` every 5 s, `/weavers` every 3 s and `/blocks` when the tip changes.
- Follows the first weaver it sees; tap a card to follow another.
- The tangle canvas draws one line per weaver: noise in Part A, resolving toward a sine in Part B. It is labeled as a picture, not audio or proof.
- With no feed, or a feed older than 10 minutes, it shows nothing. It never shows made-up numbers.
- `?rpc=<url>` overrides the API for local testing.

### Node protocol changes (`crates/qoin-node`)

Before, the node had one global `round`, so a second miner replaced the first one's challenge. Now:

- `rounds: BTreeMap<miner lock, Round>`, with at most 64. A round is dropped when its parent stops being the tip, or after 900 s.
- `Round { started, block, shares, last_share }`

| Command | Who | Effect |
| --- | --- | --- |
| `template MINER PAYMENT\|-` | loopback only | unsigned job, as before (desktop, start.sh) |
| `hello` | anyone | returns a one-time 32 B challenge (120 s life, at most 256 outstanding) |
| `job PK PAYMENT\|- CHALLENGE SIG` | anyone | `SIG` = ML-DSA-65 over `"QTST_WEAVER_JOB_V1" \|\| network \|\| challenge \|\| payment-text`. Miner = `lock(ML, PK)`, so you can only start your own job. |
| `seal SEED DIGEST` | anyone | finds the round by wave seed; otherwise unchanged |
| `share BLOCK` | anyone | the block must equal the sealed round except for the nonce. The node re-hashes it with RandomX and accepts if `digest >> 6 <= target`. At most 1 per second per weaver. |
| `finish BLOCK DIGEST` | anyone | finds the round by `block.miner`; otherwise unchanged |
| `weavers` | anyone | `WEAVERS n` then one line per round: `lock height A\|B elapsed shares last_share\|-` |

- `QOIN_BIND=0.0.0.0` opens the port; the default is still 127.0.0.1.
- A caller is "local" when `peer_addr().ip().is_loopback()`.

### p2p and FrostWeaver

- `qoin_p2p::rpc` reads `QOIN_NODE_HOST`; unset means 127.0.0.1. The connect timeout is now 5 s.
- `frostweaver`: when `QOIN_WALLET` is set, it unlocks the QoinLocker wallet, checks that LOCK equals the wallet address, then signs in with `hello` / `job`.
- Part B computes `worker.digest`, solves when `<= target`, and sends `share` when `digest >> 6 <= target` (at most 1 per second).
- `Tick::Share` was added, and `desktop.rs` ignores it.
- `qoin-wallet` and `qoin-crypto` are now normal (non-optional) dependencies of `frostweaver`.

Run a remote weaver:

```sh
QOIN_NODE_HOST=rpc.finux.tech QOIN_WALLET=~/my.wallet frostweaver 18731 <wallet address> 1
```

## Known limits (do not paper over)

1. **Shares are counted, not paid.** The coinbase pays the whole block to the solver. A shared reward needs a multi-output coinbase in `qoin-consensus`, which is a consensus change.
2. **Port 18731 is plain TCP.** Jobs are signed and data is public, but the traffic isn't encrypted. The node is single-threaded with a 20 s read timeout, so a slow client can stall it. A fix is to give each connection its own thread with a shorter timeout, behind a lock on `Chain`.
3. **Share checks cost the node a RandomX light hash each.** With 64 weavers at 1 per second, watch CPU.
4. **Lab limits remain.** There are 512 stored blocks and no public peer sync. `docs/QTST.md` still describes QTST as a local lab.
5. **`hello` can be flooded.** Filling the 256 challenge slots makes sign-in return "busy" until they expire.

## Next

- Android QoinWeaver (Kotlin plus RandomX through JNI) and My.Qoin (ML-DSA-65 wallet), both using `hello` / `job` / `share`.
- An Android TV build of QoinWeaver. Tizen/webOS TVs can't realistically run RandomX.
- A share-weighted coinbase (consensus change), if a shared reward is wanted.
