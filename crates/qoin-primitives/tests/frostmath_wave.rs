//! Experimental reversible PCM transform. NOT encryption or consensus.
use qoin_primitives::{Hash, tape_b::{TrackWave, SAMPLE_RATE, DURATION_SECS, SYNC_SECS, wav_header}};
use sha3::{Shake256, digest::{Update, ExtendableOutput, XofReader}};
use std::io::{self, Write};

pub struct FrostMath { rounds: [(u32,u32,u32,u32); 8] }
impl FrostMath {
    pub fn new(key: &[u8;32], nonce: &[u8;24]) -> Self {
        let mut h = Shake256::default();
        h.update(b"FROSTMATH/PCM/EXPERIMENT/v1");
        h.update(key);
        h.update(nonce);
        let mut reader = h.finalize_xof();
        let rounds = std::array::from_fn(|_| {
            let mut b = [0u8;16];
            reader.read(&mut b);
            let word = |i: usize| u32::from_le_bytes(b[i..i+4].try_into().unwrap());
            (word(0), word(4)|1, word(8), word(12)%32)
        });
        Self { rounds }
    }
    fn inverse_odd(a: u32) -> u32 {
        let mut x = 1u32;
        for _ in 0..5 { x = x.wrapping_mul(2u32.wrapping_sub(a.wrapping_mul(x))); }
        x
    }
    pub fn weave(&self, mut x: u32, frame: u32) -> u32 {
        for &(a,m,b,r) in &self.rounds {
            x = (x.wrapping_add(a ^ frame).wrapping_mul(m) ^ b).rotate_left(r);
        }
        x
    }
    pub fn unweave(&self, mut x: u32, frame: u32) -> u32 {
        for &(a,m,b,r) in self.rounds.iter().rev() {
            x = (x.rotate_right(r) ^ b).wrapping_mul(Self::inverse_odd(m)).wrapping_sub(a ^ frame);
        }
        x
    }
    pub fn transform(&self, pcm: [i16;2], n: u32, inverse: bool) -> [i16;2] {
        // Preserve both canonical four-second boundaries byte for byte.
        if n < SYNC_SECS*SAMPLE_RATE || n >= (DURATION_SECS-SYNC_SECS)*SAMPLE_RATE { return pcm; }
        let x = u32::from(pcm[0] as u16) | (u32::from(pcm[1] as u16)<<16);
        let y = if inverse { self.unweave(x,n) } else { self.weave(x,n) };
        [y as i16, (y>>16) as i16]
    }
    /// Offline experimental WAV; never submitted to the node.
    pub fn render(&self, seed: &Hash, mut out: impl Write) -> io::Result<()> {
        out.write_all(&wav_header(DURATION_SECS).ok_or(io::ErrorKind::InvalidInput)?)?;
        let wave = TrackWave::new(seed);
        let mut buf = [0u8;3840];
        for base in (0..DURATION_SECS*SAMPLE_RATE).step_by(960) {
            for (i, dst) in buf.chunks_exact_mut(4).enumerate() {
                let n = base+i as u32;
                let [l,r] = self.transform(wave.frame(n),n,false);
                dst[..2].copy_from_slice(&l.to_le_bytes());
                dst[2..].copy_from_slice(&r.to_le_bytes());
            }
            out.write_all(&buf)?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let f = FrostMath::new(&[7;32], &[8;24]);
        for n in 0..65536u32 {
            let x = n.wrapping_mul(0x9e3779b9);
            assert_eq!(f.unweave(f.weave(x,n),n),x);
        }
        for x in [0,u32::MAX,0x80000000] { assert_eq!(f.unweave(f.weave(x,0),0),x); }
        assert_ne!(f.weave(0,0), FrostMath::new(&[7;32], &[9;24]).weave(0,0));
        assert_ne!(f.weave(0,0), FrostMath::new(&[6;32], &[8;24]).weave(0,0));
    }
    #[test]
    fn track_boundaries_and_roundtrip() {
        let f = FrostMath::new(&[1;32], &[2;24]);
        let w = TrackWave::new(&[3;32]);
        let end = DURATION_SECS*SAMPLE_RATE;
        for n in [0, SYNC_SECS*SAMPLE_RATE-1, SYNC_SECS*SAMPLE_RATE, 150*SAMPLE_RATE, end-SYNC_SECS*SAMPLE_RATE-1, end-SYNC_SECS*SAMPLE_RATE,end-1] {
            let p = w.frame(n);
            let q = f.transform(p,n,false);
            assert_eq!(f.transform(q,n,true),p);
            if n<SYNC_SECS*SAMPLE_RATE || n>=end-SYNC_SECS*SAMPLE_RATE { assert_eq!(q,p); }
        }
    }
}
