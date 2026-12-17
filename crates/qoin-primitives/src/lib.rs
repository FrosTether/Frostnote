pub mod asert;
pub mod header;
pub mod monetary;
pub mod q_lut;
pub mod tape_b;
pub type Hash = [u8; 32];
pub fn hash(parts: &[&[u8]]) -> Hash {
    use sha3::{Digest, Sha3_256};
    let mut h = Sha3_256::new();
    for part in parts {
        h.update(part);
    }
    h.finalize().into()
}
