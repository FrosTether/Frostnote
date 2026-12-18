use qoin_consensus::{qtst, Block, EMPTY};
use qoin_p2p::rpc;
use qoin_pow::Worker;
use qoin_primitives::{tape_b::WaveHalf, Hash};
use std::{
    thread,
    time::{Duration, Instant},
};

pub enum Tick {
    Phase(Hash, bool, u32, bool),
    Hash,
    Share,
    Check,
}
const SHARE_SHIFT: u32 = 6;
// Big-endian 256-bit right shift; must match qoin-node's share check.
fn shift_right(h: Hash, bits: u32) -> Hash {
    let (bytes, rem) = ((bits / 8) as usize, bits % 8);
    let mut out = [0; 32];
    for i in (bytes..32).rev() {
        let hi = h[i - bytes] >> rem;
        let carry = if rem > 0 && i > bytes {
            h[i - bytes - 1] << (8 - rem)
        } else {
            0
        };
        out[i] = hi | carry;
    }
    out
}
pub fn run(
    port: u16,
    mut block: Block,
    worker: &mut Worker,
    rest: u64,
    mut update: impl FnMut(Tick) -> Result<(), String>,
) -> Result<String, String> {
    let seed = block.wave_seed();
    let mut solved = false;
    let bound = qoin_pow::decode(block.h.compact_target_u64).ok_or("bad target")?;
    let mut last_share: Option<Instant> = None;
    for second in [false, true] {
        let start = Instant::now();
        let mut wave = WaveHalf::new(seed, second);
        let mut next_hash = start;
        for sec in 0..150 {
            update(Tick::Phase(seed, second, sec, solved))?;
            wave.second();
            let deadline = start + Duration::from_secs(u64::from(sec) + 1);
            while Instant::now() < deadline {
                update(Tick::Check)?;
                if second && !solved && Instant::now() >= next_hash {
                    let digest = worker.digest(&block.h, &qtst())?;
                    solved = digest <= bound;
                    update(Tick::Hash)?;
                    // Partial work: the node counts nonces within 2^6 of the target.
                    if !solved
                        && shift_right(digest, SHARE_SHIFT) <= bound
                        && last_share.is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
                    {
                        last_share = Some(Instant::now());
                        if rpc(port, &format!("share {}", hex::encode(block.bytes()))).is_ok() {
                            update(Tick::Share)?;
                        }
                    }
                    if !solved {
                        block.h.nonce = block.h.nonce.checked_add(1).ok_or("nonce exhausted")?;
                    }
                    next_hash = Instant::now() + Duration::from_millis(rest);
                } else {
                    thread::sleep(
                        Duration::from_millis(50)
                            .min(deadline.saturating_duration_since(Instant::now())),
                    );
                }
            }
        }
        update(Tick::Check)?;
        let digest = wave.finish();
        if !second {
            let raw = rpc(
                port,
                &format!("seal {} {}", hex::encode(seed), hex::encode(digest)),
            )?;
            let sealed = Block::parse(&hex::decode(raw).map_err(|e| e.to_string())?)?;
            if sealed.salt == EMPTY {
                return Err("missing challenge salt".into());
            }
            block.seal(sealed.salt, digest);
            if block.bytes() != sealed.bytes() {
                return Err("challenge changed".into());
            }
        } else {
            if !solved {
                return Err("No valid proof in Part B. No reward.".into());
            }
            return rpc(
                port,
                &format!(
                    "finish {} {}",
                    hex::encode(block.bytes()),
                    hex::encode(digest)
                ),
            );
        }
    }
    Err("incomplete".into())
}
