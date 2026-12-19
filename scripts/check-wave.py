"""Check the QTST v5 reward and waveform commitment for a stored block and exported WAV."""
import hashlib
from pathlib import Path
import sys
import wave

def digest(*items):
    h = hashlib.sha3_256()
    for item in items:
        h.update(item)
    return h.digest()

net = digest(b"QOIN/QTST/v5/frostsync40-unbound/1337082420/1797465600/201fffff/300/172800/spend-window-3")
block = Path(sys.argv[1]).read_bytes()
if len(block) not in (176,5551) or block[:4] != b"QTST":
    raise ValueError("expected QTST v5 block")
height, timestamp, parent = block[8:16], block[16:24], block[24:56]
miner, payout, salt, tx = block[104:136], block[136:144], block[144:176], block[176:]
cb = digest(b"QDEV_CB", net, height, parent, miner, payout)
root = digest(b"QDEV_MERKLE", cb, digest(b"QDEV_TXID",net,tx)) if tx else cb
seed = digest(b"QTST_WAVE_V4",net,parent,height,timestamp,block[88:96],root)
with wave.open(sys.argv[2],"rb") as wav:
    if (wav.getnchannels(),wav.getsampwidth(),wav.getframerate(),wav.getnframes()) != (2,2,48000,14400000):
        raise ValueError("expected 5-minute stereo 48 kHz PCM16")
    # v5: the 40 Hz FrostSync seconds (0-3, 296-299) are not committed.
    halves=[]
    for part in range(2):
        h=hashlib.sha3_256()
        for second in range(150*part,150*(part+1)):
            data=wav.readframes(48000)
            if len(data)!=192000:
                raise ValueError("short WAV")
            if 4<=second<296:
                h.update(data)
        halves.append(h.digest())
if salt==bytes(32) or digest(b"QTST_PART_A_V5",seed,halves[0],salt)!=block[56:88]:
    raise ValueError("Part A commitment mismatch")
print("PASS Part A commitment, wave seed",seed.hex())
print("Payout atoms",int.from_bytes(payout,"little"))
print("Part A digest",halves[0].hex())
print("Part B digest",halves[1].hex(),"(checked by originating node at settlement)")
