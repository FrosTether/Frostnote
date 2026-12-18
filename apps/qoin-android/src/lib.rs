//! Shared native core of the Qoin.me wallet and QoinWeaver Android apps.
//!
//! The logic is plain Rust (tested on Linux against a real qoin-node); the JNI
//! surface in `jni_api.rs` only converts strings and forwards callbacks.
//! Wallet files are the same 4096-byte QDEVSK01 files QoinLocker writes.
#[allow(dead_code)]
#[path = "../../frostweaver/src/phase.rs"]
mod phase;
mod jni_api;

use phase::Tick;
use qoin_consensus::{parse_hash, qtst, Block};
use qoin_p2p::rpc;
use qoin_pow::Worker;
use std::{
    net::{TcpStream, ToSocketAddrs},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};

pub type R<T> = Result<T, String>;
fn s<E: ToString>(e: E) -> String {
    e.to_string()
}

pub const DEFAULT_HOST: &str = "rpc.finux.tech";
pub const DEFAULT_PORT: u16 = 18731;
static STOP: AtomicBool = AtomicBool::new(false);

fn check_host(host: &str) -> R<()> {
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b':')
    {
        return Err("Node host must be a hostname or IP address".into());
    }
    Ok(())
}

/// One QDEV request to HOST:PORT. `ERR x` replies become `Err(x)`.
pub fn request(host: &str, port: u16, cmd: &str) -> R<String> {
    check_host(host)?;
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("{host}: {e}"))?
        .next()
        .ok_or("host not found")?;
    let mut st = TcpStream::connect_timeout(&addr, Duration::from_secs(8))
        .map_err(|e| format!("{host}:{port}: {e}"))?;
    qoin_p2p::setup(&st).map_err(s)?;
    qoin_p2p::send(&mut st, cmd).map_err(s)?;
    let r = qoin_p2p::read(st).map_err(s)?;
    match r.strip_prefix("ERR ") {
        Some(e) => Err(e.into()),
        None => Ok(r),
    }
}

// ---- Wallet (Qoin.me) ----------------------------------------------------

pub fn wallet_create(path: &str, pass: &str) -> R<String> {
    Ok(hex::encode(qoin_wallet::new(Path::new(path), pass.as_bytes())?))
}
pub fn wallet_address(path: &str, pass: &str) -> R<String> {
    let sk = qoin_wallet::unlock(Path::new(path), pass.as_bytes())?;
    Ok(hex::encode(qoin_wallet::address(&sk)?))
}
/// Verify SRC opens with PASS, copy it to DST (new file), verify the copy.
pub fn wallet_import(src: &str, dst: &str, pass: &str) -> R<String> {
    Ok(hex::encode(qoin_wallet::restore(
        Path::new(src),
        Path::new(dst),
        pass.as_bytes(),
    )?))
}
/// Restore a QTSTBK01 name bundle into a new wallet file. Returns "name.qoin.me ADDRESS".
pub fn bundle_restore(src: &str, dst: &str, pass: &str) -> R<String> {
    let (owner, name) = qoin_wallet::recover_named(Path::new(src), Path::new(dst), pass.as_bytes())?;
    Ok(format!("{name} {}", hex::encode(owner)))
}
/// Seal WALLET into a QTSTBK01 bundle for NAME, after checking NAME resolves to it.
pub fn bundle_backup(host: &str, port: u16, wallet: &str, dst: &str, pass: &str, name: &str) -> R<String> {
    let code = qoin_consensus::name_code(name)?;
    let owner = parse_hash(&request(host, port, &format!("resolve {name}"))?)?;
    qoin_wallet::backup_named(Path::new(wallet), Path::new(dst), pass.as_bytes(), owner, code)?;
    Ok(hex::encode(owner))
}

// ---- Weaver (QoinWeaver) -------------------------------------------------

pub trait Events {
    /// Once per second of a round.
    fn tick(&mut self, part_b: bool, sec: u32, solved: bool, hashes: u64, shares: u64) -> R<()>;
    fn log(&mut self, msg: &str) -> R<()>;
    /// A round ended: `won` with the node's reply, or not with the reason.
    fn round(&mut self, height: u64, won: bool, msg: &str) -> R<()>;
}

pub fn stop() {
    STOP.store(true, Ordering::SeqCst)
}
fn stopped() -> bool {
    STOP.load(Ordering::SeqCst)
}
fn wait(d: Duration) {
    let end = Instant::now() + d;
    while !stopped() && Instant::now() < end {
        sleep(Duration::from_millis(100))
    }
}

/// Weave signed QTST rounds on HOST:PORT for the wallet at WALLET until `stop()`.
/// Same protocol as `QOIN_WALLET=... frostweaver`: hello, job, seal, share, finish.
pub fn weave(host: &str, port: u16, wallet: &str, pass: &str, rest_ms: u64, ev: &mut impl Events) -> R<String> {
    STOP.store(false, Ordering::SeqCst);
    check_host(host)?;
    // phase::run reaches the node through qoin_p2p::rpc, which reads this.
    std::env::set_var("QOIN_NODE_HOST", host);
    ev.log("Unlocking wallet")?;
    let sk = qoin_wallet::unlock(Path::new(wallet), pass.as_bytes())?;
    let miner = qoin_wallet::address(&sk)?;
    let public = qoin_crypto::public(qoin_crypto::ML, &sk)?;
    ev.log(&format!("Weaving for {}", hex::encode(miner)))?;
    let status = rpc(port, "status")?;
    let net = parse_hash(status.split_whitespace().nth(1).ok_or("bad status reply")?)?;
    if net != qtst() {
        return Err("This node is not on QTST v3".into());
    }
    ev.log(&format!("Node {host}:{port} is on QTST"))?;
    let mut w = Worker::default(); // light mode: 256 MiB, fine for a phone
    let (mut hashes, mut shares) = (0u64, 0u64);
    while !stopped() {
        let job = || -> R<Block> {
            let challenge = parse_hash(&rpc(port, "hello")?)?;
            let msg = [b"QTST_WEAVER_JOB_V1".as_slice(), &net[..], &challenge[..], b"-"].concat();
            let sig = qoin_crypto::sign(qoin_crypto::ML, &sk, &msg)?;
            let raw = rpc(
                port,
                &format!("job {} - {} {}", hex::encode(&public), hex::encode(challenge), hex::encode(sig)),
            )?;
            let b = Block::parse(&hex::decode(raw).map_err(s)?)?;
            if b.miner != miner || b.tx.is_some() {
                return Err("node sent a job for someone else".into());
            }
            Ok(b)
        };
        let b = match job() {
            Ok(b) => b,
            Err(e) => {
                ev.log(&format!("Could not get a job: {e}. Retrying in 15 s"))?;
                wait(Duration::from_secs(15));
                continue;
            }
        };
        let height = b.h.height;
        ev.log(&format!("Block {height}: Part A (150 s), then Part B (150 s)"))?;
        // Build the RandomX cache now, not in the middle of Part B.
        w.digest(&b.h, &net)?;
        // A failing callback (the app side) ends weaving; a failed round does not.
        let mut fatal: Option<String> = None;
        let result = phase::run(port, b, &mut w, rest_ms, |t| match t {
            Tick::Check if stopped() => Err("stopped".into()),
            Tick::Hash => {
                hashes += 1;
                Ok(())
            }
            Tick::Share => {
                shares += 1;
                Ok(())
            }
            Tick::Phase(_, part_b, sec, solved) => ev.tick(part_b, sec, solved, hashes, shares).map_err(|e| {
                fatal = Some(e.clone());
                e
            }),
            _ => Ok(()),
        });
        if let Some(e) = fatal {
            return Err(e);
        }
        if stopped() {
            break;
        }
        match result {
            Ok(m) => ev.round(height, true, &m)?,
            Err(e) => {
                ev.round(height, false, &e)?;
                wait(Duration::from_secs(3));
            }
        }
    }
    Ok("Stopped".into())
}
