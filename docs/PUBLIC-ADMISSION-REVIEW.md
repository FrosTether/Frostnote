# Public admission review (proposal; not activated)

QTST v3 remains loopback-only. Its shared receipt directory is not a distributed consensus mechanism. Do not expose its RPC or deploy mainnet.

## Proposed next implementation

Separate local mining job pacing from deterministic block validation. Introduce a new network identifier for any incompatible rules. Validate parent, height, canonical target, cumulative work, transaction signatures, issuance and deterministic waveform commitment using only the candidate and its ancestor history. Specify timestamp admission and future-block retry separately from historical replay; never require a peer's local receipt file. Do not claim that a waveform or timestamp proves elapsed computation. Retain current QTST behavior until the new rules are reviewed.

## Acceptance tests (not yet executed)

- Two nodes with disjoint data directories accept the same valid fixture without shared receipts.
- Replay after restart yields identical state and chainwork.
- Invalid parent, target, proof, commitment, signature and excess subsidy are rejected independently.
- Future timestamp policy is bounded and retryable; historical replay does not depend on arrival time.
- Competing branches select by cumulative work and existing tie-break rule.
- Existing QTST fixtures and exact cap 3300000008241991 atoms remain unchanged.

## Decisions pending

Current 150+150 phase schedule conflicts with proposed four-second inter-block overlap. Specify whether overlap is included in the 300-second track or extra presentation data, and bind the parent PCM tail before introducing a new consensus version. Current 4.4 Hz offset and six-offset table conflict with proposed 4.0/7.83/10.10/11.11 Hz modes. Do not alter either table or monetary schedule in this patch.

AskSpend requires a separately reviewed signing and recovery protocol compatible with the actual ML-DSA-65 transaction suite; generic Schnorr threshold signing is not a drop-in replacement. Current transparent ledger must not be advertised as private. QoinWeaver and IceLynx should consume the same validated block representation. SoundCloud is an optional publication mirror, never an admission dependency; require platform permission and verify original audio against FN1. No private wallet data may be published.
