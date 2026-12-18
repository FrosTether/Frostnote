//! Wallet round trips, and (with QOIN_TEST_NODE=host:port) one full signed weave
//! round against a running QTST qoin-node, exactly as the phone would do it.
use qoin_android::*;

fn tmp(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("qoin-android-{}-{name}", std::process::id()));
    let _ = std::fs::remove_file(&d);
    d.to_string_lossy().into()
}

#[test]
fn wallet_round_trip() {
    let (a, b) = (tmp("a.wallet"), tmp("b.wallet"));
    assert!(wallet_create(&a, "short").is_err());
    let addr = wallet_create(&a, "correct horse battery").unwrap();
    assert_eq!(addr.len(), 64);
    assert!(wallet_create(&a, "correct horse battery").is_err(), "must not overwrite");
    assert_eq!(wallet_address(&a, "correct horse battery").unwrap(), addr);
    assert!(wallet_address(&a, "wrong password here").is_err());
    assert_eq!(wallet_import(&a, &b, "correct horse battery").unwrap(), addr);
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    assert!(request("bad host!", 1, "status").is_err());
}

struct Log {
    rounds: Vec<(u64, bool, String)>,
    last_hashes: u64,
}
impl Events for Log {
    fn tick(&mut self, part_b: bool, sec: u32, solved: bool, hashes: u64, shares: u64) -> R<()> {
        self.last_hashes = hashes;
        if sec % 30 == 0 {
            eprintln!("Part {} {sec}s solved={solved} hashes={hashes} shares={shares}", if part_b { "B" } else { "A" });
        }
        Ok(())
    }
    fn log(&mut self, msg: &str) -> R<()> {
        eprintln!("log: {msg}");
        Ok(())
    }
    fn round(&mut self, height: u64, won: bool, msg: &str) -> R<()> {
        eprintln!("round {height} won={won}: {msg}");
        self.rounds.push((height, won, msg.into()));
        stop();
        Ok(())
    }
}

#[test]
fn weave_one_round() {
    let Ok(node) = std::env::var("QOIN_TEST_NODE") else {
        eprintln!("QOIN_TEST_NODE unset; skipping");
        return;
    };
    let (host, port) = node.rsplit_once(':').unwrap();
    let w = tmp("weaver.wallet");
    let addr = wallet_create(&w, "correct horse battery").unwrap();
    let mut log = Log { rounds: vec![], last_hashes: 0 };
    weave(host, port.parse().unwrap(), &w, "correct horse battery", 0, &mut log).unwrap();
    assert_eq!(log.rounds.len(), 1);
    let (_, won, msg) = &log.rounds[0];
    assert!(*won, "round failed: {msg}");
    assert!(log.last_hashes > 0);
    let bal = request(host, port.parse().unwrap(), &format!("balance {addr}")).unwrap();
    eprintln!("balance {bal}");
    let immature = bal.split("immature=").nth(1).unwrap_or("");
    assert!(immature.bytes().any(|b| (b'1'..=b'9').contains(&b)), "no reward: {bal}");
}
