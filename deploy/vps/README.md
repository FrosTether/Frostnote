# rpc.finux.tech, IceLynx and remote QoinWeavers

QTST v3 is a zero-value development network. These files put it on one VPS:

| Piece | Where | What it does |
| --- | --- | --- |
| `qoin-node` | VPS, port 18731 | The chain. Loopback only unless `WEAVERS=1`. |
| `qoin-gateway.py` | VPS, behind Caddy | `https://rpc.finux.tech`: read-only JSON. Never forwards template, seal, finish, submit, balance or coins. |
| `icelynx-web/` | `https://see.finux.tech` (Cloudflare Worker in `deploy/cloudflare`) | IceLynx viewer. Polls the RPC, finds active QoinWeavers and follows them. Shows nothing when the feed is offline. |

## 1. DNS (Cloudflare, finux.tech zone)

One record, **DNS only** (grey cloud), so Caddy can get a certificate and weavers can reach port 18731. Added 2026-12-18:

| Type | Name | Content |
| --- | --- | --- |
| A | `rpc` | `149.28.63.221` |

Keep `rpc` grey, because Cloudflare's proxy does not carry port 18731. `see.finux.tech` is a Workers custom domain: run `npx wrangler deploy` in `deploy/cloudflare`.

## 2. Server

The script checks that ports 80, 443, 18731 and 8787 are free and stops if another program (for example the old QNR explorer) holds one.

```sh
gh auth login                      # Frostnote is private
git clone https://github.com/FrosTether/Frostnote && cd Frostnote
git checkout remote-weavers
sudo bash deploy/vps/setup-vps.sh             # RPC + IceLynx only
sudo WEAVERS=1 bash deploy/vps/setup-vps.sh   # also open port 18731 to weavers
```

It builds with Rust 1.88, runs `cargo test -p qoin-node` before switching over, and installs `qoin-node`, `qoin-gateway` and Caddy as services.

## 3. RPC endpoints

`/status`, `/qtst/status.json`, `/block/<h>`, `/blocks?from=N&count=K` (max 24), `/tape/<h>`, `/weavers`, `/albums`, `/album/<date>`, `/album/<date>.r01`. All GET, JSON, `no-store`, rate-limited per IP, CORS for `https://see.finux.tech`.

## 4. Remote QoinWeavers

A weaver needs an encrypted QoinLocker wallet. It signs in with that key, so it can only start or restart its own job, and the block reward pays that wallet.

```sh
QOIN_NODE_HOST=rpc.finux.tech QOIN_WALLET=~/my.wallet \
  frostweaver 18731 <wallet address> 1
```

Node commands added on the `remote-weavers` branch:

- `hello` returns a one-time 32-byte challenge (2-minute life).
- `job KEY PAYMENT|- CHALLENGE SIG` uses an ML-DSA-65 signature over `QTST_WEAVER_JOB_V1 || network || challenge || payment text` and starts that wallet's own Part A.
- `share BLOCK` takes a Part B nonce whose RandomX digest is within 2^6 of the target. The node re-hashes it and counts it, at most one per second per weaver.
- `weavers` lists each active job: lock, height, phase, seconds, shares, last share.
- Unsigned `template` still works from the server itself (desktop, start.sh) and is refused from anywhere else.

## Limits

- **Shares are counted, not paid.** The coinbase still pays the whole block to the weaver who solves it. Splitting the reward by shares needs a coinbase format change in `qoin-consensus`.
- **The weaver port is plain TCP.** Jobs are signed and chain data is public. The traffic is still not encrypted, and the node serves one connection at a time with a 20 s timeout, so a slow client can stall it.
- **Lab limits still apply.** The node stores at most 512 blocks and has no peer sync with other public nodes. The repo's own docs describe QTST as a local lab. This makes it reachable for testing, not a mainnet.
