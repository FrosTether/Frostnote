use qoin_primitives::{asert::*, hash, header::*, monetary::*, q_lut::Q_LUT, tape_b::*};
#[test]
fn lookup() {
    assert_eq!(
        hex::encode(hash(&[&Q_LUT
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<_>>()])),
        "d963dd8b013a6a363458221d439dae2598293065340545ed31fecdf035513a04"
    );
}
#[test]
fn header() {
    let mut h = reference_genesis();
    assert_eq!(
        hex::encode(h.block_id()),
        "7c47876837ff5008f1156a6b7b210de8a228df2ef6952a296a3483d6090b8609"
    );
    h.nonce = 0x0102030405060708;
    let b = h.to_bytes();
    assert_eq!(&b[96..], &[8, 7, 6, 5, 4, 3, 2, 1]);
    assert_eq!(TapeAHeader::parse(&b, MAINNET_MAGIC), Some(h));
    assert!(TapeAHeader::parse(&b, TESTNET_MAGIC).is_none());
    for n in 0..104 {
        assert!(TapeAHeader::parse(&b[..n], MAINNET_MAGIC).is_none())
    }
    assert!(TapeAHeader::parse(&[b.as_slice(), &[1]].concat(), MAINNET_MAGIC).is_none());
    for i in [0, 4, 7, 88] {
        let mut bad = b;
        bad[i] ^= 1;
        assert!(TapeAHeader::parse(&bad, MAINNET_MAGIC).is_none())
    }
}
#[test]
fn audio() {
    let id = reference_genesis().block_id();
    let mut wav = vec![];
    write_wav(&mut wav, &id, 1).unwrap();
    let samples: Vec<_> = wav[44..60]
        .chunks_exact(2)
        .map(|s| i16::from_le_bytes(s.try_into().unwrap()))
        .collect();
    assert_eq!(
        samples,
        [22434, 20815, 22794, 21293, 23120, 21741, 23415, 22157]
    );
    assert_eq!(
        hex::encode(hash(&[&wav[44..]])),
        "7227a01b396182b73c3937827fb7cbffefe03a08504147051baca19165889767"
    );
    assert_eq!(
        hex::encode(hash(&[&wav])),
        "ef4cec739111efaec274dc17a62257fa17150a9abb0c2bf7dcc88acc5926d48f"
    );
}
#[test]
fn tape_b() {
    let id = reference_genesis().block_id();
    let (b, d) = record(&id, &[0; 32]);
    assert_eq!(
        hex::encode(d),
        "b746c4b5fb20de85fb666967b6a685ea96b2ae2c5f25a39a7422fa067c4fb33d"
    );
    assert_eq!(validate_record(&b, &id, &[0; 32]), Some(d));
    assert!(validate_record(&b[..131], &id, &[0; 32]).is_none());
    for i in [0, 2, 4, 8, 12, 44, 76, 84, 92, 96, 100, 131] {
        let mut bad = b;
        bad[i] ^= 1;
        assert!(validate_record(&bad, &id, &[0; 32]).is_none())
    }
}
#[test]
fn six_asert() {
    let anchor = U256([u64::MAX, u64::MAX, u64::MAX, (1 << 44) - 1]);
    let max = U256([u64::MAX, u64::MAX, u64::MAX, (1 << 48) - 1]);
    let cases = include_str!("../../../test-vectors/asert.txt");
    assert_eq!(cases.lines().count(), 6);
    for row in cases.lines() {
        let v: Vec<_> = row.split_whitespace().collect();
        let actual = next_asert_target(anchor, v[0].parse().unwrap(), v[1].parse().unwrap(), max);
        assert_eq!(hex::encode(actual.to_be_bytes()), v[2], "{row}");
    }
}
#[test]
fn issuance() {
    assert_eq!(display(block_subsidy_atoms(0)), "13.37082420");
    assert_eq!(display(MAX_SUPPLY_ATOMS), "33000000.08241991");
    let total: u64 = (0..=TERMINAL_HEIGHT).map(block_subsidy_atoms).sum();
    assert_eq!(total, MAX_SUPPLY_ATOMS);
    assert_eq!(
        total - block_subsidy_atoms(0),
        MAX_SUPPLY_ATOMS - INITIAL_REWARD_ATOMS
    );
    assert_eq!(block_subsidy_atoms(TERMINAL_HEIGHT - 1), 83_592);
    assert_eq!(block_subsidy_atoms(TERMINAL_HEIGHT), 20_875);
    assert_eq!(block_subsidy_atoms(TERMINAL_HEIGHT + 1), 0);
    assert_eq!(block_subsidy_atoms(u64::MAX), 0);
    assert!(!validate_outputs(0, 0, &[INITIAL_REWARD_ATOMS, 1]));
    assert!(!validate_outputs(0, u64::MAX, &[0]));
    assert!(!validate_outputs(0, 0, &[u64::MAX, 1]));
    assert!(validate_outputs(0, 1, &[INITIAL_REWARD_ATOMS, 1]));
}
#[test]
fn full_stream() {
    #[derive(Default)]
    struct Sink {
        bytes: usize,
        peak: usize,
    }
    impl std::io::Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.bytes += b.len();
            self.peak = self.peak.max(b.len());
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut s = Sink::default();
    write_wav(&mut s, &reference_genesis().block_id(), 300).unwrap();
    assert_eq!(s.bytes, 57_600_044);
    assert!(s.peak <= 4096);
    assert!(write_wav(&mut s, &[0; 32], u32::MAX).is_err());
}

#[test]
fn waveform_halves_equal_full_export() {
    let seed = [77; 32];
    let mut wav = Vec::new();
    write_wav(&mut wav, &seed, 300).unwrap();
    let (a, b) = wav[44..].split_at(28_800_000);
    assert_eq!(hash(&[a]), WaveHalf::full(seed, false));
    assert_eq!(hash(&[b]), WaveHalf::full(seed, true));
}
