use sha3::{Digest, Sha3_256};

pub const SAMPLE_RATE: u32 = 48_000;
pub const DURATION_SECS: u32 = 300;
pub const AMPLITUDE_SCALE: i32 = 24_576;
pub const SOLFEGGIO_HZ: [u64; 9] = [174, 285, 396, 417, 528, 639, 741, 852, 963];
pub const EXP_OFFSETS_NHZ: [u64; 4] = [
    4_000_000_000,
    7_830_000_000,
    10_100_000_000,
    11_110_000_000,
];
pub const SYNC_SECS: u32 = 4;
pub const SYNC_HZ: u32 = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TapeBParams {
    pub f_l_nhz: u64,
    pub f_r_nhz: u64,
    pub phase0_l: u32,
    pub phase0_r: u32,
    pub inc_l: u32,
    pub inc_r: u32,
}

pub fn phase_increment_48k(f_nhz: u64) -> u32 {
    let num: u128 = (f_nhz as u128) * (1u128 << 32) + 24_000_000_000_000u128;
    (num / 48_000_000_000_000u128) as u32
}

pub fn derive_params(block_id: &[u8; 32]) -> TapeBParams {
    let s_idx = (u64::from_le_bytes(block_id[0..8].try_into().unwrap()) % 9) as usize;
    let f_l_nhz = SOLFEGGIO_HZ[s_idx] * 1_000_000_000;
    let f_r_nhz = f_l_nhz + EXP_OFFSETS_NHZ[0];
    let phase0_l = u32::from_le_bytes(block_id[16..20].try_into().unwrap());
    let phase0_r = u32::from_le_bytes(block_id[20..24].try_into().unwrap());
    TapeBParams {
        f_l_nhz,
        f_r_nhz,
        phase0_l,
        phase0_r,
        inc_l: phase_increment_48k(f_l_nhz),
        inc_r: phase_increment_48k(f_r_nhz),
    }
}

#[inline]
pub fn synth_sample_i16(phase: u32, q_lut: &[u16; 1025]) -> i16 {
    let quadrant = (phase >> 30) & 3;
    let mut pos = phase & 0x3FFF_FFFF;
    if quadrant == 1 || quadrant == 3 {
        pos = 0x4000_0000 - pos;
    }
    let idx = (pos >> 20) as usize;
    let frac = (pos & 0x000F_FFFF) as i64;
    let val: i64 = if idx >= 1024 {
        q_lut[1024] as i64
    } else {
        let y0 = q_lut[idx] as i64;
        let y1 = q_lut[idx + 1] as i64;
        y0 + (((y1 - y0) * frac) >> 20)
    };
    let signed = if quadrant >= 2 { -val } else { val };
    ((signed * AMPLITUDE_SCALE as i64) >> 15) as i16
}

pub fn tape_b_record_id(
    tape_a_block_id: &[u8; 32],
    prev_tape_b_id: &[u8; 32],
    params: &TapeBParams,
    pcm_1s_sha3_256: &[u8; 32],
) -> ([u8; 132], [u8; 32]) {
    let mut rec = [0u8; 132];
    rec[0..2].copy_from_slice(&1u16.to_le_bytes());
    rec[2..4].copy_from_slice(&1u16.to_le_bytes());
    rec[4..8].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    rec[8..12].copy_from_slice(&DURATION_SECS.to_le_bytes());
    rec[12..44].copy_from_slice(tape_a_block_id);
    rec[44..76].copy_from_slice(prev_tape_b_id);
    rec[76..84].copy_from_slice(&params.f_l_nhz.to_le_bytes());
    rec[84..92].copy_from_slice(&params.f_r_nhz.to_le_bytes());
    rec[92..96].copy_from_slice(&params.phase0_l.to_le_bytes());
    rec[96..100].copy_from_slice(&params.phase0_r.to_le_bytes());
    rec[100..132].copy_from_slice(pcm_1s_sha3_256);
    let mut hasher = Sha3_256::new();
    hasher.update(b"WAVENOTE_TAPE_B_REC_V2");
    hasher.update(rec);
    (rec, hasher.finalize().into())
}

use crate::{q_lut::Q_LUT, Hash};
use std::io::{self, Write};
pub fn wav_header(seconds: u32) -> Option<[u8; 44]> {
    if !matches!(seconds, 1 | DURATION_SECS) {
        return None;
    }
    let mut h = [0; 44];
    let size = seconds * SAMPLE_RATE * 4;
    h[..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + size).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..24].copy_from_slice(&[1, 0, 2, 0]);
    h[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(4 * SAMPLE_RATE).to_le_bytes());
    h[32..36].copy_from_slice(&[4, 0, 16, 0]);
    h[36..40].copy_from_slice(b"data");
    h[40..].copy_from_slice(&size.to_le_bytes());
    Some(h)
}
pub fn write_pcm(out: impl Write, id: &Hash, seconds: u32) -> io::Result<()> {
    if !matches!(seconds, 1 | DURATION_SECS) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    write_range(out, id, 0, seconds)
}
/// Canonical v4 track: exact 40 Hz, 1200 frames per period, both boundaries.
pub struct TrackWave {
    params: TapeBParams,
    theta_inc: u32,
    alpha_inc: u32,
    alpha_offset_nhz: u64,
    links: Option<(Link, Link)>,
}

/// Beat of the FrostSync link: the right ear sits 40 Hz above the left.
pub const LINK_BEAT_NHZ: u64 = 40_000_000_000;
/// A FrostSync link joins two blocks with one binaural 40 Hz sine pair.
/// Block N ends with link(N's ID); block N+1 opens with link(its parent ID),
/// which is the same ID, so the two four-second segments are identical.
/// Audio only: the link is never part of a consensus commitment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub carrier_nhz: u64,
    phase_l: u32,
    phase_r: u32,
    inc_l: u32,
    inc_r: u32,
}
impl Link {
    pub fn new(id: &Hash) -> Self {
        let carrier_nhz =
            SOLFEGGIO_HZ[(u64::from_le_bytes(id[0..8].try_into().unwrap()) % 9) as usize]
                * 1_000_000_000;
        Self {
            carrier_nhz,
            phase_l: u32::from_le_bytes(id[16..20].try_into().unwrap()),
            phase_r: u32::from_le_bytes(id[20..24].try_into().unwrap()),
            inc_l: phase_increment_48k(carrier_nhz),
            inc_r: phase_increment_48k(carrier_nhz + LINK_BEAT_NHZ),
        }
    }
    /// Frame k (0..192000) of the four-second link segment.
    pub fn frame(&self, k: u32) -> [i16; 2] {
        [
            synth_sample_i16(self.phase_l.wrapping_add(k.wrapping_mul(self.inc_l)), &Q_LUT),
            synth_sample_i16(self.phase_r.wrapping_add(k.wrapping_mul(self.inc_r)), &Q_LUT),
        ]
    }
}
/// SHA3-256 of the four-second link segment for this block ID.
pub fn link_digest(id: &Hash) -> Hash {
    let link = Link::new(id);
    let mut h = Sha3_256::new();
    let mut buf = [0u8; 3840];
    let mut k = 0;
    for _ in 0..SYNC_SECS * 50 {
        for frame in buf.chunks_exact_mut(4) {
            let [l, r] = link.frame(k);
            frame[..2].copy_from_slice(&l.to_le_bytes());
            frame[2..].copy_from_slice(&r.to_le_bytes());
            k += 1;
        }
        h.update(buf);
    }
    h.finalize().into()
}
impl TrackWave {
    pub fn new(seed: &Hash) -> Self {
        let params = derive_params(seed);
        let alpha_offset_nhz = EXP_OFFSETS_NHZ[2 + usize::from(seed[24] & 1)];
        Self {
            theta_inc: phase_increment_48k(params.f_l_nhz + EXP_OFFSETS_NHZ[1]),
            alpha_inc: phase_increment_48k(params.f_l_nhz + alpha_offset_nhz),
            params,
            alpha_offset_nhz,
            links: None,
        }
    }
    /// A track whose opening sync links to its parent and whose closing
    /// sync links to its own block ID.
    pub fn linked(seed: &Hash, parent: &Hash, id: &Hash) -> Self {
        Self {
            links: Some((Link::new(parent), Link::new(id))),
            ..Self::new(seed)
        }
    }
    pub fn frequencies(&self, second: u32) -> (u64, u64) {
        if !(SYNC_SECS..DURATION_SECS - SYNC_SECS).contains(&second) {
            return match &self.links {
                Some((intro, outro)) => {
                    let link = if second < SYNC_SECS { intro } else { outro };
                    (link.carrier_nhz, link.carrier_nhz + LINK_BEAT_NHZ)
                }
                None => (40_000_000_000, 40_000_000_000),
            };
        }
        let left = self.params.f_l_nhz;
        let offset = if second < 77 {
            EXP_OFFSETS_NHZ[0]
        } else if second < 150 {
            EXP_OFFSETS_NHZ[1]
        } else {
            self.alpha_offset_nhz
        };
        (left, left + offset)
    }
    pub fn frame(&self, n: u32) -> [i16; 2] {
        if let Some((intro, outro)) = &self.links {
            if n < SYNC_SECS * SAMPLE_RATE {
                return intro.frame(n);
            }
            if n >= (DURATION_SECS - SYNC_SECS) * SAMPLE_RATE {
                return outro.frame(n - (DURATION_SECS - SYNC_SECS) * SAMPLE_RATE);
            }
        }
        if n < SYNC_SECS * SAMPLE_RATE || n >= (DURATION_SECS - SYNC_SECS) * SAMPLE_RATE {
            let period = SAMPLE_RATE / SYNC_HZ;
            let phase = (((u64::from(n % period)) << 32) / u64::from(period)) as u32;
            let s = synth_sample_i16(phase, &Q_LUT);
            return [s, s];
        }
        let t = n - SYNC_SECS * SAMPLE_RATE;
        let stage = 73 * SAMPLE_RATE;
        let a = t.min(stage);
        let b = t.saturating_sub(stage).min(stage);
        let c = t.saturating_sub(2 * stage);
        let l = self.params.phase0_l.wrapping_add(t.wrapping_mul(self.params.inc_l));
        let r = self.params.phase0_r
            .wrapping_add(a.wrapping_mul(self.params.inc_r))
            .wrapping_add(b.wrapping_mul(self.theta_inc))
            .wrapping_add(c.wrapping_mul(self.alpha_inc));
        [synth_sample_i16(l, &Q_LUT), synth_sample_i16(r, &Q_LUT)]
    }
}
fn write_range(out: impl Write, id: &Hash, offset: u32, seconds: u32) -> io::Result<()> {
    write_track(out, &TrackWave::new(id), offset, seconds)
}
fn write_track(mut out: impl Write, track: &TrackWave, offset: u32, seconds: u32) -> io::Result<()> {
    let mut n = offset * SAMPLE_RATE;
    let mut buf = [0; 3840];
    for _ in 0..seconds * 50 {
        for frame in buf.chunks_exact_mut(4) {
            let [l, r] = track.frame(n);
            frame[..2].copy_from_slice(&l.to_le_bytes());
            frame[2..].copy_from_slice(&r.to_le_bytes());
            n += 1;
        }
        out.write_all(&buf)?;
    }
    Ok(())
}
pub fn write_wav(mut out: impl Write, id: &Hash, seconds: u32) -> io::Result<()> {
    out.write_all(&wav_header(seconds).ok_or(io::ErrorKind::InvalidInput)?)?;
    write_pcm(out, id, seconds)
}
pub fn record(id: &Hash, prev: &Hash) -> ([u8; 132], Hash) {
    let mut h = Sha3_256::new();
    write_pcm(&mut h, id, 1).expect("digest writer cannot fail");
    tape_b_record_id(id, prev, &derive_params(id), &h.finalize().into())
}
/// Five-minute WAV whose FrostSync links the block to its parent and child.
pub fn write_linked_wav(
    mut out: impl Write,
    seed: &Hash,
    parent: &Hash,
    id: &Hash,
    seconds: u32,
) -> io::Result<()> {
    out.write_all(&wav_header(seconds).ok_or(io::ErrorKind::InvalidInput)?)?;
    write_track(out, &TrackWave::linked(seed, parent, id), 0, seconds)
}
/// Tape B record v3. Commits the block's own audio (body digests A and D)
/// and both FrostSync links, and chains to the previous record. Display and
/// audit data only; never consensus.
pub fn record_v3(
    seed: &Hash,
    parent: &Hash,
    id: &Hash,
    part_a: &Hash,
    part_b: &Hash,
    prev: &Hash,
) -> Hash {
    let mut h = Sha3_256::new();
    h.update(b"WAVENOTE_TAPE_B_REC_V3");
    for part in [
        seed,
        parent,
        id,
        &link_digest(parent),
        part_a,
        part_b,
        &link_digest(id),
        prev,
    ] {
        h.update(part);
    }
    h.finalize().into()
}
pub fn validate_record(bytes: &[u8], id: &Hash, prev: &Hash) -> Option<Hash> {
    if bytes.len() != 132 {
        return None;
    }
    let (wanted, digest) = record(id, prev);
    (bytes == wanted).then_some(digest)
}

/// Incrementally hash exactly half of the canonical 48 kHz stereo waveform.
///
/// In body mode the FrostSync seconds (0-3 and 296-299) are still rendered
/// for playback by callers but are not hashed, so the 40 Hz sync can be
/// verified exactly without being part of any consensus commitment.
pub struct WaveHalf {
    seed: Hash,
    offset: u32,
    count: u32,
    body: bool,
    digest: Sha3_256,
}
pub fn is_sync_second(second: u32) -> bool {
    second < SYNC_SECS || second >= DURATION_SECS - SYNC_SECS
}
impl WaveHalf {
    pub fn new(seed: Hash, second: bool) -> Self {
        Self::with_mode(seed, second, false)
    }
    pub fn body(seed: Hash, second: bool) -> Self {
        Self::with_mode(seed, second, true)
    }
    pub fn with_mode(seed: Hash, second: bool, body: bool) -> Self {
        Self {
            seed,
            offset: if second { 150 } else { 0 },
            count: 0,
            body,
            digest: Sha3_256::new(),
        }
    }
    pub fn second(&mut self) {
        assert!(self.count < 150);
        let at = self.offset + self.count;
        if !(self.body && is_sync_second(at)) {
            write_range(&mut self.digest, &self.seed, at, 1).expect("digest writer");
        }
        self.count += 1;
    }
    pub fn finish(self) -> Hash {
        assert_eq!(self.count, 150);
        self.digest.finalize().into()
    }
    pub fn full(seed: Hash, second: bool) -> Hash {
        Self::digest(seed, second, false)
    }
    pub fn digest(seed: Hash, second: bool, body: bool) -> Hash {
        let mut wave = Self::with_mode(seed, second, body);
        for _ in 0..150 {
            wave.second()
        }
        wave.finish()
    }
}

/// The tone a block resolves to at the end of its body: the carrier and
/// the final beat offset, in nanohertz. Display only; never consensus.
pub fn resolved_tone(seed: &Hash) -> (u64, u64) {
    let (left, right) = TrackWave::new(seed).frequencies(DURATION_SECS - SYNC_SECS - 1);
    (left, right - left)
}
pub fn format_tone(seed: &Hash) -> String {
    let (carrier, offset) = resolved_tone(seed);
    format!(
        "{}+{}.{:02}Hz",
        carrier / 1_000_000_000,
        offset / 1_000_000_000,
        offset % 1_000_000_000 / 10_000_000
    )
}

#[cfg(test)]
mod body_tests {
    use super::*;
    #[test]
    fn frostsync_links_consecutive_blocks() {
        let (net, a, b, c) = ([1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]);
        let first = TrackWave::linked(&[10; 32], &net, &a);
        let second = TrackWave::linked(&[11; 32], &a, &b);
        let stranger = TrackWave::linked(&[12; 32], &c, &b);
        let end = (DURATION_SECS - SYNC_SECS) * SAMPLE_RATE;
        for k in [0, 1, 1199, 95_999, 191_999] {
            assert_eq!(first.frame(end + k), second.frame(k));
        }
        assert_ne!(first.frame(end + 7), stranger.frame(7));
        let (l, r) = second.frequencies(0);
        assert_eq!(r - l, LINK_BEAT_NHZ);
        assert_eq!(second.frame(SYNC_SECS * SAMPLE_RATE), TrackWave::new(&[11; 32]).frame(SYNC_SECS * SAMPLE_RATE));
        assert_eq!(link_digest(&a), link_digest(&a));
        assert_ne!(link_digest(&a), link_digest(&b));
    }
    #[test]
    fn tape_record_v3_depends_on_block_audio() {
        let z = [0u8; 32];
        let base = record_v3(&[5; 32], &z, &[6; 32], &[7; 32], &[8; 32], &z);
        assert_ne!(base, record_v3(&[5; 32], &z, &[6; 32], &[9; 32], &[8; 32], &z));
        assert_ne!(base, record_v3(&[5; 32], &z, &[6; 32], &[7; 32], &[9; 32], &z));
        assert_ne!(base, record_v3(&[5; 32], &[1; 32], &[6; 32], &[7; 32], &[8; 32], &z));
        assert_ne!(base, record_v3(&[5; 32], &z, &[6; 32], &[7; 32], &[8; 32], &[1; 32]));
    }
    #[test]
    fn body_digest_skips_only_frostsync() {
        let seed = [9u8; 32];
        for (second, range) in [(false, 4..150u32), (true, 150..296u32)] {
            let mut h = Sha3_256::new();
            for s in range {
                write_range(&mut h, &seed, s, 1).unwrap();
            }
            let expect: Hash = h.finalize().into();
            assert_eq!(WaveHalf::digest(seed, second, true), expect);
            assert_ne!(WaveHalf::full(seed, second), expect);
        }
    }
    #[test]
    fn resolved_tone_is_carrier_plus_alpha() {
        for seed in [[0u8; 32], [1u8; 32], [255u8; 32]] {
            let (carrier, offset) = resolved_tone(&seed);
            assert!(SOLFEGGIO_HZ.contains(&(carrier / 1_000_000_000)));
            assert!(offset == EXP_OFFSETS_NHZ[2] || offset == EXP_OFFSETS_NHZ[3]);
        }
        assert_eq!(format_tone(&[0u8; 32]), "174+10.10Hz");
    }
}
