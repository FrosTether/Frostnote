"""Run against the Rust renderer. No node, wallet, mining or playback required."""
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import wave
from frostnote import H, NET, audit, seed_for, pcm

renderer = sys.argv.pop(1) if len(sys.argv) > 1 else "target/release/qoin-tape-b"


class WaveTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.file = Path(directory.name) / "fixture.wav"

    def render(self, seed):
        subprocess.run([renderer, seed.hex(), str(self.file)], check=True)

    def check(self, seed, block=None):
        with wave.open(str(self.file), "rb") as stream:
            return audit(seed, stream, block)

    def test_zero(self):
        self.render(bytes(32))
        path = Path(__file__).resolve().parents[1] / "test-vectors/fn1-zero.json"
        self.assertEqual(json.loads(json.dumps(self.check(bytes(32)))), json.loads(path.read_text()))

    def test_sync(self):
        a = bytes(32)
        b = bytes([77]) * 32
        sync = b"".join(pcm(a, s) for s in range(4))
        self.assertEqual(H(sync).hex(), "5f2899a831b149a1b93cc0e9ede1627c95c18a1f93fe6cc61b1ebfc295abce5c")
        self.assertEqual(sync, b"".join(pcm(b, s) for s in range(296, 300)))
        self.assertEqual(sync, b"".join(pcm(b, s) for s in range(4)))
        self.assertNotEqual(pcm(a, 4), pcm(b, 4))

    def test_both_halves(self):
        # Synthetic envelope only. There is intentionally no proof of work.
        b = bytearray(struct.pack("<4sHHQQ32s32sQQ32sQ32s", b"QTST", 2, 257, 0,
                                  1797465900, NET, bytes(32), 0x201fffff, 0,
                                  H(b"fixture"), 1337082420, H(b"salt")))
        seed = seed_for(b)
        self.render(seed)
        with wave.open(str(self.file), "rb") as stream:
            a = H(stream.readframes(7200000))
        b[56:88] = H(b"QTST_PART_A_V4", seed, a, b[144:176])
        self.assertEqual(len(self.check(seed, b)["fn1"]), 64)
        b[56] ^= 1
        with self.assertRaisesRegex(ValueError, "commitment"):
            self.check(seed, b)
        b[56] ^= 1
        for offset, second in [(-1, 299), (44, 0)]:
            with self.file.open("r+b") as f:
                f.seek(offset, 2 if offset < 0 else 0)
                pos = f.tell()
                altered = f.read(1)[0] ^ 1
                f.seek(pos)
                f.write(bytes([altered]))
            with self.assertRaisesRegex(ValueError, f"second {second}$"):
                self.check(seed, b)
            with self.file.open("r+b") as f:
                f.seek(pos)
                f.write(bytes([altered ^ 1]))


if __name__ == "__main__":
    unittest.main()
