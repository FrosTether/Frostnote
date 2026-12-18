#!/usr/bin/env python3
"""Freeze each day's QTST blocks into an album: a segment file plus a tracklist.

Runs at 03:14 America/New_York (qoin-album.timer) and publishes every finished
day that has no album yet, so a missed run catches up on the next one.

A block belongs to the day on which this node *received* it (its QTST receipt
time), not to its header timestamp. Weavers choose header timestamps, so cutting
by them would let a weaver move a block between albums. Receipt times only move
forward along the chain (each block waits 300 s after its parent's receipt).

For a day D (Eastern) it writes, once and never again:
    album-D.r01   segment: b"QALBUM01", u32 count, then per track u32 length + block bytes
    album-D.json  tracklist, album hash, hash of the previous album, segment SHA-256

album_hash = SHA3-256("QTST_ALBUM_V1" || D || previous album_hash || block ids in order).
Each album commits to the one before it, so changing an old album breaks every
later hash. A segment is a few hundred bytes per track: each track's five-minute
wave is rebuilt from its block, so no audio is stored.

    python3 qoin-album.py --data /var/lib/qoin/data --out /var/lib/qoin/albums
"""
import argparse
import hashlib
import json
import os
import socket
import struct
import sys
from datetime import date, datetime, time, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo

ET = ZoneInfo("America/New_York")
EMPTY = "00" * 32
MAGIC = b"QALBUM01"


def rpc(port, cmd):
    data = cmd.encode()
    with socket.create_connection(("127.0.0.1", port), timeout=5) as s:
        s.settimeout(25)
        s.sendall(b"QDEV" + struct.pack(">I", len(data)) + data)
        head = _read(s, 8)
        n = struct.unpack(">I", head[4:])[0]
        if head[:4] != b"QDEV" or not 0 < n <= 65536:
            raise RuntimeError("bad frame from node")
        reply = _read(s, n).decode()
    if reply.startswith("ERR "):
        raise LookupError(reply[4:])
    return reply


def _read(s, n):
    buf = b""
    while len(buf) < n:
        part = s.recv(n - len(buf))
        if not part:
            raise RuntimeError("node closed connection")
        buf += part
    return buf


def block_info(raw):
    h = raw[:104]
    height, ts = struct.unpack("<QQ", h[8:24])
    return {
        "height": height,
        "block": hashlib.sha3_256(b"WAVENOTE_TAPE_A_HDR_V2" + h).hexdigest(),
        "header_time_utc": iso(ts),
        "miner": raw[104:136].hex(),
        "payout_atoms": struct.unpack("<Q", raw[136:144])[0],
        "has_payment": len(raw) > 176,
    }


def iso(ts):
    return datetime.fromtimestamp(ts, timezone.utc).isoformat().replace("+00:00", "Z")


def day_bounds(d):
    start = datetime.combine(d, time(0), ET)
    end = datetime.combine(d + timedelta(days=1), time(0), ET)
    return int(start.timestamp()), int(end.timestamp())


def write_once(path, data):
    tmp = path.with_suffix(path.suffix + f".{os.getpid()}.tmp")
    with open(tmp, "xb") as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())
    os.link(tmp, path)  # fails if an album for that day already exists
    os.unlink(tmp)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--node-port", type=int, default=18731)
    ap.add_argument("--data", default="/var/lib/qoin/data")
    ap.add_argument("--out", default="/var/lib/qoin/albums")
    ap.add_argument("--series", default="Quantum Time Attack")
    ap.add_argument("--first-day", help="YYYY-MM-DD of the first album when none exist yet")
    a = ap.parse_args()

    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    status = rpc(a.node_port, "status").split()
    if status[0] != "QTST":
        sys.exit("albums need a QTST node (receipt times)")
    net, next_height = status[1], int(status[2])
    receipts = Path(os.environ.get("QTST_RECEIPTS") or Path(a.data) / "QTST" / net / "receipts")

    index_path = out / "index.json"
    index = json.loads(index_path.read_text()) if index_path.exists() else {"albums": [], "next_height": 0}
    prev_hash = index["albums"][-1]["album_hash"] if index["albums"] else EMPTY
    height = index["next_height"]

    today = datetime.now(ET).date()
    if index["albums"]:
        day = date.fromisoformat(index["albums"][-1]["date"]) + timedelta(days=1)
    elif a.first_day:
        day = date.fromisoformat(a.first_day)
    else:
        day = today - timedelta(days=1)

    # Read ahead once: receipt time and bytes for every unpublished best-chain block.
    pending = []
    for h in range(height, next_height):
        raw = bytes.fromhex(rpc(a.node_port, f"get {h}"))
        info = block_info(raw)
        rfile = receipts / info["block"]
        if not rfile.is_file():
            break  # not yet admitted by this node's clock; later albums wait
        pending.append((int(rfile.read_text().strip()), raw, info, h))

    made = 0
    while day < today:
        start, end = day_bounds(day)
        tracks, segment = [], [MAGIC, b""]
        while pending and pending[0][0] < end:
            received, raw, info, h = pending.pop(0)
            if received < start:
                # Older than this album (only possible on the very first run).
                height = h + 1
                continue
            atoms = info.pop("payout_atoms")
            tracks.append({
                "track": len(tracks) + 1,
                **info,
                "payout_qoin": f"{atoms // 10**8}.{atoms % 10**8:08d}",
                "received_utc": iso(received),
                "tape_b": rpc(a.node_port, f"tape {h}"),
            })
            segment.append(struct.pack(">I", len(raw)) + raw)
            height = h + 1
        segment[1] = struct.pack(">I", len(tracks))
        seg_bytes = b"".join(segment)
        album_hash = hashlib.sha3_256(
            b"QTST_ALBUM_V1" + day.isoformat().encode() + bytes.fromhex(prev_hash)
            + b"".join(bytes.fromhex(t["block"]) for t in tracks)
        ).hexdigest()
        name = f"album-{day.isoformat()}"
        manifest = {
            "schema": "qtst-album-v1",
            "series": a.series,
            "title": f"{a.series} · {day.isoformat()}",
            "date": day.isoformat(),
            "zone": "America/New_York",
            "cut_by": "node receipt time",
            "network_id": net,
            "tracks": tracks,
            "track_count": len(tracks),
            "first_height": tracks[0]["height"] if tracks else None,
            "last_height": tracks[-1]["height"] if tracks else None,
            "prev_album_hash": prev_hash,
            "album_hash": album_hash,
            "segment": f"{name}.r01",
            "segment_sha256": hashlib.sha256(seg_bytes).hexdigest(),
            "published_utc": iso(int(datetime.now(timezone.utc).timestamp())),
            "value": "zero-value development network",
        }
        write_once(out / f"{name}.r01", seg_bytes)
        write_once(out / f"{name}.json", (json.dumps(manifest, indent=1) + "\n").encode())
        index["albums"].append({"date": manifest["date"], "title": manifest["title"], "tracks": len(tracks), "album_hash": album_hash})
        index["next_height"] = height
        tmp = index_path.with_suffix(".tmp")
        tmp.write_text(json.dumps(index, indent=1) + "\n")
        os.replace(tmp, index_path)
        prev_hash = album_hash
        made += 1
        print(f"{name}: {len(tracks)} tracks, album_hash {album_hash}")
        day += timedelta(days=1)
    if not made:
        print("nothing to publish")


if __name__ == "__main__":
    main()
