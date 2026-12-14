//! The ML-DSA precompiles (0x12 ML-DSA-44, 0x13 ML-DSA-65, 0x14 ML-DSA-87) and the SLH-DSA-SHA2 ones (0x15 -128s, 0x16 -192s, 0x17 -256s) for the block guest.
//!
//! canton-zk-evm change: an EVM factory that wraps the stock one and, in every EVM built for a block, adds the
//! precompiles that `ostia_mldsa::serves` and `ostia_slhdsa::serves` say the block has: 0x12 and 0x13 from the chain's
//! `ostiaMlDsa.time`, 0x14 from its `time87`, 0x15 to 0x17 from `ostiaSlhDsa.time`. An address that is not served, or any address with
//! no setting for its crate, is exactly the stock one (a plain, cold account), as in the node.
//! Gas, output and the out-of-gas rule are all `ostia_mldsa::run`'s and `ostia_slhdsa::run`'s: nothing is decided here.

use alloy_evm::precompiles::{DynPrecompile, PrecompileInput};
use alloy_primitives::{Address, Bytes};
use ostia_mldsa::{Error, Settings, ADDR_MLDSA44, ADDR_MLDSA65};
use ostia_slhdsa::{ADDR_SLHDSA128S, ADDR_SLHDSA192S};
use revm::precompile::{PrecompileError, PrecompileHalt, PrecompileId, PrecompileOutput, PrecompileResult};

pub use crate::frame::factory::OstiaGuestFactory;

/// One call of the precompile at `addr`: `ostia_mldsa::run`'s result as the EVM's.
pub fn call(addr: u8, s: &Settings, data: &[u8], gas: u64, reservoir: u64) -> PrecompileResult {
    evm_result(ostia_mldsa::run(addr, s, data, gas).map_err(|e| e == Error::OutOfGas), reservoir)
}

/// One call of the SLH-DSA precompile at `addr`: `ostia_slhdsa::run`'s result as the EVM's.
pub(crate) fn call_slhdsa(addr: u8, s: &ostia_slhdsa::Settings, data: &[u8], gas: u64, reservoir: u64) -> PrecompileResult {
    evm_result(ostia_slhdsa::run(addr, s, data, gas).map_err(|e| e == ostia_slhdsa::Error::OutOfGas), reservoir)
}

/// A family's `run` result as the EVM's: the gas it used and its word, out of gas (`Err(true)`), or an address it does not know (`Err(false)`).
fn evm_result(ran: Result<(u64, [u8; 32]), bool>, reservoir: u64) -> PrecompileResult {
    match ran {
        Ok((used, word)) => Ok(PrecompileOutput::new(used, Bytes::copy_from_slice(&word), reservoir)),
        Err(true) => Ok(PrecompileOutput::halt(PrecompileHalt::OutOfGas, reservoir)),
        // Only the served addresses are installed, and a served address has its settings, so this cannot happen.
        Err(false) => Err(PrecompileError::Fatal("precompile: unknown address".into())),
    }
}

pub(crate) fn precompile(addr: u8, s: Settings) -> (Address, DynPrecompile) {
    let name = match addr {
        ADDR_MLDSA44 => "ostia-mldsa44",
        ADDR_MLDSA65 => "ostia-mldsa65",
        _ => "ostia-mldsa87",
    };
    let id = PrecompileId::Custom(name.into());
    let f = move |input: PrecompileInput<'_>| call(addr, &s, input.data, input.gas, input.reservoir);
    (Address::with_last_byte(addr), DynPrecompile::new(id, f))
}

pub(crate) fn slhdsa_precompile(addr: u8, s: ostia_slhdsa::Settings) -> (Address, DynPrecompile) {
    let name = match addr {
        ADDR_SLHDSA128S => "ostia-slhdsa128s",
        ADDR_SLHDSA192S => "ostia-slhdsa192s",
        _ => "ostia-slhdsa256s",
    };
    let id = PrecompileId::Custom(name.into());
    let f = move |input: PrecompileInput<'_>| call_slhdsa(addr, &s, input.data, input.gas, input.reservoir);
    (Address::with_last_byte(addr), DynPrecompile::new(id, f))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_evm::{eth::EthEvmFactory, Evm, EvmEnv, EvmFactory};
    use revm::{inspector::NoOpInspector, primitives::hardfork::SpecId};
    use alloy_primitives::U256;
    use ostia_mldsa::{Level87, ADDR_MLDSA87};
    use revm::database_interface::EmptyDB;

    const T: u64 = 1_800_000_000;
    const T87: u64 = T + 3_600;
    const S: Settings = Settings { time: T, base44: 39_168, base65: 65_720, per_word: 42, l87: Some(Level87 { time87: T87, base87: 112_000 }) };
    const NO87: Settings = Settings { l87: None, ..S };

    fn env_at(time: U256) -> EvmEnv {
        let mut env: EvmEnv = EvmEnv::default();
        env.cfg_env.spec = SpecId::OSAKA;
        env.cfg_env.chain_id = 770101;
        env.block_env.timestamp = time;
        env
    }

    /// (0x12 present, 0x13 present, 0x14 present, 0x01 present)
    fn present(f: &OstiaGuestFactory, time: U256) -> (bool, bool, bool, bool) {
        let evm = f.create_evm(EmptyDB::default(), env_at(time));
        let p = evm.precompiles();
        let has = |b| p.get(&Address::with_last_byte(b)).is_some();
        (has(0x12), has(0x13), has(0x14), has(0x01))
    }

    #[test]
    fn nothing_is_added_before_the_time_the_first_two_are_from_it_and_0x14_from_time87() {
        let f = OstiaGuestFactory::new(Some(S));
        assert_eq!(present(&f, U256::from(T - 1)), (false, false, false, true));
        assert_eq!(present(&f, U256::from(T)), (true, true, false, true));
        assert_eq!(present(&f, U256::from(T + 1)), (true, true, false, true));
        assert_eq!(present(&f, U256::from(T87 - 1)), (true, true, false, true));
        assert_eq!(present(&f, U256::from(T87)), (true, true, true, true));
        assert_eq!(present(&f, U256::from(T87 + 1)), (true, true, true, true));
        assert_eq!(present(&f, U256::MAX), (true, true, true, true));
    }

    #[test]
    fn without_time87_and_base87_0x14_is_never_added() {
        let f = OstiaGuestFactory::new(Some(NO87));
        assert_eq!(present(&f, U256::from(T - 1)), (false, false, false, true));
        assert_eq!(present(&f, U256::from(T)), (true, true, false, true));
        assert_eq!(present(&f, U256::from(T87)), (true, true, false, true));
        assert_eq!(present(&f, U256::MAX), (true, true, false, true));
    }

    #[test]
    fn a_time87_before_the_time_starts_at_its_own_time() {
        // The config reader refuses it; the factory follows `serves` and nothing else.
        let early = Settings { l87: Some(Level87 { time87: 5, base87: 1 }), ..S };
        let f = OstiaGuestFactory::new(Some(early));
        assert_eq!(present(&f, U256::from(5)), (false, false, true, true));
        assert_eq!(present(&f, U256::from(T)), (true, true, true, true));
    }

    #[test]
    fn it_is_the_block_time_not_the_block_number() {
        let mut env = env_at(U256::from(T - 1));
        env.block_env.number = U256::from(u64::MAX);
        let f = OstiaGuestFactory::new(Some(S));
        let evm = f.create_evm(EmptyDB::default(), env);
        assert!(evm.precompiles().get(&Address::with_last_byte(0x12)).is_none());
    }

    #[test]
    fn without_settings_the_stock_set_is_never_changed() {
        let f = OstiaGuestFactory::new(None);
        assert_eq!(present(&f, U256::from(T)), (false, false, false, true));
        assert_eq!(present(&f, U256::MAX), (false, false, false, true));
    }

    #[test]
    fn the_stock_precompile_addresses_are_the_same_before_the_time() {
        let stock = EthEvmFactory::default().create_evm(EmptyDB::default(), env_at(U256::from(T - 1)));
        let ours = OstiaGuestFactory::new(Some(S)).create_evm(EmptyDB::default(), env_at(U256::from(T - 1)));
        for b in 0..=0xffu8 {
            let a = Address::with_last_byte(b);
            assert_eq!(stock.precompiles().get(&a).is_some(), ours.precompiles().get(&a).is_some(), "{b:#x}");
        }
    }

    #[test]
    fn the_inspector_path_adds_them_too() {
        let f = OstiaGuestFactory::new(Some(S));
        let evm = f.create_evm_with_inspector(EmptyDB::default(), env_at(U256::from(T)), NoOpInspector);
        assert!(evm.precompiles().get(&Address::with_last_byte(0x13)).is_some());
        assert!(evm.precompiles().get(&Address::with_last_byte(0x14)).is_none());
        let evm = f.create_evm_with_inspector(EmptyDB::default(), env_at(U256::from(T87)), NoOpInspector);
        assert!(evm.precompiles().get(&Address::with_last_byte(0x14)).is_some());
        let evm = f.create_evm_with_inspector(EmptyDB::default(), env_at(U256::from(T - 1)), NoOpInspector);
        assert!(evm.precompiles().get(&Address::with_last_byte(0x13)).is_none());
    }

    #[test]
    fn the_call_is_the_crates_run() {
        for (addr, base) in [(ADDR_MLDSA44, S.base44), (ADDR_MLDSA65, S.base65), (ADDR_MLDSA87, 112_000)] {
            for len in [0usize, 100, 3732, 5261, 5262, 5261 + 32, 5261 + 33, 7219, 7220, 7219 + 33, 102_400 + 7219] {
                let data = vec![7u8; len];
                let (used, word) = ostia_mldsa::run(addr, &S, &data, u64::MAX).unwrap();
                assert_eq!(used, ostia_mldsa::gas(addr, &S, len));
                assert!(used >= base);
                // Exactly the gas: passes. One less: halts out of gas.
                let ok = call(addr, &S, &data, used, 5).unwrap();
                assert_eq!(ok, PrecompileOutput::new(used, Bytes::copy_from_slice(&word), 5));
                assert_eq!(ok.bytes.len(), 32);
                let oog = call(addr, &S, &data, used - 1, 5).unwrap();
                assert_eq!(oog, PrecompileOutput::halt(PrecompileHalt::OutOfGas, 5));
            }
        }
    }

    #[test]
    fn an_unknown_address_is_fatal_not_a_result() {
        assert!(call(0x15, &S, &[], u64::MAX, 0).is_err());
        // 0x14 with no ML-DSA-87 in the settings is unknown too; with it, it answers
        assert!(call(ADDR_MLDSA87, &NO87, &[], u64::MAX, 0).is_err());
        assert!(call(ADDR_MLDSA87, &S, &[], u64::MAX, 0).is_ok());
    }

    use ostia_frames::{MlDsaSchedule, PriceEntry};

    /// The first entry S (0x12 and 0x13 from T, 0x14 from T87) and new prices from T87, the moment of the release.
    fn schedule() -> MlDsaSchedule {
        MlDsaSchedule::new(S, &[PriceEntry { time: T87, base44: 24_000, base65: 37_400, base87: 56_800, per_word: 6 }]).unwrap()
    }

    /// A transaction straight to the precompile at `addr` with `len` zero bytes, at block time `time` of the factory's schedule: its gas is the intrinsic gas
    /// (21,000 and 4 for each zero byte) and the precompile's.
    fn gas_of_a_transaction_to(f: &OstiaGuestFactory, addr: u8, len: usize, time: u64) -> u64 {
        use revm::context::TxEnv;
        use revm::primitives::TxKind;
        let mut evm = f.create_evm(EmptyDB::default(), env_at(U256::from(time)));
        let tx = TxEnv { chain_id: Some(770101), gas_limit: 8_000_000, kind: TxKind::Call(Address::with_last_byte(addr)), data: vec![0u8; len].into(), ..Default::default() };
        let out = evm.transact_raw(tx).expect("the transaction is valid").result;
        assert!(out.is_success(), "{addr:#x} at {time}: {out:?}");
        out.gas_used()
    }

    /// What a transaction to the precompile with `len` zero bytes is charged: the intrinsic gas and the precompile's, or the calldata floor (10 gas for each zero byte, EIP-7623) if that is higher.
    fn charged(price: u64, len: usize) -> u64 {
        (21_000 + 4 * len as u64 + price).max(21_000 + 10 * len as u64)
    }

    #[test]
    fn each_block_is_priced_by_the_entry_of_its_time() {
        let f = OstiaGuestFactory::from_schedule(Some(schedule()), None);
        for addr in [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87] {
            let fixed = ostia_mldsa::sizes(addr).map(|(pk, sig)| pk + sig).unwrap();
            for message in [0usize, 1, 32, 33, 1024] {
                let len = fixed + message;
                for time in [T, T + 1, T87 - 1, T87, T87 + 1, u64::MAX] {
                    if !ostia_mldsa::serves(addr, Some(&S), time) {
                        continue;
                    }
                    let want = ostia_mldsa::gas(addr, &schedule().at(time), len);
                    assert_eq!(gas_of_a_transaction_to(&f, addr, len, time), charged(want, len), "{addr:#x}, {message} message bytes, at {time}");
                }
            }
        }
    }

    #[test]
    fn the_old_prices_before_the_release_and_the_new_ones_from_it() {
        let f = OstiaGuestFactory::from_schedule(Some(schedule()), None);
        let len = 5261 + 32;
        let at = |time| gas_of_a_transaction_to(&f, ADDR_MLDSA65, len, time) - 21_000 - 4 * len as u64; // above the floor at this length
        assert_eq!(at(T), 65_720 + 42);
        assert_eq!(at(T87 - 1), 65_720 + 42);
        assert_eq!(at(T87), 37_400 + 6);
        // 0x14 starts with the new prices, at the release.
        assert_eq!(gas_of_a_transaction_to(&f, ADDR_MLDSA87, 7219 + 32, T87) - 21_000 - 4 * (7219 + 32), 56_800 + 6);
        assert!(!present_at(&f, T87 - 1).2);
    }

    fn present_at(f: &OstiaGuestFactory, time: u64) -> (bool, bool, bool, bool) {
        present(f, U256::from(time))
    }

    #[test]
    fn a_factory_made_from_one_entry_is_the_factory_of_those_settings() {
        // `new` is the one-entry schedule: the same EVM at every time.
        let a = OstiaGuestFactory::new(Some(S));
        let b = OstiaGuestFactory::from_schedule(Some(MlDsaSchedule::single(S)), None);
        for time in [0, T - 1, T, T87, u64::MAX] {
            assert_eq!(present(&a, U256::from(time)), present(&b, U256::from(time)));
            if time >= T {
                let len = 5261 + 33;
                assert_eq!(gas_of_a_transaction_to(&a, ADDR_MLDSA65, len, time), gas_of_a_transaction_to(&b, ADDR_MLDSA65, len, time));
            }
        }
    }

    const VECTORS: &str = include_str!("../../../../../mldsa/vectors/mldsa.json");
    const PRICES: &str = include_str!("../../../../../mldsa/vectors/mldsa-prices.json");
    const PINS: &str = include_str!("../../../../../../PINS");

    fn pinned(key: &str) -> &'static str {
        PINS.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).expect("PINS has the key")
    }

    // The crate's own vectors (the file the node's chain test replays), through the call the precompile makes: the word and the gas of every vector,
    // the call with exactly that gas succeeds, and with one less it halts out of gas.
    #[test]
    fn the_crates_vectors_give_their_word_and_gas() {
        use sha2::{Digest, Sha256};
        let sha: String = Sha256::digest(VECTORS).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(sha, pinned("MLDSA_VECTORS_SHA256"), "the vectors file is not the one PINS records");
        let doc: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
        let get = |k: &str| doc["settings"][k].as_u64().unwrap();
        let s = Settings {
            time: T,
            base44: get("base44"),
            base65: get("base65"),
            per_word: get("perWord"),
            l87: Some(Level87 { time87: T87, base87: get("base87") }),
        };
        let vectors = doc["vectors"].as_array().unwrap();
        assert!(vectors.len() > 60);
        assert!(vectors.iter().filter(|v| v["addr"] == "0x14").count() >= 20, "the file holds vectors for 0x14");
        let mut valid = 0;
        for (i, v) in vectors.iter().enumerate() {
            let addr = u8::from_str_radix(v["addr"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
            let input = alloy_primitives::hex::decode(v["input"].as_str().unwrap()).unwrap();
            let want = alloy_primitives::hex::decode(v["output"].as_str().unwrap()).unwrap();
            let gas = v["gas"].as_u64().unwrap();
            valid += (want[31] == 1) as usize;
            let ok = call(addr, &s, &input, gas, 3).unwrap();
            assert_eq!(ok, PrecompileOutput::new(gas, Bytes::from(want), 3), "vector {i}");
            let oog = call(addr, &s, &input, gas - 1, 3).unwrap();
            assert_eq!(oog, PrecompileOutput::halt(PrecompileHalt::OutOfGas, 3), "vector {i}");
        }
        assert!(valid > 10, "the file holds valid signatures: the check is not a stand-in");
    }

    /// The vectors of a vector file: address, input, word, gas.
    fn vectors_of(text: &str) -> Vec<(u8, Vec<u8>, Vec<u8>, u64)> {
        let doc: serde_json::Value = serde_json::from_str(text).unwrap();
        doc["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                let addr = u8::from_str_radix(v["addr"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
                let hex = |k: &str| alloy_primitives::hex::decode(v[k].as_str().unwrap()).unwrap();
                (addr, hex("input"), hex("output"), v["gas"].as_u64().unwrap())
            })
            .collect()
    }

    fn prices_of(text: &str) -> PriceEntry {
        let doc: serde_json::Value = serde_json::from_str(text).unwrap();
        let get = |k: &str| doc["settings"][k].as_u64().unwrap();
        PriceEntry { time: 0, base44: get("base44"), base65: get("base65"), base87: get("base87"), per_word: get("perWord") }
    }

    /// The release's time in the schedule of the next test.
    const RELEASE: u64 = T87 + 1_000;

    /// The schedule of the two vector files: the first entry is `mldsa.json`'s settings (0x12 and 0x13 from `T`, 0x14 from `T87`, both before the release), the price entry at
    /// `RELEASE` is `mldsa-prices.json`'s.
    fn file_schedule() -> MlDsaSchedule {
        let old = prices_of(VECTORS);
        let base = Settings { time: T, base44: old.base44, base65: old.base65, per_word: old.per_word, l87: Some(Level87 { time87: T87, base87: old.base87 }) };
        MlDsaSchedule::new(base, &[PriceEntry { time: RELEASE, ..prices_of(PRICES) }]).unwrap()
    }

    // The price change through the adapter: the schedule's first entry is `mldsa.json`'s settings and its entry at the release is `mldsa-prices.json`'s. Every vector of
    // `mldsa.json` just before the release gives its word and its (old) gas, every vector of `mldsa-prices.json` at the release, just after it and at `u64::MAX` gives its
    // word and its (new) gas, and one gas less halts out of gas: through the call the precompile makes, and (for the gas) through the factory's EVM.
    #[test]
    fn the_vector_files_replay_across_the_price_change() {
        let schedule = file_schedule();
        let f = OstiaGuestFactory::from_schedule(Some(schedule), None);
        let (old, new) = (vectors_of(VECTORS), vectors_of(PRICES));
        assert!(old.len() > 60 && old.len() == new.len());
        assert!(old.iter().zip(&new).all(|(o, n)| o.0 == n.0 && o.1 == n.1 && o.2 == n.2), "the same inputs and words");
        assert!(old.iter().zip(&new).any(|(o, n)| o.3 > n.3), "the price falls");
        let replay = |vectors: &[(u8, Vec<u8>, Vec<u8>, u64)], time: u64, through_the_evm: bool| {
            let s = schedule.at(time);
            for (i, (addr, input, want, gas)) in vectors.iter().enumerate() {
                assert!(ostia_mldsa::serves(*addr, Some(&s), time), "{addr:#x} is served at {time}");
                let ok = call(*addr, &s, input, *gas, 3).unwrap();
                assert_eq!(ok, PrecompileOutput::new(*gas, Bytes::from(want.clone()), 3), "vector {i} at {time}");
                let oog = call(*addr, &s, input, gas - 1, 3).unwrap();
                assert_eq!(oog, PrecompileOutput::halt(PrecompileHalt::OutOfGas, 3), "vector {i} at {time}");
                if through_the_evm {
                    assert_eq!(gas_of_a_transaction_to(&f, *addr, input.len(), time), charged(*gas, input.len()), "vector {i} at {time}: a transaction to {addr:#x}");
                }
            }
        };
        replay(&old, RELEASE - 1, true);
        replay(&new, RELEASE, true);
        replay(&new, RELEASE + 1, false);
        replay(&new, u64::MAX, true);
    }

    const EDGES: &str = include_str!("../../../../../mldsa/vectors/mldsa-edges.json");

    fn num(v: &serde_json::Value) -> u64 {
        v.as_str().unwrap().parse().unwrap()
    }

    fn row_settings(row: &serde_json::Value) -> Settings {
        let st = &row["settings"];
        Settings {
            time: T,
            base44: num(&st["base44"]),
            base65: num(&st["base65"]),
            per_word: num(&st["perWord"]),
            // "base87": null is a setting with no ML-DSA-87
            l87: st["base87"].as_str().map(|b| Level87 { time87: T87, base87: b.parse().unwrap() }),
        }
    }

    fn row_addr(row: &serde_json::Value) -> u8 {
        u8::from_str_radix(row["addr"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
    }

    fn edges() -> serde_json::Value {
        use sha2::{Digest, Sha256};
        let sha: String = Sha256::digest(EDGES).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(sha, pinned("MLDSA_EDGES_SHA256"), "the edge vectors file is not the one PINS records");
        serde_json::from_str(EDGES).unwrap()
    }

    // vectors/mldsa-edges.json is written by the Lean spec (formal/): every `run` row through the call the precompile makes, and, for the
    // addresses the factory does not serve, through the factory's EVM.
    #[test]
    fn every_edge_run_row_is_served_as_the_spec_says() {
        let doc = edges();
        let rows = doc["run"].as_array().unwrap();
        assert!(rows.len() >= 100);
        let (mut served, mut unknown) = (0, 0);
        for (i, row) in rows.iter().enumerate() {
            let (addr, s, len, limit) = (row_addr(row), row_settings(row), num(&row["len"]) as usize, num(&row["gasLimit"]));
            let input = vec![0u8; len];
            let got = call(addr, &s, &input, limit, 3);
            match row["result"].as_str().unwrap() {
                "UnknownAddress" => {
                    unknown += 1;
                    assert!(got.is_err(), "row {i}: {row}");
                    // The factory adds nothing at this address, at a time when every level the settings carry is served: the EVM has what the stock one has.
                    let stock = EthEvmFactory::default().create_evm(EmptyDB::default(), env_at(U256::from(T87)));
                    let ours = OstiaGuestFactory::new(Some(s)).create_evm(EmptyDB::default(), env_at(U256::from(T87)));
                    let a = Address::with_last_byte(addr);
                    assert_eq!(stock.precompiles().get(&a).is_some(), ours.precompiles().get(&a).is_some(), "row {i}: {row}");
                }
                "OutOfGas" => {
                    served += 1;
                    assert_eq!(got.unwrap(), PrecompileOutput::halt(PrecompileHalt::OutOfGas, 3), "row {i}: {row}");
                }
                "ok" => {
                    served += 1;
                    let ok = got.unwrap_or_else(|e| panic!("row {i}: {e:?} {row}"));
                    let want_gas = num(&row["gas"]);
                    match row["output"].as_str().unwrap() {
                        "word0or1" => assert!(ok.bytes.len() == 32 && ok.bytes[..31] == [0; 31] && ok.bytes[31] <= 1, "row {i}: {row}"),
                        w => assert_eq!(alloy_primitives::hex::encode(&ok.bytes), w, "row {i}: {row}"),
                    }
                    assert_eq!(ok, PrecompileOutput::new(want_gas, ok.bytes.clone(), 3), "row {i}: {row}");
                }
                r => panic!("row {i}: unknown result {r}"),
            }
        }
        assert!(served >= 40 && unknown >= 40, "served {served}, unknown {unknown}");
    }

    // The `gas` rows too, as far as an input fits in memory: exactly the spec's gas passes, one less halts out of gas.
    #[test]
    fn every_edge_gas_row_is_charged_as_the_spec_says() {
        let doc = edges();
        let rows = doc["gas"].as_array().unwrap();
        assert!(rows.len() >= 200);
        let mut checked = 0;
        for (i, row) in rows.iter().enumerate() {
            let (addr, s, len) = (row_addr(row), row_settings(row), num(&row["len"]));
            if !ostia_mldsa::serves(addr, Some(&s), T87) || len > 1 << 20 {
                continue;
            }
            checked += 1;
            let (want, input) = (num(&row["gas"]), vec![0u8; len as usize]);
            let ok = call(addr, &s, &input, want, 3).unwrap_or_else(|e| panic!("row {i}: {e:?} {row}"));
            assert_eq!(ok, PrecompileOutput::new(want, ok.bytes.clone(), 3), "row {i}: {row}");
            assert_eq!(ok.bytes.len(), 32, "row {i}");
            if want > 0 {
                assert_eq!(call(addr, &s, &input, want - 1, 3).unwrap(), PrecompileOutput::halt(PrecompileHalt::OutOfGas, 3), "row {i}: {row}");
            }
        }
        assert!(checked >= 70, "checked {checked}");
    }

    // ---- SLH-DSA-SHA2 at 0x15, 0x16 and 0x17 ----

    const SLH_VECTORS: &str = include_str!("../../../../../slhdsa/vectors/slhdsa.json");

    /// The settings of its vector file (settings A).
    fn slh_settings() -> ostia_slhdsa::Settings {
        let doc: serde_json::Value = serde_json::from_str(SLH_VECTORS).unwrap();
        let get = |k: &str| doc["settings"][k].as_u64().unwrap();
        ostia_slhdsa::Settings { time: get("time"), base128s: get("base128s"), base192s: get("base192s"), base256s: get("base256s"), per_word: get("perWord") }
    }

    /// (0x12 to 0x14 present, 0x15 to 0x17 present) in the EVM of a block at `time`.
    fn families_at(f: &OstiaGuestFactory, time: u64) -> (bool, bool) {
        let evm = f.create_evm(EmptyDB::default(), env_at(U256::from(time)));
        let has = |b: u8| evm.precompiles().get(&Address::with_last_byte(b)).is_some();
        assert!((0x15..=0x17).all(|b| has(b)) || (0x15..=0x17).all(|b| !has(b)), "the SLH-DSA ones come together, at {time}");
        assert!(!has(0x18), "0x18 at {time}");
        ((0x12..=0x14).any(|b| has(b)), (0x15..=0x17).all(|b| has(b)))
    }

    // S1: `ostiaSlhDsa` and no `ostiaMlDsa` serve 0x15 to 0x17 from the SLH-DSA time and nothing at 0x12 to 0x14.
    #[test]
    fn slhdsa_alone_adds_its_three_addresses_from_its_time_and_nothing_at_0x12_to_0x14() {
        let s = slh_settings();
        let f = OstiaGuestFactory::from_schedule(None, Some(s));
        assert_eq!(families_at(&f, s.time - 1), (false, false));
        for time in [s.time, s.time + 1, u64::MAX] {
            assert_eq!(families_at(&f, time), (false, true), "time {time}");
        }
        let f = OstiaGuestFactory::new(None);
        assert_eq!(families_at(&f, s.time), (false, false), "no settings at all: the stock set");
    }

    // Each family is served from its own time.
    #[test]
    fn with_both_settings_each_family_is_added_from_its_own_time() {
        let slh = ostia_slhdsa::Settings { time: T + 100, ..slh_settings() };
        let f = OstiaGuestFactory::from_schedule(Some(MlDsaSchedule::single(S)), Some(slh));
        for (time, mldsa, slhdsa) in [(T - 1, false, false), (T, true, false), (T + 99, true, false), (T + 100, true, true), (T87, true, true), (u64::MAX, true, true)] {
            assert_eq!(families_at(&f, time), (mldsa, slhdsa), "time {time}");
        }
    }

    // S2: every vector of `slhdsa.json` through the call the precompile makes: its word and its gas, exactly that gas succeeds, and one less halts out of gas.
    #[test]
    fn the_slhdsa_vectors_give_their_word_and_gas() {
        let s = slh_settings();
        let vectors = vectors_of(SLH_VECTORS);
        assert!(vectors.len() >= 60 && [0x15, 0x16, 0x17].iter().all(|a| vectors.iter().any(|v| v.0 == *a)), "the file has vectors for every address");
        let mut valid = 0;
        for (i, (addr, input, want, gas)) in vectors.into_iter().enumerate() {
            valid += (want[31] == 1) as usize;
            assert_eq!(call_slhdsa(addr, &s, &input, gas, 3).unwrap(), PrecompileOutput::new(gas, Bytes::from(want), 3), "vector {i}");
            assert_eq!(call_slhdsa(addr, &s, &input, gas - 1, 3).unwrap(), PrecompileOutput::halt(PrecompileHalt::OutOfGas, 3), "vector {i}");
        }
        assert!(valid >= 6, "the file holds valid signatures: the check is not a stand-in");
    }

    // P1's by-hand gas table (settings A): exactly this gas passes, one less halts out of gas.
    #[test]
    fn the_gas_at_the_edges_of_the_slhdsa_table() {
        let s = slh_settings();
        for (addr, len, gas) in [
            (0x15u8, 0usize, 1_000u64),
            (0x15, 7_888, 1_000),
            (0x15, 7_889, 1_006),
            (0x15, 7_921, 1_012),
            (0x15, 110_288, 20_200),
            (0x16, 16_272, 2_000),
            (0x16, 16_273, 2_006),
            (0x16, 16_305, 2_012),
            (0x17, 29_856, 3_000),
            (0x17, 29_857, 3_006),
            (0x17, 132_256, 22_200),
        ] {
            let input = vec![0u8; len];
            assert_eq!(call_slhdsa(addr, &s, &input, gas, 3).unwrap(), PrecompileOutput::new(gas, Bytes::from(vec![0u8; 32]), 3), "{addr:#x} at {len}");
            assert_eq!(call_slhdsa(addr, &s, &input, gas - 1, 3).unwrap(), PrecompileOutput::halt(PrecompileHalt::OutOfGas, 3), "{addr:#x} at {len}");
        }
        // An address the crate does not know is fatal, as for ML-DSA.
        assert!(call_slhdsa(0x14, &s, &[], u64::MAX, 0).is_err());
    }
}
