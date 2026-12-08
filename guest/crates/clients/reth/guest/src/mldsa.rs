//! The ML-DSA precompiles (0x12 ML-DSA-44, 0x13 ML-DSA-65, 0x14 ML-DSA-87) for the block guest.
//!
//! canton-zk-evm change: an EVM factory that wraps the stock one and, in every EVM built for a block, adds the
//! precompiles that `ostia_mldsa::serves` says the block has: 0x12 and 0x13 from the chain's `ostiaMlDsa.time`, 0x14
//! from its `time87`. An address that is not served, or any address with no `ostiaMlDsa` setting, is exactly the
//! stock one (a plain, cold account), as in the node.
//! Gas, output and the out-of-gas rule are all `ostia_mldsa::run`'s: nothing is decided here.

use alloy_evm::{
    eth::{EthEvm, EthEvmContext, EthEvmFactory},
    precompiles::{DynPrecompile, PrecompileInput, PrecompilesMap},
    Database, Evm, EvmEnv, EvmFactory,
};
use alloy_primitives::{Address, Bytes};
use ostia_mldsa::{Error, Settings, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};
use revm::{
    context::BlockEnv,
    context_interface::result::EVMError,
    inspector::NoOpInspector,
    precompile::{
        PrecompileError, PrecompileHalt, PrecompileId, PrecompileOutput, PrecompileResult,
    },
    primitives::hardfork::SpecId,
    Inspector,
};

/// One call of the precompile at `addr`: `ostia_mldsa::run`'s result as the EVM's.
pub fn call(addr: u8, s: &Settings, data: &[u8], gas: u64, reservoir: u64) -> PrecompileResult {
    match ostia_mldsa::run(addr, s, data, gas) {
        Ok((used, word)) => Ok(PrecompileOutput::new(used, Bytes::copy_from_slice(&word), reservoir)),
        Err(Error::OutOfGas) => Ok(PrecompileOutput::halt(PrecompileHalt::OutOfGas, reservoir)),
        // Only the served addresses are installed, and a served address has its settings, so this cannot happen.
        Err(Error::UnknownAddress) => Err(PrecompileError::Fatal("ml-dsa: unknown address".into())),
    }
}

fn precompile(addr: u8, s: Settings) -> (Address, DynPrecompile) {
    let name = match addr {
        ADDR_MLDSA44 => "ostia-mldsa44",
        ADDR_MLDSA65 => "ostia-mldsa65",
        _ => "ostia-mldsa87",
    };
    let id = PrecompileId::Custom(name.into());
    let f = move |input: PrecompileInput<'_>| call(addr, &s, input.data, input.gas, input.reservoir);
    (Address::with_last_byte(addr), DynPrecompile::new(id, f))
}

/// The stock Ethereum EVM factory plus 0x12 and 0x13 from the chain's `ostiaMlDsa.time` and 0x14 from its `time87`.
#[derive(Debug, Clone, Default)]
pub struct OstiaGuestFactory {
    inner: EthEvmFactory,
    settings: Option<Settings>,
}

impl OstiaGuestFactory {
    pub fn new(settings: Option<Settings>) -> Self {
        Self { inner: EthEvmFactory::default(), settings }
    }

    fn extend<E: Evm<Precompiles = PrecompilesMap>>(&self, evm: &mut E, block_time: BlockTime) {
        if let Some(s) = self.settings {
            let served = [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87]
                .into_iter()
                .filter(|addr| ostia_mldsa::serves(*addr, Some(&s), block_time.0))
                .map(|addr| precompile(addr, s));
            evm.precompiles_mut().extend_precompiles(served);
        }
    }
}

/// A block time as u64; a time above u64 (not a real block) counts as the largest.
struct BlockTime(u64);

impl BlockTime {
    fn of(env: &EvmEnv) -> Self {
        Self(u64::try_from(env.block_env.timestamp).unwrap_or(u64::MAX))
    }
}

impl EvmFactory for OstiaGuestFactory {
    type Evm<DB: Database, I: Inspector<EthEvmContext<DB>>> = EthEvm<DB, I, PrecompilesMap>;
    type Context<DB: Database> = EthEvmContext<DB>;
    type Tx = revm::context::TxEnv;
    type Error<DBError: core::error::Error + Send + Sync + 'static> = EVMError<DBError>;
    type HaltReason = revm::context_interface::result::HaltReason;
    type Spec = SpecId;
    type BlockEnv = BlockEnv;
    type Precompiles = PrecompilesMap;

    fn create_evm<DB: Database>(&self, db: DB, evm_env: EvmEnv) -> Self::Evm<DB, NoOpInspector> {
        let time = BlockTime::of(&evm_env);
        let mut evm = self.inner.create_evm(db, evm_env);
        self.extend(&mut evm, time);
        evm
    }

    fn create_evm_with_inspector<DB: Database, I: Inspector<Self::Context<DB>>>(
        &self,
        db: DB,
        evm_env: EvmEnv,
        inspector: I,
    ) -> Self::Evm<DB, I> {
        let time = BlockTime::of(&evm_env);
        let mut evm = self.inner.create_evm_with_inspector(db, evm_env, inspector);
        self.extend(&mut evm, time);
        evm
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::U256;
    use ostia_mldsa::Level87;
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

    const VECTORS: &str = include_str!("../../../../../mldsa/vectors/mldsa.json");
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
}
