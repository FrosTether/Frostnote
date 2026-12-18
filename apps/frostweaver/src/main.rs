//! One CPU worker. A finite job ends after COUNT blocks or on cancellation.
mod phase;
use qoin_consensus::{parse_hash, Block};
use qoin_p2p::rpc;
use qoin_pow::Worker;
use std::{
    env,
    thread::sleep,
    time::{Duration, Instant},
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if !(4..=5).contains(&args.len()) {
        return Err("frostweaver PORT LOCK COUNT [PAYMENT_FILE]".into());
    }
    let port = args[1].parse()?;
    let count = args[3].parse::<u64>()?;
    if !(1..=512).contains(&count) {
        return Err("count 1..512".into());
    }
    let status = rpc(port, "status")?;
    let net = parse_hash(status.split_whitespace().nth(1).ok_or("network")?)?;
    let miner = parse_hash(&args[2])?;
    let mut w = Worker::default();
    w.full = env::var_os("QOIN_FULL").is_some();
    let rest: u64 = env::var("QOIN_REST_MS")
        .unwrap_or_default()
        .parse()
        .unwrap_or(0);
    let start = Instant::now();
    let mut hashes = 0u64;
    for i in 0..count {
        let tx = if i == 0 && args.len() == 5 {
            hex::encode(std::fs::read(&args[4])?)
        } else {
            "-".into()
        };
        let raw = rpc(port, &format!("template {} {tx}", args[2]))?;
        let mut b = Block::parse(&hex::decode(raw)?)?;
        if b.miner != miner || b.tx.as_ref().map_or("-".into(), |t| hex::encode(t.bytes())) != tx {
            return Err("template mismatch".into());
        }
        if qoin_consensus::phased(net) {
            let result = phase::run(port, b, &mut w, rest, |tick| {
                match tick {
                    phase::Tick::Phase(seed, second, sec, solved) if sec % 15 == 0 => println!(
                        "Part {} {}s / 150s | wave={} solved={}",
                        if second { "B solving" } else { "A writing" },
                        sec,
                        hex::encode(seed),
                        solved
                    ),
                    phase::Tick::Hash => hashes += 1,
                    _ => {}
                }
                Ok(())
            })?;
            println!("{} {result} hashes={hashes}",status.split_whitespace().next().unwrap());
            continue;
        }
        loop {
            hashes += 1;
            if w.valid(&b.h, &net)? {
                break;
            }
            b.h.nonce = b.h.nonce.checked_add(1).ok_or("nonce exhausted")?;
            sleep(Duration::from_millis(rest));
        }
        let result = rpc(port, &format!("submit {}", hex::encode(b.bytes())))
            .map_err(|e| format!("rejected: {e}"))?;
        println!(
            "{} {} nonce={} hashes={} rate_mH_s={}",
            status.split_whitespace().next().unwrap(),
            result,
            b.h.nonce,
            hashes,
            u128::from(hashes) * 1_000_000 / start.elapsed().as_millis().max(1)
        );
        sleep(Duration::from_millis(rest));
    }
    Ok(())
}
