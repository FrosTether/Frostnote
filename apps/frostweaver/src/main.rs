//! One CPU worker. A finite job ends after COUNT blocks or on cancellation.
//!
//! Remote weaving: set QOIN_NODE_HOST to the node's host and QOIN_WALLET to an
//! encrypted QoinLocker wallet file. The weaver then signs in with hello + job
//! instead of the loopback-only template command, and LOCK must be that
//! wallet's address.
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
    let key = match std::env::var_os("QOIN_WALLET") {
        Some(file) => {
            let sk = qoin_wallet::unlock(
                std::path::Path::new(&file),
                qoin_wallet::password()?.as_bytes(),
            )?;
            if qoin_wallet::address(&sk)? != miner {
                return Err("LOCK is not this wallet's address".into());
            }
            Some(sk)
        }
        None => None,
    };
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
        let raw = match &key {
            None => rpc(port, &format!("template {} {tx}", args[2]))?,
            Some(sk) => {
                let challenge = parse_hash(&rpc(port, "hello")?)?;
                let msg = [
                    b"QTST_WEAVER_JOB_V1".as_slice(),
                    &net[..],
                    &challenge[..],
                    tx.as_bytes(),
                ]
                .concat();
                let sig = qoin_crypto::sign(qoin_crypto::ML, sk, &msg)?;
                let public = qoin_crypto::public(qoin_crypto::ML, sk)?;
                rpc(
                    port,
                    &format!(
                        "job {} {tx} {} {}",
                        hex::encode(public),
                        hex::encode(challenge),
                        hex::encode(sig)
                    ),
                )?
            }
        };
        let mut b = Block::parse(&hex::decode(raw)?)?;
        if b.miner != miner || b.tx.as_ref().map_or("-".into(), |t| hex::encode(t.bytes())) != tx {
            return Err("template mismatch".into());
        }
        if net == qoin_consensus::qtst() {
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
                    phase::Tick::Share => println!("share accepted"),
                    _ => {}
                }
                Ok(())
            })?;
            println!("QTST {result} hashes={hashes}");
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
