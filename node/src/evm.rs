// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The EVM factory and the executor builder of the Ostia node.
//!
//! evm2 picks a precompile set from the spec alone, before the block is in hand, so the factory leaves the
//! set stock and `configure_evm`, which runs once the EVM holds its block, swaps in a provider that serves
//! 0x12 and 0x13 when the block's time is at least the genesis' `ostiaMlDsa.time`, and 0x14 when it is at least
//! `ostiaMlDsa.time87` (`ostia_mldsa::serves` decides, address by address). An address that is not served is
//! exactly the stock one: a plain, cold account, not in the warm set. With no `time87` and `base87`, 0x14 never is.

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
use ostia_mldsa::{Error, Settings, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};
use reth_chainspec::ChainSpec;
use reth_ethereum_primitives::EthPrimitives;
use reth_evm::precompile_cache::{CachedPrecompileProvider, PrecompileCacheMap, PrecompileCachePolicy};
use reth_evm_ethereum::{EthEvmConfig, EvmFactory, RethEvmFactory};
use reth_node_api::{FullNodeTypes, NodeTypes};
use reth_node_builder::{components::ExecutorBuilder, BuilderContext};

/// The three addresses of the crate, in the order of their levels. Which of them a block has is `ostia_mldsa::serves`.
const ADDRESSES: [Address; 3] =
    [Address::with_last_byte(ADDR_MLDSA44), Address::with_last_byte(ADDR_MLDSA65), Address::with_last_byte(ADDR_MLDSA87)];

/// The addresses of the crate that a block at `time` has under `settings`.
fn served_at(settings: &Settings, time: u64) -> Vec<Address> {
    ADDRESSES.into_iter().filter(|a| ostia_mldsa::serves(a.0[19], Some(settings), time)).collect()
}

/// reth's own factory, plus 0x12 and 0x13 from the settings' time and 0x14 from its own.
#[derive(Debug, Clone)]
pub struct OstiaEvmFactory {
    inner: RethEvmFactory,
    settings: Option<Settings>,
    /// The result cache of the stock precompiles once the provider is swapped (reth's own cache is behind
    /// the provider that the swap replaces). The addresses of the crate never go through it.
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
        let served = served_at(&settings, time);
        if served.is_empty() {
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
        evm.set_precompiles(MlDsaPrecompiles { inner: stock, settings, served });
    }
}

/// The stock precompiles, and the crate's addresses that the block has on top.
struct MlDsaPrecompiles {
    inner: CachedPrecompileProvider<BaseEvmTypes, SpecId>,
    settings: Settings,
    served: Vec<Address>,
}

impl MlDsaPrecompiles {
    fn ours(&self, address: &Address) -> bool {
        self.served.contains(address)
    }
}

fn id_of(address: &Address) -> PrecompileId {
    PrecompileId::custom(match address.0[19] {
        ADDR_MLDSA44 => "ostia-mldsa-44",
        ADDR_MLDSA65 => "ostia-mldsa-65",
        _ => "ostia-mldsa-87",
    })
}

impl PrecompileProvider<BaseEvmTypes> for MlDsaPrecompiles {
    fn addresses(&self) -> Vec<Address> {
        let mut all = self.inner.addresses();
        all.extend(self.served.iter().copied());
        all
    }

    fn warm_addresses(&self, warm: &mut PrewarmSet) {
        self.inner.warm_addresses(warm);
        for address in &self.served {
            warm.warm(address);
        }
    }

    fn precompile_ids(&self) -> Vec<(Address, PrecompileId)> {
        let mut all = self.inner.precompile_ids();
        all.extend(self.served.iter().map(|a| (*a, id_of(a))));
        all
    }

    fn contains(&self, address: &Address) -> bool {
        self.ours(address) || self.inner.contains(address)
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
        if !self.ours(&address) {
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
            Err(Error::UnknownAddress) => unreachable!("only served addresses reach here, and a served address has its settings"),
        })
    }
}

/// Builds the node's EVM: stock reth's, with [`OstiaEvmFactory`]. The settings come from the genesis' `ostiaMlDsa`
/// (the four keys, and `time87` with `base87` or neither; anything else stops the node).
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
    use ostia_mldsa::Level87;
    use evm2::{
        env::BlockEnv,
        evm::{precompile::NoPrecompiles, InMemoryDB},
        interpreter::MessageKind,
        registry::TxRegistry,
    };

    const T: u64 = 1_000;
    const T87: u64 = 1_500;
    const SPEC: SpecId = SpecId::OSAKA;
    const VECTORS: &str = include_str!("../../guest/mldsa/vectors/mldsa.json");

    fn settings() -> Settings {
        Settings { time: T, base44: 39_168, base65: 65_720, per_word: 42, l87: Some(Level87 { time87: T87, base87: 112_000 }) }
    }

    /// The same without ML-DSA-87: what the genesis today has.
    fn settings_no87() -> Settings {
        Settings { l87: None, ..settings() }
    }

    fn has(evm: &Evm<'_, BaseEvmTypes>, last_byte: u8) -> bool {
        evm.precompiles().contains(&Address::with_last_byte(last_byte))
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
    fn the_stock_set_has_nothing_at_0x12_0x13_or_0x14() {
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
    fn from_the_time_the_first_two_are_served_and_warm_and_0x14_is_not_yet() {
        let ours = OstiaEvmFactory::new(Some(settings()));
        let stock = evm_at(&OstiaEvmFactory::new(None), T);
        for time in [T, T + 1, T87 - 1] {
            let evm = evm_at(&ours, time);
            assert!(has(&evm, 0x12) && has(&evm, 0x13), "time {time}");
            assert!(!has(&evm, 0x14), "0x14 at {time}");
            let mut want = stock.precompiles().addresses();
            want.extend(&ADDRESSES[..2]);
            assert_eq!(evm.precompiles().addresses(), want);
            let mut ids = stock.precompiles().precompile_ids();
            ids.push((ADDRESSES[0], PrecompileId::custom("ostia-mldsa-44")));
            ids.push((ADDRESSES[1], PrecompileId::custom("ostia-mldsa-65")));
            assert_eq!(evm.precompiles().precompile_ids(), ids);
            let mut warm = PrewarmSet::new();
            evm.precompiles().warm_addresses(&mut warm);
            assert!(ADDRESSES[..2].iter().all(|a| warm.is_warm(a)));
            assert!(!warm.is_warm(&ADDRESSES[2]), "0x14 warm at {time}");
            assert!(stock.precompiles().addresses().iter().all(|a| warm.is_warm(a)));
        }
    }

    #[test]
    fn from_time87_all_three_are_served_and_warm() {
        let ours = OstiaEvmFactory::new(Some(settings()));
        let stock = evm_at(&OstiaEvmFactory::new(None), T);
        for time in [T87, T87 + 1, u64::MAX] {
            let evm = evm_at(&ours, time);
            assert!(ADDRESSES.iter().all(|a| evm.precompiles().contains(a)), "time {time}");
            assert!(!has(&evm, 0x15));
            let mut want = stock.precompiles().addresses();
            want.extend(ADDRESSES);
            assert_eq!(evm.precompiles().addresses(), want);
            let mut ids = stock.precompiles().precompile_ids();
            ids.push((ADDRESSES[0], PrecompileId::custom("ostia-mldsa-44")));
            ids.push((ADDRESSES[1], PrecompileId::custom("ostia-mldsa-65")));
            ids.push((ADDRESSES[2], PrecompileId::custom("ostia-mldsa-87")));
            assert_eq!(evm.precompiles().precompile_ids(), ids);
            let mut warm = PrewarmSet::new();
            evm.precompiles().warm_addresses(&mut warm);
            assert!(ADDRESSES.iter().all(|a| warm.is_warm(a)));
            assert!(stock.precompiles().addresses().iter().all(|a| warm.is_warm(a)));
        }
    }

    #[test]
    fn without_time87_and_base87_0x14_is_never_served() {
        let ours = OstiaEvmFactory::new(Some(settings_no87()));
        for time in [T - 1, T, T87, u64::MAX] {
            let evm = evm_at(&ours, time);
            assert!(!has(&evm, 0x14), "0x14 at {time}");
            assert_eq!(has(&evm, 0x12) && has(&evm, 0x13), time >= T, "time {time}");
        }
    }

    #[test]
    fn a_time87_before_the_time_still_starts_at_its_own_time() {
        // The config reader refuses this; the factory still follows `serves` and nothing else.
        let early = Settings { l87: Some(Level87 { time87: 10, base87: 1 }), ..settings() };
        let ours = OstiaEvmFactory::new(Some(early));
        let evm = evm_at(&ours, 10);
        assert!(has(&evm, 0x14) && !has(&evm, 0x12) && !has(&evm, 0x13));
        let evm = evm_at(&ours, T);
        assert!(ADDRESSES.iter().all(|a| evm.precompiles().contains(a)));
    }

    #[test]
    fn every_vector_gives_its_word_and_its_gas_and_one_less_gas_fails() {
        let mut provider = MlDsaPrecompiles {
            inner: CachedPrecompileProvider::new(Precompiles::base(SPEC), PrecompileCacheMap::default(), SPEC, PrecompileCachePolicy::All, false),
            settings: settings(),
            served: ADDRESSES.to_vec(),
        };
        let mut evm = Evm::<BaseEvmTypes>::new(SPEC, BlockEnv::<BaseEvmTypes>::default(), TxRegistry::new(), InMemoryDB::default(), NoPrecompiles::default());
        assert!(ADDRESSES.iter().all(|a| vectors().iter().any(|v| v.0 == a.0[19])), "the file has vectors for every address");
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
}
