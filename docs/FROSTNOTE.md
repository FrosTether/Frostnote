# Frostnote FN1 · QTST v5

FN1 is an offline audio receipt, not proof of work or proof of elapsed time. QTST v5 uses a new network ID and audio domains; v4 data does not migrate. In v5 the 40 Hz FrostSync is still rendered and verified exactly, but it is not part of any consensus commitment: A and D hash only the waveform body. QOIN-RC keeps its pinned genesis on the v4 commitment; every later QOIN-RC and OM block uses the v5 body commitment. The subsidy and 300-second target are unchanged.

Use SHA3-256 for H. Concatenate raw bytes. Integers are little-endian. N is the v5 network ID from qoin-pow; B is the serialized block (176 or 5551 bytes).

```text
C = H("QDEV_CB" || N || B[8:16] || B[24:56] || B[104:144])
R = C without transaction, otherwise H("QDEV_MERKLE" || C || H("QDEV_TXID" || N || B[176:]))
S = H("QTST_WAVE_V4" || N || B[24:56] || B[8:24] || B[88:96] || R)
A = H(PCM[768000:28800000])        # seconds 4-149, FrostSync excluded
D = H(PCM[28800000:56832000])      # seconds 150-295, FrostSync excluded
B[56:88] = H("QTST_PART_A_V5" || S || A || B[144:176])
ID = H("WAVENOTE_TAPE_A_HDR_V2" || B[0:104])
FN1 = H("FROSTNOTE_FN1" || N || ID || S || A || D)
```

PCM is stereo signed LE16, 48000 Hz, 14,400,000 frames. At seconds 0–4 and 296–300 use the same direct 40 Hz sine in both channels, phase floor((frame mod 1200) * 2^32 / 1200). The body begins at frame 192000: carrier selected by first LE u64 of S modulo nine from 174,285,396,417,528,639,741,852,963 Hz. Initial phases are S[16:20] and S[20:24]. Offsets are 4 Hz until second 77, 7.83 Hz until second 150, and 10.10 or 11.11 Hz (S[24] low bit) until second 296. Body phases accumulate continuously across stages. Increment = floor((frequency in nanohertz * 2^32 + 24000000000000)/48000000000000). Phase wraps mod 2^32. Use the existing quarter-wave LUT and integer interpolation, scaling by 24576 with arithmetic right shift 15. Never hash the WAV header as PCM. The resolved tone shown beside each payout is the carrier plus the final offset (for example 528+11.11Hz); it is display only.

FrostSync link (audio only). A linked track opens with link(parent ID) and closes with link(own block ID), so block N's last four seconds equal block N+1's first four. For a link ID L: carrier = the nine-carrier list indexed by the first LE u64 of L modulo nine; left phase starts at L[16:20], right at L[20:24]; the right ear sits 40 Hz above the left (a 40 Hz binaural beat); frame k of the segment has phase start + k * increment. Genesis links to the network ID, its parent. Linking needs the sealed block, so `qoin-tape-b SEED OUT.wav 300 PARENT_ID BLOCK_ID` and `frostnote.py` with a block render or audit the linked form; without a block the legacy constant 40 Hz sync below is used.

Tape B record v3 = H("WAVENOTE_TAPE_B_REC_V3" || S || parent ID || ID || H(link(parent)) || A || D || H(link(ID)) || previous record). It changes with every block's audio and is never consensus.

Every legacy constant sync segment has 192000 stereo frames and SHA3-256 5f2899a831b149a1b93cc0e9ede1627c95c18a1f93fe6cc61b1ebfc295abce5c. No parent exists for genesis. A constant sync cannot prove ancestry: the header parent hash, network ID, RandomX, signatures and issuance must be independently validated. Reject zero salt and altered PCM, including altered FrostSync, when auditing a WAV; consensus never reads the sync.

The optional signed device Resonance Witness has its own audio codec and key; FrostTuner and FrostNoise do not modify canonical sync or authorize issuance. Witness counts are not proof of humanity. Local QTST admission still uses shared clock files. See test-vectors/fn1-zero.json and scripts/test-frostnote.py for reproducibility.
