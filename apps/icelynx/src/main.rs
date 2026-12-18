use qoin_consensus::{parse_hash, Block};
use qoin_p2p::rpc;
use qoin_primitives::monetary::display;
use std::env;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().collect();
    if a.len() < 2 {
        return Err("icelynx PORT [HEIGHT | sync DEST_PORT]".into());
    }
    let port = a[1].parse()?;
    let status = rpc(port, "status")?;
    let fields: Vec<_> = status.split_whitespace().collect();
    if fields.len() != 7 || !matches!(fields[0], "QDEV" | "QTST") {
        return Err("bad status".into());
    }
    let net = parse_hash(fields[1])?;
    let count = fields[2].parse::<u64>()?;
    if count > 900_000 {
        return Err("outside node block limit".into());
    }
    if a.len() == 2 {
        println!("{status}");
        return Ok(());
    }
    if a[2] == "sync" {
        let other = a.get(3).ok_or("destination")?.parse()?;
        let target = rpc(other, "status")?;
        if target.split_whitespace().nth(1) != Some(fields[1]) {
            return Err("network mismatch".into());
        }
        for n in 0..count {
            let block = rpc(port, &format!("get {n}"))?;
            if rpc(other, &format!("get {n}")).as_ref() == Ok(&block) {
                continue;
            }
            match rpc(other, &format!("submit {block}")) {
                Ok(line) => println!("{line}"),
                Err(e) if e == "duplicate block" => {}
                Err(e) => return Err(e.into()),
            }
        }
        println!("{}", rpc(other, "status")?);
        return Ok(());
    }
    let n = a[2].parse::<u64>()?;
    let b = Block::parse(&hex::decode(rpc(port, &format!("get {n}"))?)?)?;
    println!(
        "{} height={} block={} coinbase={} payout={} tape_b={} target={:x} work={} header={}",
        fields[0],
        n,
        hex::encode(b.h.block_id()),
        hex::encode(b.coinbase(&net)),
        display(b.payout),
        rpc(port, &format!("tape {n}"))?,
        b.h.compact_target_u64,
        qoin_consensus::work(b.h.compact_target_u64).ok_or("target")?,
        hex::encode(b.h.to_bytes())
    );
    if net == qoin_consensus::qtst() {
        println!(
            "wave_seed={} challenge={} salt={}",
            hex::encode(b.wave_seed()),
            hex::encode(b.h.tx_merkle_root),
            hex::encode(b.salt)
        );
    }
    if let Some(t) = b.tx {
        if let Some((name, id)) = t.registration()? {
            println!("registered={} owner={}", name, hex::encode(id));
            return Ok(());
        }
        println!(
            "tx={} input={} recipient={} amount={} fee={} suite=0101",
            hex::encode(t.id(&net)),
            hex::encode(t.input),
            hex::encode(t.recipient),
            display(t.amount),
            display(t.fee)
        )
    }
    Ok(())
}
