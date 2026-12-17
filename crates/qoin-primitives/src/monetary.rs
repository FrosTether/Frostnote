pub const ATOMS_PER_QOIN: u64 = 100_000_000;
pub const MAX_SUPPLY_ATOMS: u64 = 3_300_000_008_241_991;
pub const INITIAL_REWARD_ATOMS: u64 = 1_337_082_420;
pub const EPOCH_BLOCKS: u64 = 596_364;
pub const DECAY_NUM: u128 = 758_379;
pub const DECAY_DEN: u128 = 1_000_000;
pub const ACTIVE_EPOCHS: usize = 36;
pub const TERMINAL_HEIGHT: u64 = 21_434_432;
pub const TERMINAL_DUST_ATOMS: u64 = 20_875;
pub const COINBASE_MATURITY: u64 = 60;

pub const EPOCH_REWARDS: [u64; ACTIVE_EPOCHS] = {
    let mut table = [0u64; ACTIVE_EPOCHS];
    let mut r = INITIAL_REWARD_ATOMS;
    let mut i = 0;
    while i < ACTIVE_EPOCHS {
        table[i] = r;
        r = ((r as u128 * DECAY_NUM) / DECAY_DEN) as u64;
        i += 1;
    }
    table
};

#[inline]
pub const fn block_subsidy_atoms(height: u64) -> u64 {
    if height > TERMINAL_HEIGHT {
        return 0;
    }
    if height == TERMINAL_HEIGHT {
        return TERMINAL_DUST_ATOMS;
    }
    let epoch = (height / EPOCH_BLOCKS) as usize;
    if epoch < ACTIVE_EPOCHS {
        EPOCH_REWARDS[epoch]
    } else {
        0
    }
}

#[inline]
pub fn validate_coinbase_payout(height: u64, fees_atoms: u64, coinbase_out_atoms: u64) -> bool {
    let subsidy = block_subsidy_atoms(height);
    match subsidy.checked_add(fees_atoms) {
        Some(max_allowed) => coinbase_out_atoms <= max_allowed,
        None => false,
    }
}
pub fn validate_outputs(height: u64, fees: u64, outputs: &[u64]) -> bool {
    outputs
        .iter()
        .copied()
        .try_fold(0u64, u64::checked_add)
        .is_some_and(|sum| validate_coinbase_payout(height, fees, sum))
}
pub fn display(atoms: u64) -> String {
    format!("{}.{:08}", atoms / ATOMS_PER_QOIN, atoms % ATOMS_PER_QOIN)
}
