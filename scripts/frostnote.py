"""Frostnote FN1. Reproduce or audit Finux QOIN QTST v4 PCM without a node."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import wave
import numpy as np


def H(*parts):
    h = hashlib.sha3_256()
    for part in parts:
        h.update(part)
    return h.digest()


NET = H(b"QOIN/QTST/v4/frostsync40/1337082420/1797465600/201fffff/300/172800/spend-window-3")
LUT_PATH = Path(__file__).resolve().parents[1] / "crates/qoin-primitives/src/q_lut.rs"
LUT = np.fromstring(LUT_PATH.read_text().split("= [")[1].split("]")[0].strip().rstrip(","),
                    sep=",", dtype=np.int64)
if len(LUT) != 1025:
    raise ValueError("Invalid quarter-wave table")
RATE = 48000
CARRIERS = (174, 285, 396, 417, 528, 639, 741, 852, 963)
OFFSETS = (4000000000, 7830000000, 10100000000, 11110000000)


def seed_for(b):
    if len(b) not in (176, 5551) or b[:8] != b"QTST\x02\x00\x01\x01" or not any(b[144:176]):
        raise ValueError("Expected a sealed QTST v4 block envelope")
    root = H(b"QDEV_CB", NET, b[8:16], b[24:56], b[104:144])
    if b[176:]:
        root = H(b"QDEV_MERKLE", root, H(b"QDEV_TXID", NET, b[176:]))
    return H(b"QTST_WAVE_V4", NET, b[24:56], b[8:24], b[88:96], root)


def params(seed):
    a, _, l, r = struct.unpack("<QQII", seed[:24])
    left = CARRIERS[a % 9] * 10**9
    return (left, left + OFFSETS[0]), (l, r)


def pcm(seed, second):
    freq, phase = params(seed)
    def inc(f):
        return (f * 2**32 + RATE * 500000000) // (RATE * 10**9)
    n = np.arange(second * RATE, (second + 1) * RATE, dtype=np.int64)
    if second < 4 or second >= 296:
        sync = ((n % 1200) * 2**32) // 1200
        p = np.column_stack((sync, sync))
    else:
        t = n - 4 * RATE
        a = np.minimum(t, 73 * RATE)
        b = np.minimum(np.maximum(t - 73 * RATE, 0), 73 * RATE)
        c = np.maximum(t - 146 * RATE, 0)
        f = freq[0]
        alpha = OFFSETS[2 + (seed[24] & 1)]
        p = np.column_stack((phase[0] + t * inc(f),
                             phase[1] + a * inc(f + OFFSETS[0])
                             + b * inc(f + OFFSETS[1]) + c * inc(f + alpha))) & 0xffffffff
    x = p & 0x3fffffff
    x = np.where(p & 0x40000000, 2**30 - x, x)
    i = x >> 20
    v = LUT[i] + (((LUT[np.minimum(i + 1, 1024)] - LUT[i]) * (x & 0xfffff)) >> 20)
    signed = np.where(p & 0x80000000, -v, v)
    return ((signed * 24576) >> 15).astype("<i2").tobytes()


def audit(seed, wav, block=None):
    if wav.getparams()[:5] != (2, 2, RATE, 300 * RATE, "NONE"):
        raise ValueError("Expected five minutes of stereo PCM16 at 48 kHz")
    halves = []
    for part in range(2):
        h = hashlib.sha3_256()
        for second in range(150 * part, 150 * (part + 1)):
            data = wav.readframes(RATE)
            if data != pcm(seed, second):
                raise ValueError(f"PCM mismatch at second {second}")
            h.update(data)
        halves.append(h.digest())
        if block is not None and part == 0:
            if H(b"QTST_PART_A_V4", seed, halves[0], block[144:176]) != block[56:88]:
                raise ValueError("Part A header commitment mismatch")
    result = dict(seed=seed.hex(), frequencies_nHz=params(seed)[0],
                  part_a=halves[0].hex(), part_b=halves[1].hex())
    if block is not None:
        bid = H(b"WAVENOTE_TAPE_A_HDR_V2", block[:104])
        result.update(block_id=bid.hex(), fn1=H(b"FROSTNOTE_FN1", NET, bid, seed, *halves).hex())
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--block", type=Path)
    source.add_argument("--seed", type=bytes.fromhex)
    parser.add_argument("wav")
    args = parser.parse_args()
    b = args.block.read_bytes() if args.block else None
    seed = seed_for(b) if b is not None else args.seed
    if len(seed) != 32:
        parser.error("Expected 32 bytes of seed")
    with wave.open(args.wav, "rb") as wav:
        print(json.dumps(audit(seed, wav, b), indent=2))


if __name__ == "__main__":
    main()
