use qoin_consensus::{parse_hash, qtst, Block, Payment, State, EMPTY};
use qoin_crypto::{check, lock, ML};
use qoin_p2p::{read, send, setup};
use qoin_pow::{decode, Worker};
use qoin_primitives::{monetary::display, tape_b::record, Hash};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, TcpListener},
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
// Stored blocks per node. Block files are named with a 6-digit height, so stay
// below 1,000,000 to keep their sort order (about 9 years at 288 blocks a day).
const LIMIT: usize = 900_000;
// Each block's full ledger state is kept only for this many blocks below the
// tip. Older states are dropped to save memory, which also means the node
// refuses reorganisations deeper than this (about two hours).
const KEEP_STATE: u64 = 24;
// Remote QoinWeavers. Each weaver signs in with its wallet key and gets its own
// job, so weavers never replace each other's challenge.
const MAX_ROUNDS: usize = 64;
const ROUND_TTL: Duration = Duration::from_secs(900);
const MAX_CHALLENGES: usize = 256;
const CHALLENGE_TTL: Duration = Duration::from_secs(120);
// A share is a Part B nonce whose RandomX digest is within 2^SHARE_SHIFT of the
// block target: partial work the node can verify and count per weaver.
const SHARE_SHIFT: u32 = 6;
const SHARE_GAP: Duration = Duration::from_secs(1);
const JOB_DOMAIN: &[u8] = b"QTST_WEAVER_JOB_V1";
struct Entry {
    block: Block,
    // None once the block is more than KEEP_STATE below the tip.
    state: Option<State>,
    tape: Hash,
}
struct Round {
    started: Instant,
    block: Block,
    shares: u64,
    last_share: Option<Instant>,
}
struct Chain {
    // Keyed by the miner lock in the block template: one job per weaver.
    rounds: BTreeMap<Hash, Round>,
    // One-time sign-in challenges and when they were issued.
    challenges: BTreeMap<Hash, Instant>,
    // Block ids by height, so state pruning only visits newly expired heights.
    heights: BTreeMap<u64, Vec<Hash>>,
    // Heights below this have had their states dropped.
    pruned: u64,
    dir: PathBuf,
    receipts: PathBuf,
    initial: State,
    tip: Hash,
    entries: BTreeMap<Hash, Entry>,
    worker: Worker,
}
fn now() -> R<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
impl Chain {
    // Shared by the two loopback nodes. The timestamp is local admission policy,
    // independent of the mandatory 300-second header rule. Only validated
    // blocks may create a receipt. A relay can reuse the exact same receipt.
    fn receipt(&self, id: &Hash) -> PathBuf {
        self.receipts.join(hex::encode(id))
    }
    fn due(&self, parent: &Hash) -> R<u64> {
        if self.initial.net != qtst() || *parent == self.initial.net {
            return Ok(0);
        }
        let time = fs::read_to_string(self.receipt(parent))?.parse::<u64>()?;
        Ok(time.checked_add(300).ok_or("time overflow")?)
    }
    fn record_time(&self, id: &Hash, parent: &Hash, clock: u64, persist: bool) -> R<()> {
        let path = self.receipt(id);
        let due = self.due(parent)?;
        if clock < due {
            return Err("QTST reward clock locked".into());
        }
        if persist && !path.try_exists()? {
            let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
            let mut file = File::create_new(&tmp)?;
            write!(file, "{clock}")?;
            file.sync_all()?;
            let result = fs::hard_link(&tmp, &path);
            fs::remove_file(tmp)?;
            if let Err(e) = result {
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(e.into());
                }
            }
            File::open(&self.receipts)?.sync_all()?;
        }
        let seen = fs::read_to_string(path)?.parse::<u64>()?;
        if seen < due || seen > clock {
            return Err("invalid reward clock receipt".into());
        }
        Ok(())
    }

    fn state(&self) -> &State {
        self.entries
            .get(&self.tip)
            .and_then(|e| e.state.as_ref())
            .unwrap_or(&self.initial)
    }
    fn ingest(&mut self, b: Block, persist: bool) -> R<String> {
        self.ingest_at(b, persist, now()?)
    }
    fn ingest_at(&mut self, b: Block, persist: bool, clock: u64) -> R<String> {
        if self.entries.len() >= LIMIT {
            return Err("node block store full".into());
        }
        let id = b.h.block_id();
        if self.entries.contains_key(&id) {
            return Err("duplicate block".into());
        }
        if b.h.timestamp > clock.saturating_add(if self.initial.net == qtst() { 0 } else { 120 }) {
            return Err("future timestamp".into());
        }
        let (parent, prev) = if b.h.prev_block_id == self.initial.net {
            (&self.initial, EMPTY)
        } else {
            let e = self
                .entries
                .get(&b.h.prev_block_id)
                .ok_or("unknown parent")?;
            let state = e
                .state
                .as_ref()
                .ok_or("parent too old: reorganisation deeper than the kept state window")?;
            (state, e.tape)
        };
        let state = parent.verify(&b, &mut self.worker)?;
        if self.initial.net == qtst() && !self.receipts.as_os_str().is_empty() {
            self.record_time(&id, &b.h.prev_block_id, clock, persist)?;
        }
        let (_, tape) = record(&b.wave_seed(), &prev);
        let label = format!("{:06}-{}.blk", b.h.height, hex::encode(id));
        if persist {
            let tmp = self
                .dir
                .join(format!(".{label}.{}.tmp", std::process::id()));
            let mut f = File::create_new(&tmp)?;
            f.write_all(&b.bytes())?;
            f.sync_all()?;
            fs::rename(tmp, self.dir.join(label))?;
            File::open(&self.dir)?.sync_all()?;
        }

        let wins = state.chainwork > self.state().chainwork
            || (state.chainwork == self.state().chainwork && id < self.tip);
        let line = format!(
            "accepted height={} block={} cb={} payout={} tape_b={} tx={} issued={} best={}",
            b.h.height,
            hex::encode(id),
            hex::encode(b.coinbase(&state.net)),
            display(b.payout),
            hex::encode(tape),
            b.tx.as_ref()
                .map_or("-".into(), |t| hex::encode(t.id(&state.net))),
            display(state.issued),
            wins
        );
        if wins {
            self.tip = id
        }
        let height = b.h.height;
        self.entries.insert(
            id,
            Entry {
                block: b,
                state: Some(state),
                tape,
            },
        );
        self.heights.entry(height).or_default().push(id);
        self.prune_states();
        Ok(line)
    }
    fn prune_states(&mut self) {
        let tip_height = match self.entries.get(&self.tip) {
            Some(e) => e.block.h.height,
            None => return,
        };
        let floor = tip_height.saturating_sub(KEEP_STATE);
        if floor <= self.pruned {
            return;
        }
        let (heights, entries) = (&self.heights, &mut self.entries);
        for ids in heights.range(self.pruned..floor).map(|(_, ids)| ids) {
            for id in ids {
                if let Some(e) = entries.get_mut(id) {
                    e.state = None;
                }
            }
        }
        self.pruned = floor;
    }
    fn at(&self, height: u64) -> R<&Entry> {
        let mut e = self.entries.get(&self.tip).ok_or("empty")?;
        while height < e.block.h.height {
            e = self.entries.get(&e.block.h.prev_block_id).ok_or("parent")?;
        }
        if height != e.block.h.height {
            return Err("unknown height".into());
        }
        Ok(e)
    }
    // Loopback callers (desktop, start.sh) keep every command.
    fn request(&mut self, line: &str) -> R<String> {
        self.handle(line, true)
    }
    fn prune(&mut self) {
        let tip = self.tip;
        self.rounds
            .retain(|_, r| r.block.h.prev_block_id == tip && r.started.elapsed() < ROUND_TTL);
        self.challenges.retain(|_, at| at.elapsed() < CHALLENGE_TTL);
    }
    fn start_round(&mut self, miner: Hash, tx: Option<Payment>) -> R<String> {
        let strict = self.state().net == qtst();
        let ts = now()?
            .checked_add(if strict { 300 } else { 0 })
            .ok_or("clock")?;
        let b = self.state().template(miner, tx, ts)?;
        let bytes = hex::encode(b.bytes());
        if strict {
            self.prune();
            if !self.rounds.contains_key(&miner) && self.rounds.len() >= MAX_ROUNDS {
                return Err("weaver slots full".into());
            }
            // Same weaver asking again restarts only its own job.
            self.rounds.insert(
                miner,
                Round {
                    started: Instant::now(),
                    block: b,
                    shares: 0,
                    last_share: None,
                },
            );
        }
        Ok(bytes)
    }
    fn handle(&mut self, line: &str, local: bool) -> R<String> {
        let s = self.state();
        let args: Vec<_> = line.split_ascii_whitespace().collect();
        match args.as_slice() {
            ["status"] => Ok(format!(
                "{} {} {} {} {} {} {}",
                if s.net == qtst() { "QTST" } else { "QDEV" },
                hex::encode(s.net),
                s.next,
                hex::encode(self.tip),
                display(s.issued),
                s.chainwork,
                self.entries.len()
            )),
            ["resolve", name] if s.net == qtst() => {
                qoin_consensus::name_code(name)?;
                Ok(hex::encode(
                    s.names.get(*name).ok_or("name not registered")?,
                ))
            }
            ["handle", owner] if s.net == qtst() => {
                let id = parse_hash(owner)?;
                Ok(s.names
                    .iter()
                    .find(|(_, v)| **v == id)
                    .map_or_else(|| "-".into(), |(k, _)| k.clone()))
            }
            ["balance", owner] => {
                let owner = parse_hash(owner)?;
                let (mut free, mut immature) = (0, 0);
                for c in s.coins.values().filter(|c| c.owner == owner) {
                    if c.unlock <= s.next {
                        free += c.value
                    } else {
                        immature += c.value
                    }
                }
                Ok(format!(
                    "available={} immature={}",
                    display(free),
                    display(immature)
                ))
            }
            ["coins", owner] => {
                let owner = parse_hash(owner)?;
                let mut rows = String::from("UTXO");
                for (id, c) in &s.coins {
                    if c.owner == owner {
                        rows.push_str(&format!("\n{} {} {}", hex::encode(id), c.value, c.unlock))
                    }
                }
                Ok(rows)
            }
            ["get", n] => Ok(hex::encode(self.at(n.parse()?)?.block.bytes())),
            ["tape", n] => Ok(hex::encode(self.at(n.parse()?)?.tape)),
            ["wait"] => Ok("0".to_owned()),
            ["template", miner, payment] => {
                // Unsigned jobs only from this computer. Remote weavers use hello + job.
                if !local {
                    return Err("remote weavers must use hello and job".into());
                }
                let tx = if *payment == "-" {
                    None
                } else {
                    Some(Payment::parse(&hex::decode(payment)?)?)
                };
                self.start_round(parse_hash(miner)?, tx)
            }
            ["hello"] if s.net == qtst() => {
                self.prune();
                if self.challenges.len() >= MAX_CHALLENGES {
                    return Err("busy, retry shortly".into());
                }
                let mut challenge = EMPTY;
                File::open("/dev/urandom")?.read_exact(&mut challenge)?;
                self.challenges.insert(challenge, Instant::now());
                Ok(hex::encode(challenge))
            }
            // job PUBLIC_KEY PAYMENT|- CHALLENGE SIGNATURE
            // Signature: ML-DSA-65 over JOB_DOMAIN || network || challenge || payment text.
            // The job's coinbase pays the signing key's lock, so a weaver can only
            // start or restart its own job.
            ["job", key, payment, challenge, sig] if s.net == qtst() => {
                let key = hex::decode(key)?;
                let miner = lock(ML, &key)?;
                let net = s.net;
                let challenge = parse_hash(challenge)?;
                let at = self
                    .challenges
                    .remove(&challenge)
                    .ok_or("unknown or used challenge, say hello again")?;
                if at.elapsed() >= CHALLENGE_TTL {
                    return Err("challenge expired".into());
                }
                let msg = [JOB_DOMAIN, &net[..], &challenge[..], payment.as_bytes()].concat();
                check(ML, &key, &msg, &hex::decode(sig)?)?;
                let tx = if *payment == "-" {
                    None
                } else {
                    Some(Payment::parse(&hex::decode(payment)?)?)
                };
                self.start_round(miner, tx)
            }
            ["seal", seed, digest] if s.net == qtst() => {
                let seed = parse_hash(seed)?;
                let tip = self.tip;
                let r = self
                    .rounds
                    .values_mut()
                    .find(|r| r.block.wave_seed() == seed)
                    .ok_or("start Part A first")?;
                if r.block.h.prev_block_id != tip || r.block.salt != EMPTY {
                    return Err("stale Part A".into());
                }
                if r.started.elapsed().as_secs() < 150 {
                    return Err("Part A incomplete".into());
                }
                let digest = parse_hash(digest)?;
                if digest != qoin_primitives::tape_b::WaveHalf::full(r.block.wave_seed(), false) {
                    return Err("Part A waveform mismatch".into());
                }
                let mut salt = EMPTY;
                File::open("/dev/urandom")?.read_exact(&mut salt)?;
                r.block.seal(salt, digest);
                r.started = Instant::now();
                Ok(hex::encode(r.block.bytes()))
            }
            // share BLOCK_BYTES: a Part B nonce that meets the easier share target.
            ["share", bytes] if s.net == qtst() => {
                let b = Block::parse(&hex::decode(bytes)?)?;
                let net = s.net;
                let tip = self.tip;
                let r = self.rounds.get(&b.miner).ok_or("no job for this weaver")?;
                if r.block.salt == EMPTY || r.block.h.prev_block_id != tip {
                    return Err("Part B not started or stale".into());
                }
                if r.last_share.is_some_and(|t| t.elapsed() < SHARE_GAP) {
                    return Err("share too soon".into());
                }
                let mut expected = r.block.clone();
                expected.h.nonce = b.h.nonce;
                if expected.bytes() != b.bytes() {
                    return Err("different challenge".into());
                }
                let bound = decode(b.h.compact_target_u64).ok_or("bad target")?;
                let digest = self.worker.digest(&b.h, &net)?;
                if shift_right(digest, SHARE_SHIFT) > bound {
                    return Err("share above target".into());
                }
                let r = self.rounds.get_mut(&b.miner).ok_or("no job")?;
                r.shares += 1;
                r.last_share = Some(Instant::now());
                Ok(format!("share {}", r.shares))
            }
            ["weavers"] => {
                self.prune();
                let mut out = format!("WEAVERS {}", self.rounds.len());
                for (miner, r) in &self.rounds {
                    out.push_str(&format!(
                        "\n{} {} {} {} {} {}",
                        hex::encode(miner),
                        r.block.h.height,
                        if r.block.salt == EMPTY { "A" } else { "B" },
                        r.started.elapsed().as_secs(),
                        r.shares,
                        r.last_share
                            .map_or("-".into(), |t| t.elapsed().as_secs().to_string())
                    ));
                }
                Ok(out)
            }
            ["finish", bytes, digest] if s.net == qtst() => {
                let b = Block::parse(&hex::decode(bytes)?)?;
                let r = self.rounds.get(&b.miner).ok_or("missing Part A")?;
                if r.block.salt == EMPTY || r.block.h.prev_block_id != self.tip {
                    return Err("Part A missing or stale".into());
                }
                let mut expected = r.block.clone();
                expected.h.nonce = b.h.nonce;
                if expected.bytes() != b.bytes() {
                    return Err("different challenge".into());
                }
                if r.started.elapsed().as_secs() < 150 {
                    return Err("Part B incomplete".into());
                }
                if parse_hash(digest)?
                    != qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), true)
                {
                    return Err("Part B waveform mismatch".into());
                }
                let miner = b.miner;
                let result = self.ingest(b, true)?;
                self.rounds.remove(&miner);
                self.prune();
                Ok(result)
            }
            ["submit", bytes] => {
                let b = Block::parse(&hex::decode(bytes)?)?;
                if s.net == qtst() && !self.receipt(&b.h.block_id()).is_file() {
                    return Err("complete both phases before relay".into());
                }
                self.ingest(b, true)
            }
            _ => Err("unknown command".into()),
        }
    }
}
// Big-endian 256-bit right shift, for the share target check.
fn shift_right(h: Hash, bits: u32) -> Hash {
    let (bytes, rem) = ((bits / 8) as usize, bits % 8);
    let mut out = EMPTY;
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
fn main() -> R<()> {
    let a: Vec<_> = env::args().collect();
    if a.len() == 2 && a[1] == "--qtst-id" {
        println!("{}", hex::encode(qtst()));
        return Ok(());
    }
    if a.len() != 4 {
        return Err("qoin-node DATA_ROOT PORT NETWORK_HEX|QTST".into());
    }
    let net = if a[3] == "QTST" {
        qtst()
    } else {
        parse_hash(&a[3])?
    };
    if hex::encode(net) == "697ed0accee7bee445b93e14899a0880b38792984b73baca61896a73eab2c284"
        || hex::encode(net) == "de78d243c1ca90761b54f63db1670cabdddcf0efbf08f37e2d954adec3879a27"
    {
        return Err("retired QTST network".into());
    }
    if net == EMPTY {
        return Err("zero network".into());
    }
    // Loopback by default. QOIN_BIND=0.0.0.0 opens the port to remote weavers;
    // non-loopback callers then cannot use the unsigned template command.
    let bind: IpAddr = env::var("QOIN_BIND")
        .ok()
        .map(|v| v.parse::<IpAddr>())
        .transpose()?
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let server = TcpListener::bind((bind, a[2].parse::<u16>()?))?;
    let dir = PathBuf::from(&a[1])
        .join(if net == qtst() { "QTST" } else { "QDEV" })
        .join(hex::encode(net));
    fs::create_dir_all(&dir)?;
    let receipts = env::var_os("QTST_RECEIPTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("receipts"));
    if net == qtst() {
        fs::create_dir_all(&receipts)?;
    }
    let mut chain = Chain {
        rounds: BTreeMap::new(),
        challenges: BTreeMap::new(),
        heights: BTreeMap::new(),
        pruned: 0,
        receipts,
        dir,
        initial: State::new(net),
        tip: net,
        entries: BTreeMap::new(),
        worker: Worker::default(),
    };
    let mut files = vec![];
    for f in fs::read_dir(&chain.dir)? {
        let p = f?.path();
        if p.extension().is_some_and(|e| e == "blk") {
            files.push(p)
        }
    }
    files.sort();
    for p in files {
        if p.metadata()?.len() > 5551 {
            return Err("oversize block".into());
        }
        let b = Block::parse(&fs::read(&p)?)?;
        let expected = format!("{:06}-{}.blk", b.h.height, hex::encode(b.h.block_id()));
        if p.file_name().unwrap() != expected.as_str() {
            return Err("block filename mismatch".into());
        }
        chain.ingest(b, false)?;
    }
    println!(
        "ready {} {}",
        server.local_addr()?,
        chain.request("status")?
    );
    for incoming in server.incoming() {
        let Ok(mut stream) = incoming else { continue };
        if setup(&stream).is_err() {
            continue;
        }
        let local = stream.peer_addr().is_ok_and(|p| p.ip().is_loopback());
        if let Ok(line) = read(&mut stream) {
            let response = chain
                .handle(&line, local)
                .unwrap_or_else(|e| format!("ERR {e}"));
            if response.starts_with("accepted") || response.starts_with("ERR") {
                println!("{response}")
            }
            let _ = send(stream, &response);
        }
    }
    Ok(())
}

#[test]
fn shorter_harder_chain_wins() -> R<()> {
    let mut c = Chain {
        rounds: BTreeMap::new(),
        challenges: BTreeMap::new(),
        heights: BTreeMap::new(),
        pruned: 0,
        dir: PathBuf::new(),
        receipts: PathBuf::new(),
        initial: State::new(qtst()),
        tip: qtst(),
        entries: BTreeMap::new(),
        worker: Worker::default(),
    };
    let t = c.initial.timestamp;
    let mut parent = qtst();
    for (i, delta) in [0, 345900, 346200, 346500].into_iter().enumerate() {
        let mut b = c.state().template([7; 32], None, t + delta)?;
        b.seal(
            [7; 32],
            qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false),
        );
        while !c.worker.valid(&b.h, &qtst())? {
            b.h.nonce += 1;
        }
        if i == 0 {
            parent = b.h.block_id();
        }
        c.ingest_at(b, false, t + 400000)?;
    }
    assert_eq!((c.state().next, c.state().chainwork), (4, 20));
    for delta in [300, 600] {
        let mut b =
            c.entries[&parent]
                .state
                .as_ref()
                .unwrap()
                .template([8; 32], None, t + delta)?;
        b.seal(
            [7; 32],
            qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false),
        );
        while !c.worker.valid(&b.h, &qtst())? {
            b.h.nonce += 1;
        }
        parent = b.h.block_id();
        c.ingest_at(b, false, t + 400000)?;
    }
    assert_eq!((c.state().next, c.state().chainwork), (3, 24));
    assert_eq!(c.tip, parent);
    Ok(())
}

#[test]
fn reward_spacing_and_restart() -> R<()> {
    let d = env::temp_dir().join(format!(
        "qtst-test-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&d)?;
    let fresh = || Chain {
        rounds: BTreeMap::new(),
        challenges: BTreeMap::new(),
        heights: BTreeMap::new(),
        pruned: 0,
        dir: d.clone(),
        receipts: d.clone(),
        initial: State::new(qtst()),
        tip: qtst(),
        entries: BTreeMap::new(),
        worker: Worker::default(),
    };
    let mut c = fresh();
    let time = c.initial.timestamp;
    let start = time + 1000;
    let mut genesis = c.state().template([3; 32], None, time)?;
    genesis.seal(
        [7; 32],
        qoin_primitives::tape_b::WaveHalf::full(genesis.wave_seed(), false),
    );
    while !c.worker.valid(&genesis.h, &qtst())? {
        genesis.h.nonce += 1;
    }
    c.ingest_at(genesis.clone(), true, start)?;
    let mut c = fresh();
    c.ingest_at(genesis, false, start + 10)?;
    let mut next = c.state().template([3; 32], None, time + 300)?;
    next.seal(
        [8; 32],
        qoin_primitives::tape_b::WaveHalf::full(next.wave_seed(), false),
    );
    for gap in [0, 1, 58, 215, 299] {
        assert!(c.state().template([3; 32], None, time + gap).is_err());
        let mut invalid = next.clone();
        invalid.h.timestamp = time + gap;
        assert!(c
            .ingest_at(invalid, true, start + 400)
            .unwrap_err()
            .to_string()
            .contains("300 seconds"));
    }
    while !c.worker.valid(&next.h, &qtst())? {
        next.h.nonce += 1;
    }
    let mut future = next.clone();
    future.h.timestamp = start + 1;
    assert_eq!(
        c.ingest_at(future, true, start).unwrap_err().to_string(),
        "future timestamp"
    );
    assert_eq!(
        c.ingest_at(next.clone(), true, start + 299)
            .unwrap_err()
            .to_string(),
        "QTST reward clock locked"
    );
    assert_eq!(c.state().issued, 1337082420);
    c.ingest_at(next, true, start + 300)?;
    assert_eq!(c.state().issued, 2674164840);
    fs::remove_dir_all(d)?;
    Ok(())
}

#[test]
fn no_shortcut_for_first_reward() -> R<()> {
    let mut c = Chain {
        rounds: BTreeMap::new(),
        challenges: BTreeMap::new(),
        heights: BTreeMap::new(),
        pruned: 0,
        dir: PathBuf::new(),
        receipts: PathBuf::new(),
        initial: State::new(qtst()),
        tip: qtst(),
        entries: BTreeMap::new(),
        worker: Worker::default(),
    };
    let raw = c.request(&format!("template {} -", hex::encode([5u8; 32])))?;
    let b = Block::parse(&hex::decode(&raw)?)?;
    let seed = b.wave_seed();
    let seal = |digest: Hash| format!("seal {} {}", hex::encode(seed), hex::encode(digest));
    let finish = |bytes: &str| format!("finish {bytes} {}", hex::encode(EMPTY));
    assert!(c.request(&format!("submit {raw}")).is_err());
    assert!(c.request(&finish(&raw)).is_err());
    assert!(c
        .request(&seal(EMPTY))
        .unwrap_err()
        .to_string()
        .contains("incomplete"));
    c.rounds.values_mut().next().unwrap().started -= std::time::Duration::from_secs(151);
    assert!(c
        .request(&seal(EMPTY))
        .unwrap_err()
        .to_string()
        .contains("waveform mismatch"));
    let good = c.request(&seal(qoin_primitives::tape_b::WaveHalf::full(seed, false)))?;
    let mut modified = Block::parse(&hex::decode(&good)?)?;
    modified.payout += 1;
    assert!(c
        .request(&finish(&hex::encode(modified.bytes())))
        .unwrap_err()
        .to_string()
        .contains("different challenge"));
    assert!(c
        .request(&finish(&good))
        .unwrap_err()
        .to_string()
        .contains("Part B incomplete"));
    c.rounds.values_mut().next().unwrap().started -= std::time::Duration::from_secs(151);
    assert!(c
        .request(&finish(&good))
        .unwrap_err()
        .to_string()
        .contains("Part B waveform mismatch"));
    c.rounds.clear();
    assert!(c.request(&finish(&good)).is_err());
    assert_eq!(c.state().issued, 0);
    Ok(())
}
