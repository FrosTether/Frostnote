# Frostnote FN1 · Finux QOIN

FN1 is an offline verification format for QTST v3. It lets two explorers compare the same block recording using 32 bytes. It leaves the previous network ID, subsidy, difficulty and transaction format unchanged.

## From a block to a sound

Use SHA3-256 for H. Concatenate raw bytes in order. All literal tags are ASCII without termination. All slices below use zero-based offsets with the end excluded. N is the [QTST network ID](../crates/qoin-pow/src/lib.rs). B is a 176-byte QTST block or a 5,551-byte block carrying a payment or name record.

```text
C = H("QDEV_CB" || N || B[8:16] || B[24:56] || B[104:144])
R = C when there is no transaction
R = H("QDEV_MERKLE" || C || H("QDEV_TXID" || N || B[176:])) otherwise
S = H("QTST_WAVE_V3" || N || B[24:56] || B[8:24] || B[88:96] || R)
```

The parent, height, scheduled timestamp, target, miner lock, payout and optional transaction determine S. Excluding the nonce avoids a circular dependency. The salt changes the challenge without restarting the oscillators.

Read S as two little-endian u64 values followed by two little-endian u32 initial phases. The final eight bytes remain part of the commitment. Select the left frequency modulo nine from 174, 285, 396, 417, 528, 639, 741, 852 and 963 Hz. Use the second selector modulo six to choose an offset. Add it to the left frequency to obtain the right frequency. Ordered offsets in nanohertz are 4400000000, 7830000000, 11110000000, 3141592654, 40000000000 and 100000000000.

For each channel use the nearest integer increment to frequency in nanohertz times 2^32 divided by 48000000000000, rounding ties upward. Frame n uses initial phase plus n increments modulo 2^32. Mirror the quarter-wave [table](../crates/qoin-primitives/src/q_lut.rs) in quadrants two and four. Interpolate using the low 20 bits with integer floor, negate in the lower half cycle, then multiply by 24576 and arithmetic-shift right by 15. Serialize signed little-endian 16-bit left then right at 48 kHz. Continue phases across the midpoint. Never include WAV container bytes in a digest.

## From a sound to a receipt

```text
A = H(PCM[0:28800000])
D = H(PCM[28800000:57600000])
B[56:88] must equal H("QTST_PART_A_V3" || S || A || B[144:176])
ID = H("WAVENOTE_TAPE_A_HDR_V2" || B[0:104])
FN1 = H("FROSTNOTE_FN1" || N || ID || S || A || D)
```

Reject a zero salt. Require the expected format and compare every stereo frame against regenerated PCM before reporting FN1. A nonce change alters ID and FN1 even when audio is identical. Different templates can select the same frequencies. Never use a frequency pair as an address or a private key.

## Trust boundary

A full node separately validates RandomX, signatures, chainwork and issuance. The header directly commits A. The origin checks D at settlement. FN1 binds both for an external audit, with no extra field on chain. A receipt alone proves neither playback nor five minutes of computation. The two local nodes depend on a shared clock directory. A public network would need independent admission rules and a review of template grinding, verification cost and replay behavior.

## Reproduction

The [zero-seed vector](../test-vectors/fn1-zero.json) fixes both PCM hashes. The Rust v3 renderer produced WAV SHA-256 b28e5cea9a9b2f9f3d001fa97c22cfa1e8c135c902fbc1c494fa15725b405529. The second test uses a synthetic envelope whose frequencies are 528 and 539.11 Hz. It has no mining solution. Both fixtures are for audio compatibility only.
