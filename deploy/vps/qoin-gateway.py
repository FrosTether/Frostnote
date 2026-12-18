#!/usr/bin/env python3
"""Read-only HTTPS gateway for rpc.finux.tech.

qoin-node keeps listening on 127.0.0.1 only. This gateway also listens on
127.0.0.1 and Caddy puts TLS in front of it. It forwards an allowlist of
read-only node commands and never passes on template, seal, finish, submit,
balance, coins or anything else that changes state or touches wallets.

    python3 qoin-gateway.py --node-port 18731 --listen 127.0.0.1:8787

Endpoints (all GET, JSON, Cache-Control: no-store):
    /status              chain status from the node
    /qtst/status.json    same snapshot in a small public schema
    /block/<height>      one decoded block on the best chain
    /blocks?from=N&count=K   up to 24 decoded blocks
    /tape/<height>       Tape B record hash for a height
    /weavers             active QoinWeavers (needs the remote-weavers node)
    /albums              published daily albums (qoin-album.py)
    /album/<YYYY-MM-DD>  one album's tracklist
    /album/<YYYY-MM-DD>.r01  that album's segment file (raw blocks)

Pure Python 3.10+, no installs.
"""
import argparse
import hashlib
import json
import re
import socket
import struct
import threading
import time
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

LIMIT = 65536
MAX_BLOCKS = 24
ATOMS = 100_000_000
ALLOWED_ORIGINS = {"https://see.finux.tech", "http://localhost:8000"}


class NodeError(Exception):
    pass


class Node:
    """QDEV length-prefixed client. One request at a time: the node is single-threaded."""

    def __init__(self, port, host="127.0.0.1"):
        self.addr = (host, port)
        self.lock = threading.Lock()
        self.cache = {}

    def call(self, cmd, ttl=0.0):
        now = time.monotonic()
        hit = self.cache.get(cmd)
        if hit and now - hit[0] < ttl:
            return hit[1]
        with self.lock:
            data = cmd.encode()
            with socket.create_connection(self.addr, timeout=5) as s:
                s.settimeout(25)
                s.sendall(b"QDEV" + struct.pack(">I", len(data)) + data)
                head = _read_exact(s, 8)
                n = struct.unpack(">I", head[4:])[0]
                if head[:4] != b"QDEV" or not 0 < n <= LIMIT:
                    raise NodeError("bad frame from node")
                reply = _read_exact(s, n).decode()
        if reply.startswith("ERR "):
            raise NodeError(reply[4:])
        if ttl:
            self.cache[cmd] = (now, reply)
            if len(self.cache) > 512:
                self.cache.clear()
        return reply


def _read_exact(s, n):
    buf = b""
    while len(buf) < n:
        part = s.recv(n - len(buf))
        if not part:
            raise NodeError("node closed connection")
        buf += part
    return buf


def money(atoms):
    return f"{atoms // ATOMS}.{atoms % ATOMS:08d}"


def parse_status(line):
    f = line.split()
    if len(f) != 7 or f[0] not in ("QTST", "QDEV"):
        raise NodeError("bad status")
    return {
        "network": f[0],
        "network_id": f[1],
        "next_height": int(f[2]),
        "tip": f[3],
        "issued_qoin": f[4],
        "chainwork": int(f[5]),
        "stored_blocks": int(f[6]),
    }


def decode_block(raw_hex):
    """Mirror of qoin_consensus::Block::parse for display only. Not validation."""
    b = bytes.fromhex(raw_hex)
    if len(b) < 104 + 40:
        raise NodeError("short block")
    h = b[:104]
    magic = h[:4].decode("ascii", "replace")
    height, timestamp = struct.unpack("<QQ", h[8:24])
    target_bits, nonce = struct.unpack("<QQ", h[88:104])
    block_id = hashlib.sha3_256(b"WAVENOTE_TAPE_A_HDR_V2" + h).hexdigest()
    off = 104
    miner = b[off:off + 32].hex()
    off += 32
    payout = struct.unpack("<Q", b[off:off + 8])[0]
    off += 8
    salt = None
    if magic == "QTST":
        salt = b[off:off + 32].hex()
        off += 32
    return {
        "height": height,
        "block": block_id,
        "prev": h[24:56].hex(),
        "time_utc": datetime.fromtimestamp(timestamp, timezone.utc).isoformat().replace("+00:00", "Z"),
        "timestamp": timestamp,
        "target_bits": f"{target_bits:08x}",
        "nonce": nonce,
        "miner": miner,
        "payout_qoin": money(payout),
        "salt": salt,
        "has_payment": len(b) > off,
        "size": len(b),
    }


def parse_weavers(text):
    lines = text.strip().splitlines()
    if not lines or not lines[0].startswith("WEAVERS"):
        raise NodeError("bad weavers reply")
    out = []
    for row in lines[1:]:
        f = row.split()
        if len(f) != 6:
            continue
        out.append({
            "miner": f[0],
            "height": int(f[1]),
            "phase": f[2],
            "elapsed_s": int(f[3]),
            "shares": int(f[4]),
            "last_share_s": None if f[5] == "-" else int(f[5]),
        })
    return out


def utc_now():
    return datetime.now(timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z")


ALBUM = re.compile(r"^(\d{4}-\d{2}-\d{2})(\.r01)?$")


class Raw(bytes):
    """A binary body to send as-is."""


class Gateway(BaseHTTPRequestHandler):
    node: Node = None
    albums: Path = None
    server_version = "qoin-gateway/1"
    hits = {}

    def log_message(self, fmt, *args):
        pass

    def _limited(self):
        ip = self.headers.get("CF-Connecting-IP") or self.headers.get("X-Forwarded-For", "").split(",")[0].strip() or self.client_address[0]
        now = time.monotonic()
        window = [t for t in self.hits.get(ip, []) if now - t < 10]
        window.append(now)
        self.hits[ip] = window
        if len(self.hits) > 10000:
            self.hits.clear()
        return len(window) > 40

    def _send(self, code, body):
        raw = isinstance(body, Raw)
        data = bytes(body) if raw else json.dumps(body, separators=(",", ":")).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/octet-stream" if raw else "application/json")
        # Published albums never change; everything else is live.
        self.send_header("Cache-Control", "public, max-age=86400, immutable" if raw else "no-store")
        origin = self.headers.get("Origin")
        if origin in ALLOWED_ORIGINS:
            self.send_header("Access-Control-Allow-Origin", origin)
            self.send_header("Vary", "Origin")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self._limited():
            return self._send(429, {"error": "slow down"})
        url = urlparse(self.path)
        parts = [p for p in url.path.split("/") if p]
        try:
            body = self.route(parts, parse_qs(url.query))
        except LookupError:
            return self._send(404, {"error": "not found"})
        except (ValueError, NodeError) as e:
            return self._send(400, {"error": str(e)[:200]})
        except OSError:
            return self._send(503, {"error": "node offline"})
        self._send(200, body)

    def route(self, parts, query):
        n = self.node
        if parts == ["status"]:
            return parse_status(n.call("status", ttl=2))
        if parts == ["qtst", "status.json"]:
            s = parse_status(n.call("status", ttl=2))
            last = None
            if s["next_height"] > 0:
                last = decode_block(n.call(f"get {s['next_height'] - 1}", ttl=10))["time_utc"]
            return {
                "schema": "qtst-public-status-v1",
                "network": s["network"],
                "value": "zero-value development network",
                "height": s["next_height"],
                "issued_qoin": s["issued_qoin"],
                "tip_hash": s["tip"] if s["next_height"] else None,
                "last_block_utc": last,
                "updated_utc": utc_now(),
            }
        if len(parts) == 2 and parts[0] == "block":
            return decode_block(n.call(f"get {_height(parts[1])}", ttl=10))
        if parts == ["blocks"]:
            start = _height(query.get("from", ["0"])[0])
            count = min(int(query.get("count", ["12"])[0]), MAX_BLOCKS)
            out = []
            for h in range(start, start + max(count, 0)):
                try:
                    out.append(decode_block(n.call(f"get {h}", ttl=10)))
                except NodeError:
                    break
            return {"blocks": out}
        if len(parts) == 2 and parts[0] == "tape":
            h = _height(parts[1])
            return {"height": h, "tape_b": n.call(f"tape {h}", ttl=10)}
        if parts == ["weavers"]:
            try:
                return {"supported": True, "weavers": parse_weavers(n.call("weavers", ttl=2)), "updated_utc": utc_now()}
            except NodeError as e:
                if "unknown command" in str(e):
                    return {"supported": False, "weavers": [], "updated_utc": utc_now()}
                raise
        if parts == ["albums"]:
            index = self.albums / "index.json" if self.albums else None
            if not index or not index.is_file():
                return {"albums": []}
            return {"albums": json.loads(index.read_text())["albums"]}
        if len(parts) == 2 and parts[0] == "album" and self.albums:
            m = ALBUM.match(parts[1])
            if not m:
                raise LookupError
            name = f"album-{m.group(1)}"
            if m.group(2):
                f = self.albums / f"{name}.r01"
                if not f.is_file():
                    raise LookupError
                return Raw(f.read_bytes())
            f = self.albums / f"{name}.json"
            if not f.is_file():
                raise LookupError
            return json.loads(f.read_text())
        raise LookupError


def _height(text):
    h = int(text)
    if not 0 <= h < 2**53:
        raise ValueError("height out of range")
    return h


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--node-port", type=int, default=18731)
    ap.add_argument("--listen", default="127.0.0.1:8787")
    ap.add_argument("--albums", default="/var/lib/qoin/albums")
    a = ap.parse_args()
    host, port = a.listen.rsplit(":", 1)
    Gateway.node = Node(a.node_port)
    Gateway.albums = Path(a.albums)
    srv = ThreadingHTTPServer((host, int(port)), Gateway)
    print(f"qoin-gateway on {a.listen} -> node 127.0.0.1:{a.node_port}", flush=True)
    srv.serve_forever()


if __name__ == "__main__":
    main()
