// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The EVM factory and the executor builder of the Ostia node.
//!
//! evm2 picks a precompile set from the spec alone, before the block is in hand, so the factory leaves the
//! set stock and `configure_evm`, which runs once the EVM holds its block, swaps in a provider that serves
//! 0x12 and 0x13 when the block's time is at least the genesis' `ostiaMlDsa.time`. Before that time the EVM
//! is exactly the stock one: the two addresses are plain, cold accounts and not in the warm set.

use std::sync::Arc;

use alloy_primitives::{Address, Bytes};
use evm2::{
    evm::{
        precompile::{PrecompileOutput, PrecompileProvider},
        PrewarmSet,
    },
    interpreter::{GasTracker, Message},
    precompiles::{MovePrecompileError, PrecompileHalt, PrecompileId},
    BaseEvmTypes, Evm, PrecompileError, Precompiles, SpecId,
};
use ostia_mldsa::{Error, Settings, ADDR_MLDSA44, ADDR_MLDSA65};
use reth_chainspec::ChainSpec;
use reth_ethereum_primitives::EthPrimitives;
use reth_evm::precompile_cache::{CachedPrecompileProvider, PrecompileCacheMap, PrecompileCachePolicy};
use reth_evm_ethereum::{EthEvmConfig, EvmFactory, RethEvmFactory};
use reth_node_api::{FullNodeTypes, NodeTypes};
use reth_node_builder::{components::ExecutorBuilder, BuilderContext};

const ADDRESSES: [Address; 2] = [Address::with_last_byte(ADDR_MLDSA44), Address::with_last_byte(ADDR_MLDSA65)];

/// reth's own factory, plus 0x12 and 0x13 from the settings' time.
#[derive(Debug, Clone)]
pub struct OstiaEvmFactory {
    inner: RethEvmFactory,
    settings: Option<Settings>,
    /// The result cache of the stock precompiles once the provider is swapped (reth's own cache is behind
    /// the provider that the swap replaces). 0x12 and 0x13 never go through it.
    cache: PrecompileCacheMap<SpecId>,
}

impl OstiaEvmFactory {
    pub fn new(settings: Option<Settings>) -> Self {
        Self { inner: RethEvmFactory::default(), settings, cache: PrecompileCacheMap::default() }
    }
}

impl EvmFactory for OstiaEvmFactory {
    type Types = BaseEvmTypes;
    type SpecId = SpecId;

    fn spec_id(&self, spec: SpecId) -> SpecId {
        self.inner.spec_id(spec)
    }

    fn tx_registry(
        &self,
        spec: SpecId,
    ) -> evm2::registry::TxRegistry<BaseEvmTypes, evm2::TxResult<BaseEvmTypes>> {
        self.inner.tx_registry(spec)
    }

    fn precompiles(&self, spec: SpecId) -> Precompiles<BaseEvmTypes> {
        self.inner.precompiles(spec)
    }

    fn precompile_cache_policy(&self, spec: SpecId) -> PrecompileCachePolicy {
        self.inner.precompile_cache_policy(spec)
    }

    fn configure_evm(&self, evm: &mut Evm<'_, BaseEvmTypes>) {
        self.inner.configure_evm(evm);
        let Some(settings) = self.settings else { return };
        let time = u64::try_from(evm.block().timestamp).unwrap_or(u64::MAX);
        if !ostia_mldsa::active(Some(&settings), time) {
            return;
        }
        let spec = evm.spec_id();
        let stock = CachedPrecompileProvider::new(
            self.inner.precompiles(spec),
            self.cache.clone(),
            spec,
            self.inner.precompile_cache_policy(spec),
            false,
        );
        evm.set_precompiles(MlDsaPrecompiles { inner: stock, settings });
    }
}

/// The stock precompiles, and 0x12 and 0x13 on top.
struct MlDsaPrecompiles {
    inner: CachedPrecompileProvider<BaseEvmTypes, SpecId>,
    settings: Settings,
}

fn ours(address: &Address) -> bool {
    ADDRESSES.contains(address)
}

impl PrecompileProvider<BaseEvmTypes> for MlDsaPrecompiles {
    fn addresses(&self) -> Vec<Address> {
        let mut all = self.inner.addresses();
        all.extend(ADDRESSES);
        all
    }

    fn warm_addresses(&self, warm: &mut PrewarmSet) {
        self.inner.warm_addresses(warm);
        for address in &ADDRESSES {
            warm.warm(address);
        }
    }

    fn precompile_ids(&self) -> Vec<(Address, PrecompileId)> {
        let mut all = self.inner.precompile_ids();
        all.push((ADDRESSES[0], PrecompileId::custom("ostia-mldsa-44")));
        all.push((ADDRESSES[1], PrecompileId::custom("ostia-mldsa-65")));
        all
    }

    fn contains(&self, address: &Address) -> bool {
        ours(address) || self.inner.contains(address)
    }

    fn move_precompiles(&mut self, moves: &[(Address, Address)]) -> Result<(), MovePrecompileError> {
        self.inner.move_precompiles(moves)
    }

    fn execute(
        &mut self,
        evm: &mut Evm<'_, BaseEvmTypes>,
        message: &Message<BaseEvmTypes>,
        gas: &mut GasTracker,
    ) -> Option<Result<PrecompileOutput, PrecompileError>> {
        let address = message.call_target;
        if !ours(&address) {
            return self.inner.execute(evm, message, gas);
        }
        let addr = address.0[19];
        let input = evm.message_input(message);
        Some(match ostia_mldsa::run(addr, &self.settings, input, gas.remaining()) {
            Ok((used, word)) => match gas.spend(used) {
                Ok(()) => Ok(PrecompileOutput::new(Bytes::copy_from_slice(&word))),
                Err(err) => Err(err.into()),
            },
            Err(Error::OutOfGas) => {
                gas.spend_all();
                Err(PrecompileHalt::OutOfGas.into())
            }
            Err(Error::UnknownAddress) => unreachable!("only 0x12 and 0x13 reach here"),
        })
    }
}

/// Builds the node's EVM: stock reth's, with [`OstiaEvmFactory`]. The settings come from the genesis' `ostiaMlDsa`
/// (all four keys or none; anything else stops the node).
#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaExecutorBuilder;

impl<Node> ExecutorBuilder<Node> for OstiaExecutorBuilder
where
    Node: FullNodeTypes<Types: NodeTypes<ChainSpec = ChainSpec, Primitives = EthPrimitives>>,
{
    type EVM = EthEvmConfig<ChainSpec, OstiaEvmFactory>;

    async fn build_evm(self, ctx: &BuilderContext<Node>) -> eyre::Result<Self::EVM> {
        eyre::ensure!(!ctx.config().jit.enabled, "the Ostia node does not run the evm2 JIT");
        let chain_spec: Arc<ChainSpec> = ctx.chain_spec();
        let config = serde_json::to_value(&chain_spec.genesis().config)?;
        let settings = ostia_mldsa::settings_from_config(&config)
            .map_err(|err| eyre::eyre!("the genesis' ostiaMlDsa is not valid: {err:?}"))?;
        let mut evm_config = EthEvmConfig::new_with_evm_factory(chain_spec, OstiaEvmFactory::new(settings));
        if let Some(cache) = ctx.sender_recovery_cache() {
            evm_config = evm_config.with_sender_recovery_cache(cache.clone());
        }
        Ok(evm_config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::U256;
    use evm2::{
        env::BlockEnv,
        evm::{precompile::NoPrecompiles, InMemoryDB},
        interpreter::MessageKind,
        registry::TxRegistry,
    };

    const T: u64 = 1_000;
    const SPEC: SpecId = SpecId::OSAKA;
    const VECTORS: &str = include_str!("../../guest/mldsa/vectors/mldsa.json");

    fn settings() -> Settings {
        Settings { time: T, base44: 39_168, base65: 65_720, per_word: 42 }
    }

    /// An EVM the way the factory builds one (stock precompiles, then `configure_evm`), with a block at `time`.
    fn evm_at(factory: &OstiaEvmFactory, time: u64) -> Evm<'static, BaseEvmTypes> {
        let mut block = BlockEnv::<BaseEvmTypes>::default();
        block.timestamp = U256::from(time);
        let mut evm = Evm::<BaseEvmTypes>::new(SPEC, block, factory.tx_registry(SPEC), InMemoryDB::default(), factory.precompiles(SPEC));
        factory.configure_evm(&mut evm);
        evm
    }

    fn message(address: Address, input: Vec<u8>, gas: u64) -> Message<BaseEvmTypes> {
        Message::<BaseEvmTypes> {
            kind: MessageKind::Call,
            gas_limit: gas,
            destination: address,
            code_address: address,
            call_target: address,
            input: Bytes::from(input).into(),
            ..Default::default()
        }
    }

    fn vectors() -> Vec<(u8, Vec<u8>, Vec<u8>, u64)> {
        let doc: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
        let unhex = |s: &str| (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<u8>>();
        doc["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                let addr = u8::from_str_radix(v["addr"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
                (addr, unhex(v["input"].as_str().unwrap()), unhex(v["output"].as_str().unwrap()), v["gas"].as_u64().unwrap())
            })
            .collect()
    }

    #[test]
    fn the_stock_set_has_nothing_at_0x12_or_0x13() {
        let stock = Precompiles::<BaseEvmTypes>::base(SPEC);
        assert!(ADDRESSES.iter().all(|a| !stock.contains(a)));
    }

    #[test]
    fn before_the_time_the_set_is_the_stock_one() {
        let stock = OstiaEvmFactory::new(None);
        let ours = OstiaEvmFactory::new(Some(settings()));
        for time in [0, T - 1] {
            let evm = evm_at(&ours, time);
            assert!(ADDRESSES.iter().all(|a| !evm.precompiles().contains(a)), "time {time}");
            assert_eq!(evm.precompiles().addresses(), evm_at(&stock, time).precompiles().addresses());
            assert_eq!(evm.precompiles().precompile_ids(), evm_at(&stock, time).precompiles().precompile_ids());
            let mut warm = PrewarmSet::new();
            evm.precompiles().warm_addresses(&mut warm);
            assert!(ADDRESSES.iter().all(|a| !warm.is_warm(a)), "warm at {time}");
        }
    }

    #[test]
    fn without_settings_never() {
        let evm = evm_at(&OstiaEvmFactory::new(None), u64::MAX);
        assert!(ADDRESSES.iter().all(|a| !evm.precompiles().contains(a)));
    }

    #[test]
    fn from_the_time_the_two_are_served_and_warm() {
        let ours = OstiaEvmFactory::new(Some(settings()));
        let stock = evm_at(&OstiaEvmFactory::new(None), T);
        for time in [T, T + 1, u64::MAX] {
            let evm = evm_at(&ours, time);
            assert!(ADDRESSES.iter().all(|a| evm.precompiles().contains(a)), "time {time}");
            assert!(!evm.precompiles().contains(&Address::with_last_byte(0x14)));
            let mut want = stock.precompiles().addresses();
            want.extend(ADDRESSES);
            assert_eq!(evm.precompiles().addresses(), want);
            let mut warm = PrewarmSet::new();
            evm.precompiles().warm_addresses(&mut warm);
            assert!(ADDRESSES.iter().all(|a| warm.is_warm(a)));
            assert!(stock.precompiles().addresses().iter().all(|a| warm.is_warm(a)));
        }
    }

    #[test]
    fn every_vector_gives_its_word_and_its_gas_and_one_less_gas_fails() {
        let mut provider = MlDsaPrecompiles {
            inner: CachedPrecompileProvider::new(Precompiles::base(SPEC), PrecompileCacheMap::default(), SPEC, PrecompileCachePolicy::All, false),
            settings: settings(),
        };
        let mut evm = Evm::<BaseEvmTypes>::new(SPEC, BlockEnv::<BaseEvmTypes>::default(), TxRegistry::new(), InMemoryDB::default(), NoPrecompiles::default());
        for (i, (addr, input, want, gas)) in vectors().into_iter().enumerate() {
            let address = Address::with_last_byte(addr);
            let mut tracker = GasTracker::new(gas + 7);
            let out = provider.execute(&mut evm, &message(address, input.clone(), gas + 7), &mut tracker).expect("served").expect("answers");
            assert_eq!(out.bytes(), want.as_slice(), "vector {i}");
            assert_eq!(tracker.remaining(), 7, "vector {i}: gas");

            let mut tracker = GasTracker::new(gas - 1);
            let err = provider.execute(&mut evm, &message(address, input, gas - 1), &mut tracker).expect("served").unwrap_err();
            assert!(matches!(err, PrecompileError::Halt(PrecompileHalt::OutOfGas)), "vector {i}: {err:?}");
            assert_eq!(tracker.remaining(), 0, "vector {i}: an out-of-gas call spends all its gas");
        }
    }

    const EDGES: &str = include_str!("../../guest/mldsa/vectors/mldsa-edges.json");

    fn num(v: &serde_json::Value) -> u64 {
        v.as_str().unwrap().parse().unwrap()
    }

    /// The provider of the node's EVM (`configure_evm`'s), with the row's settings: the way the node runs it.
    fn provider(row: &serde_json::Value) -> MlDsaPrecompiles {
        let st = &row["settings"];
        MlDsaPrecompiles {
            inner: CachedPrecompileProvider::new(Precompiles::base(SPEC), PrecompileCacheMap::default(), SPEC, PrecompileCachePolicy::All, false),
            settings: Settings { time: T, base44: num(&st["base44"]), base65: num(&st["base65"]), per_word: num(&st["perWord"]) },
        }
    }

    fn evm() -> Evm<'static, BaseEvmTypes> {
        Evm::<BaseEvmTypes>::new(SPEC, BlockEnv::<BaseEvmTypes>::default(), TxRegistry::new(), InMemoryDB::default(), NoPrecompiles::default())
    }

    fn row_address(row: &serde_json::Value) -> (u8, Address) {
        let addr = u8::from_str_radix(row["addr"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
        (addr, Address::with_last_byte(addr))
    }

    /// One call through the provider's `execute`: its answer and the gas left.
    fn call(provider: &mut MlDsaPrecompiles, address: Address, input: Vec<u8>, gas: u64) -> (Option<Result<PrecompileOutput, PrecompileError>>, u64) {
        let mut tracker = GasTracker::new(gas);
        let got = provider.execute(&mut evm(), &message(address, input, gas), &mut tracker);
        (got, tracker.remaining())
    }

    // vectors/mldsa-edges.json is written by the Lean spec (formal/): the answer of every `run` row, through the node's provider.
    #[test]
    fn every_edge_run_row_is_served_as_the_spec_says() {
        let doc: serde_json::Value = serde_json::from_str(EDGES).unwrap();
        let rows = doc["run"].as_array().unwrap();
        assert!(rows.len() >= 100);
        let (mut served, mut unknown) = (0, 0);
        for (i, row) in rows.iter().enumerate() {
            let (addr, address) = row_address(row);
            let mut p = provider(row);
            let (len, limit) = (num(&row["len"]) as usize, num(&row["gasLimit"]));
            match row["result"].as_str().unwrap() {
                "UnknownAddress" => {
                    // Not ours: the stock provider's call. The stock set has 0x11 (and nothing at 0x00, 0x14 and 0xff), and the node adds nothing there.
                    unknown += 1;
                    assert!(!ours(&address), "row {i}");
                    assert_eq!(p.contains(&address), p.inner.contains(&address), "row {i}");
                    if !p.inner.contains(&address) {
                        assert!(call(&mut p, address, vec![0; len], limit).0.is_none(), "row {i}: {row}");
                    }
                }
                "OutOfGas" => {
                    served += 1;
                    let (got, left) = call(&mut p, address, vec![0; len], limit);
                    assert!(matches!(got.expect("served"), Err(PrecompileError::Halt(PrecompileHalt::OutOfGas))), "row {i}: {row}");
                    assert_eq!(left, 0, "row {i}: an out-of-gas call spends all its gas");
                }
                "ok" => {
                    served += 1;
                    let (got, left) = call(&mut p, address, vec![0; len], limit);
                    let out = got.expect("served").unwrap_or_else(|e| panic!("row {i}: {e:?} {row}"));
                    assert_eq!(left, limit - num(&row["gas"]), "row {i}: gas, addr {addr:#x}");
                    match row["output"].as_str().unwrap() {
                        "word0or1" => assert!(out.bytes()[..31] == [0; 31] && out.bytes()[31] <= 1 && out.bytes().len() == 32, "row {i}: {row}"),
                        w => assert_eq!(out.bytes().iter().map(|b| format!("{b:02x}")).collect::<String>(), w, "row {i}: {row}"),
                    }
                }
                r => panic!("row {i}: unknown result {r}"),
            }
        }
        assert!(served >= 40 && unknown >= 40, "served {served}, unknown {unknown}");
    }

    // The `gas` rows too, as far as an input fits in memory: exactly the spec's gas passes and spends exactly it, one less is out of gas.
    #[test]
    fn every_edge_gas_row_is_charged_as_the_spec_says() {
        let doc: serde_json::Value = serde_json::from_str(EDGES).unwrap();
        let rows = doc["gas"].as_array().unwrap();
        assert!(rows.len() >= 200);
        let mut checked = 0;
        for (i, row) in rows.iter().enumerate() {
            let (_, address) = row_address(row);
            let len = num(&row["len"]);
            if !ours(&address) || len > 1 << 20 {
                continue;
            }
            checked += 1;
            let want = num(&row["gas"]);
            let mut p = provider(row);
            let (got, left) = call(&mut p, address, vec![0; len as usize], want);
            let out = got.expect("served").unwrap_or_else(|e| panic!("row {i}: {e:?} {row}"));
            assert_eq!(out.bytes().len(), 32, "row {i}");
            assert_eq!(left, 0, "row {i}: the gas is exactly the spec's");
            if want > 0 {
                let (got, left) = call(&mut p, address, vec![0; len as usize], want - 1);
                assert!(matches!(got.expect("served"), Err(PrecompileError::Halt(PrecompileHalt::OutOfGas))), "row {i}: {row}");
                assert_eq!(left, 0, "row {i}");
            }
        }
        assert!(checked >= 100, "checked {checked}");
    }
}
