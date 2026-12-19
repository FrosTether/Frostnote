use qoin_primitives::{header::reference_genesis, tape_b::*, Hash};
use std::{env, fs::File, io::BufWriter, io::Write};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().collect();
    if !matches!(a.len(), 3 | 4 | 6) {
        return Err("usage: qoin-tape-b genesis|HEX OUTPUT.wav [1|300 [PARENT_HEX BLOCK_ID_HEX]]".into());
    }
    let id: Hash = if a[1] == "genesis" {
        reference_genesis().block_id()
    } else {
        hex::decode(&a[1])?.try_into().map_err(|_| "block id")?
    };
    let seconds = a.get(3).map_or(Ok(300), |s| s.parse())?;
    wav_header(seconds).ok_or("choose 1 or 300 seconds")?;
    let mut out = BufWriter::new(File::create_new(&a[2])?);
    if a.len() == 6 {
        // Linked FrostSync: opens on the parent's link, closes on this block's.
        let parent: Hash = hex::decode(&a[4])?.try_into().map_err(|_| "parent id")?;
        let block: Hash = hex::decode(&a[5])?.try_into().map_err(|_| "block id")?;
        write_linked_wav(&mut out, &id, &parent, &block, seconds)?;
    } else {
        write_wav(&mut out, &id, seconds)?;
    }
    out.flush()?;
    println!(
        "block={} params={:?} frames={} bytes={}",
        hex::encode(id),
        derive_params(&id),
        seconds * SAMPLE_RATE,
        44 + 4 * seconds * SAMPLE_RATE
    );
    Ok(())
}
