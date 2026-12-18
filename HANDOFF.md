# Handoff: remote QoinWeavers, rpc.finux.tech, IceLynx, daily albums

Branch `remote-weavers` on `FrosTether/Frostnote`. Base commit `3641ad0`.
QTST v3 is a zero-value development network. Nothing here is mainnet.

## Status

| Piece | State |
| --- | --- |
| DNS `rpc.finux.tech` A `149.28.63.221`, DNS only | **Done** (Cloudflare, 2026-12-18) |
| `see.finux.tech` | Still on Worker `finux-icelynx-demo`. Deploy `deploy/cloudflare/` to switch it (step 3). |
| Read-only gateway `deploy/vps/qoin-gateway.py` | Written and tested against a mock node |
| IceLynx page `deploy/vps/icelynx-web/index.html` | Written and rendered against the mock node |
| Node, p2p and FrostWeaver changes (Rust) | Written but **never compiled**: the authoring sandbox had no crate access. Build and test first. |
| Daily albums `deploy/vps/qoin-album.py` + `/albums` endpoints + IceLynx album panel | Written and tested against a mock node with receipts over three days |
| Node block cap 512 → 900,000 with state pruning (Rust) | Written, **not compiled** |
| VPS setup `deploy/vps/setup-vps.sh` | Written, syntax-checked, not run |
| Android My.Qoin / QoinWeaver, smart TV node apps | Not started |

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
- installs the systemd units `qoin-node` and `qoin-gateway`, plus the `qoin-album.timer` (03:14 America/New_York), and writes the Caddyfile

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
| `/albums` | published albums: date, title, tracks, album_hash |
| `/album/YYYY-MM-DD` | that album's tracklist (manifest JSON) |
| `/album/YYYY-MM-DD.r01` | that album's segment file, served immutable |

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

### Block store and state pruning (`crates/qoin-node`)

- `LIMIT` was 512 stored blocks (under two days at 288 a day). It is now 900,000. Block files use a 6-digit height in their name, so the cap must stay below 1,000,000 to keep startup replay in order.
- Each `Entry` used to hold a full `State` copy, which made memory grow with the square of the chain length. `Entry.state` is now `Option<State>` and is dropped once the block is more than `KEEP_STATE = 24` blocks below the tip.
- `heights: BTreeMap<u64, Vec<Hash>>` and `pruned: u64` mean each pass only visits newly expired heights.
- A side chain whose parent state was dropped is refused ("reorganisation deeper than the kept state window"), so reorgs are capped at about two hours.
- Limit: `verify` still clones the tip `State` for every block, and startup replays and re-verifies every block. Expect a slow start after months of blocks. The real fix is state snapshots or undo logs, so old segments can be pruned from disk.

### Daily albums: "Quantum Time Attack" (`deploy/vps/qoin-album.py`)

- `qoin-album.timer` runs at 03:14 America/New_York and publishes every finished Eastern day without an album, so a missed run catches up. It never rewrites an album: files are linked into place and refuse to overwrite.
- **A day is cut by node receipt time, not header time.** Weavers set header timestamps, so cutting by them would let a weaver move a block between albums (the "time attack"). Receipt times only move forward along the chain.
- Its files:
  - `album-YYYY-MM-DD.r01`: `"QALBUM01"`, then a u32 count, then per track a u32 length and the raw block bytes. About 176 bytes per track. No audio is stored, because each five-minute wave is rebuilt from its block.
  - `album-YYYY-MM-DD.json`: tracklist (track, height, block, miner, payout, received_utc, header_time_utc, tape_b), `album_hash`, `prev_album_hash` and `segment_sha256`.
  - `index.json`: the album list plus `next_height`.
- `album_hash = SHA3-256("QTST_ALBUM_V1" || date || prev_album_hash || block ids)`. Each album commits to the one before it.
- For the first run, pass `--first-day YYYY-MM-DD` to start earlier than yesterday.
- IceLynx's albums panel shows the newest 14; tap one to see its tracklist, hashes and segment download.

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
4. **Lab limits remain.** There is no public peer sync, and reorgs are capped at 24 blocks. `docs/QTST.md` still describes QTST as a local lab and should be updated if this goes public.
5. **`hello` can be flooded.** Filling the 256 challenge slots makes sign-in return "busy" until they expire.

## Next

- State snapshots per album, so old block files can move out of the node and into `.r01` archives.

- Android QoinWeaver (Kotlin plus RandomX through JNI) and My.Qoin (ML-DSA-65 wallet), both using `hello` / `job` / `share`.
- An Android TV build of QoinWeaver. Tizen/webOS TVs can't realistically run RandomX.
- A share-weighted coinbase (consensus change), if a shared reward is wanted.
