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
    EvmTypes,
    evm::{
        precompile::{PrecompileOutput, PrecompileProvider},
        PrewarmSet,
    },
    interpreter::{GasTracker, Message},
    precompiles::{MovePrecompileError, PrecompileHalt, PrecompileId},
    BaseEvmTypes, Evm, PrecompileError, Precompiles, SpecId,
};
use ostia_frames::MlDsaSchedule;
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
pub(crate) fn served_at(settings: &Settings, time: u64) -> Vec<Address> {
    ADDRESSES.into_iter().filter(|a| ostia_mldsa::serves(a.0[19], Some(settings), time)).collect()
}

/// reth's own factory, plus 0x12 and 0x13 from the settings' time and 0x14 from its own.
#[derive(Debug, Clone)]
pub struct OstiaEvmFactory {
    inner: RethEvmFactory,
    settings: Option<MlDsaSchedule>,
    /// The result cache of the stock precompiles once the provider is swapped (reth's own cache is behind
    /// the provider that the swap replaces). The addresses of the crate never go through it.
    cache: PrecompileCacheMap<SpecId>,
}

impl OstiaEvmFactory {
    pub fn new(settings: Option<Settings>) -> Self {
        Self::from_schedule(settings.map(MlDsaSchedule::single))
    }

    /// With the genesis' price schedule: each block is priced by the entry of its time.
    pub fn from_schedule(settings: Option<MlDsaSchedule>) -> Self {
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
        let Some(schedule) = self.settings else { return };
        let time = u64::try_from(evm.block().timestamp).unwrap_or(u64::MAX);
        let settings = schedule.at(time);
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
        evm.set_precompiles(MlDsaPrecompiles { inner: stock, settings, served, verifiers: Vec::new(), pure: false });
    }
}

/// The record a pure-context EVM keeps when its verifier calls an account that is not an active precompile (`()` for an EVM that has no pure context).
pub trait PureViolation {
    fn record_violation(&mut self);
}

impl PureViolation for () {
    fn record_violation(&mut self) {}
}

/// The address the verifier's code runs at in the pure context: no instruction can read it (`ADDRESS` halts), it holds no code in that EVM's state, and it is the one
/// address of that EVM that is not a precompile, so the verifier's own call reaches its code while any other call is recorded.
pub(crate) const PURE_CONTEXT_ADDRESS: Address = Address::new([0xfe; 20]);

/// The claim-only verifier addresses of the frame rules.
pub(crate) const VERIFIERS: [Address; 2] = [Address::new(ostia_frames::MLDSA65_VERIFIER), Address::new(ostia_frames::MLDSA87_VERIFIER)];

/// The stock precompiles, the crate's addresses that the block has on top, and, for the frame rules, the claim-only verifier addresses.
pub(crate) struct MlDsaPrecompiles<T: EvmTypes = BaseEvmTypes> {
    pub(crate) inner: CachedPrecompileProvider<T, SpecId>,
    pub(crate) settings: Settings,
    pub(crate) served: Vec<Address>,
    /// The claim-only verifiers: not precompiles (not warm, never answer), but any call to them halts in the callee.
    pub(crate) verifiers: Vec<Address>,
    /// The pure context of a contract verifier: every address but `PURE_CONTEXT_ADDRESS` counts as a precompile, so that a `STATICCALL` to an account that is not an
    /// active precompile reaches `execute`, which records it in the EVM's context and halts the call. The verifier then fails as the EIP says.
    pub(crate) pure: bool,
}

impl<T: EvmTypes> MlDsaPrecompiles<T> {
    fn ours(&self, address: &Address) -> bool {
        self.served.contains(address)
    }

    fn verifier(&self, address: &Address) -> bool {
        self.verifiers.contains(address)
    }
}

fn id_of(address: &Address) -> PrecompileId {
    PrecompileId::custom(match address.0[19] {
        ADDR_MLDSA44 => "ostia-mldsa-44",
        ADDR_MLDSA65 => "ostia-mldsa-65",
        _ => "ostia-mldsa-87",
    })
}

impl<T: EvmTypes<EvmExt: PureViolation>> PrecompileProvider<T> for MlDsaPrecompiles<T> {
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
        (self.pure && *address != PURE_CONTEXT_ADDRESS) || self.ours(address) || self.verifier(address) || self.inner.contains(address)
    }

    fn move_precompiles(&mut self, moves: &[(Address, Address)]) -> Result<(), MovePrecompileError> {
        self.inner.move_precompiles(moves)
    }

    fn execute(
        &mut self,
        evm: &mut Evm<'_, T>,
        message: &Message<T>,
        gas: &mut GasTracker,
    ) -> Option<Result<PrecompileOutput, PrecompileError>> {
        let address = message.call_target;
        if self.verifier(&address) {
            // Claim-only: only a proof frame reaches the verifier, and the frame loop evaluates it itself. Any other call halts in the callee.
            gas.spend_all();
            return Some(Err(PrecompileHalt::OutOfGas.into()));
        }
        if !self.ours(&address) {
            if self.pure && address != PURE_CONTEXT_ADDRESS && !self.inner.contains(&address) {
                evm.ext_mut().record_violation();
                gas.spend_all();
                return Some(Err(PrecompileHalt::OutOfGas.into()));
            }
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
            // Only served addresses reach here, and a served address has its settings, so this cannot happen; the guest's adapter answers it the same way.
            Err(Error::UnknownAddress) => Err(PrecompileError::Fatal("ml-dsa: unknown address".into())),
        })
    }
}

/// Builds the node's EVM: stock reth's, with [`OstiaEvmFactory`]. The settings come from the genesis' `ostiaMlDsa`
/// (the four keys, and `time87` with `base87` or neither; anything else stops the node), and `ostiaFrames` is checked beside it.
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
        // Both fields are read, and an invalid one stops the node, whichever primitives it runs: a chain that holds an `ostiaFrames` this node cannot read is refused here,
        // not left to a block that would hold a type `0x06` transaction.
        let settings = crate::chain_spec_settings(&chain_spec)?.mldsa;
        let mut evm_config = EthEvmConfig::new_with_evm_factory(chain_spec, OstiaEvmFactory::from_schedule(settings));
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
    use ostia_frames::PriceEntry;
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

    const PRICES: &str = include_str!("../../guest/mldsa/vectors/mldsa-prices.json");

    fn vectors() -> Vec<(u8, Vec<u8>, Vec<u8>, u64)> {
        vectors_of(VECTORS)
    }

    /// The vectors of a vector file: address, input, word, gas.
    fn vectors_of(text: &str) -> Vec<(u8, Vec<u8>, Vec<u8>, u64)> {
        let doc: serde_json::Value = serde_json::from_str(text).unwrap();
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
            verifiers: Vec::new(),
            pure: false,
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

    /// The prices of a vector file's `settings`.
    fn prices_of(text: &str) -> PriceEntry {
        let doc: serde_json::Value = serde_json::from_str(text).unwrap();
        let get = |k: &str| doc["settings"][k].as_u64().unwrap();
        PriceEntry { time: 0, base44: get("base44"), base65: get("base65"), base87: get("base87"), per_word: get("perWord") }
    }

    /// The release's time in the schedule of the next tests.
    const RELEASE: u64 = 3_000;

    /// The schedule of the two vector files: the first entry is `mldsa.json`'s settings (0x12 and 0x13 from `T`, 0x14 from `T87`, both before the release), the price entry at
    /// `RELEASE` is `mldsa-prices.json`'s.
    fn file_schedule() -> MlDsaSchedule {
        let old = prices_of(VECTORS);
        let base = Settings { time: T, base44: old.base44, base65: old.base65, per_word: old.per_word, l87: Some(Level87 { time87: T87, base87: old.base87 }) };
        MlDsaSchedule::new(base, &[PriceEntry { time: RELEASE, ..prices_of(PRICES) }]).unwrap()
    }

    /// The provider the factory builds for a block at `time` (`configure_evm`'s own steps: the block's settings from the schedule, the addresses it serves).
    fn provider_at(schedule: &MlDsaSchedule, time: u64) -> MlDsaPrecompiles {
        let settings = schedule.at(time);
        MlDsaPrecompiles {
            inner: CachedPrecompileProvider::new(Precompiles::base(SPEC), PrecompileCacheMap::default(), SPEC, PrecompileCachePolicy::All, false),
            served: served_at(&settings, time),
            settings,
            verifiers: Vec::new(),
            pure: false,
        }
    }

    /// Every vector of the list: its word and its gas through the provider; exactly that gas and 7 more leave 7, and one gas less runs out of gas and spends it all.
    fn replay(provider: &mut MlDsaPrecompiles, vectors: &[(u8, Vec<u8>, Vec<u8>, u64)], what: &str) {
        assert!(vectors.len() > 60, "{what}: the file holds its vectors");
        for (i, (addr, input, want, gas)) in vectors.iter().enumerate() {
            let address = Address::with_last_byte(*addr);
            let (got, left) = call(provider, address, input.clone(), gas + 7);
            assert_eq!(got.expect("served").expect("answers").bytes(), want.as_slice(), "{what}, vector {i}");
            assert_eq!(left, 7, "{what}, vector {i}: gas");
            let (got, left) = call(provider, address, input.clone(), gas - 1);
            assert!(matches!(got.expect("served").unwrap_err(), PrecompileError::Halt(PrecompileHalt::OutOfGas)), "{what}, vector {i}");
            assert_eq!(left, 0, "{what}, vector {i}: an out-of-gas call spends all its gas");
        }
    }

    // The price change through the node's provider: the schedule's first entry is `mldsa.json`'s settings and its entry at the release is `mldsa-prices.json`'s. Every vector of
    // `mldsa.json` just before the release gives its word and its (old) gas, every vector of `mldsa-prices.json` at the release, just after it and at `u64::MAX` gives its word and
    // its (new) gas, and one gas less runs out of gas. The two files hold the same inputs and words.
    #[test]
    fn the_vector_files_replay_across_the_price_change() {
        let schedule = file_schedule();
        let (old, new) = (vectors_of(VECTORS), vectors_of(PRICES));
        assert_eq!(old.len(), new.len());
        assert!(old.iter().zip(&new).all(|(o, n)| o.0 == n.0 && o.1 == n.1 && o.2 == n.2), "the same inputs and words");
        assert!(old.iter().zip(&new).any(|(o, n)| o.3 > n.3), "the price falls");
        replay(&mut provider_at(&schedule, RELEASE - 1), &old, "mldsa.json at T - 1");
        for time in [RELEASE, RELEASE + 1, u64::MAX] {
            replay(&mut provider_at(&schedule, time), &new, &format!("mldsa-prices.json at {time}"));
        }
        // The factory serves the same addresses in the EVM it builds at those times.
        let factory = OstiaEvmFactory::from_schedule(Some(schedule));
        for time in [RELEASE - 1, RELEASE, u64::MAX] {
            assert!(ADDRESSES.iter().all(|a| evm_at(&factory, time).precompiles().contains(a)), "time {time}");
        }
    }

    // Each file's gas is the other's at the wrong time: no vector of one file is charged as the other's at its own side of the release.
    #[test]
    fn a_file_replayed_at_the_other_side_of_the_release_gives_its_other_gas() {
        let schedule = file_schedule();
        let (old, new) = (vectors_of(VECTORS), vectors_of(PRICES));
        let mut before = provider_at(&schedule, RELEASE - 1);
        let mut after = provider_at(&schedule, RELEASE);
        for (o, n) in old.iter().zip(&new) {
            let address = Address::with_last_byte(o.0);
            let (got, left) = call(&mut before, address, o.1.clone(), u64::MAX);
            assert!(got.unwrap().is_ok());
            assert_eq!(u64::MAX - left, o.3);
            let (got, left) = call(&mut after, address, o.1.clone(), u64::MAX);
            assert!(got.unwrap().is_ok());
            assert_eq!(u64::MAX - left, n.3);
        }
    }

    // B14: an address that `served` holds and the settings do not cover is not an answer and not a panic: it is the EVM's fatal error, as in the guest's adapter.
    #[test]
    fn an_address_the_settings_do_not_cover_is_fatal_not_a_panic() {
        let mut provider = MlDsaPrecompiles {
            inner: CachedPrecompileProvider::new(Precompiles::base(SPEC), PrecompileCacheMap::default(), SPEC, PrecompileCachePolicy::All, false),
            served: ADDRESSES.to_vec(),
            settings: settings_no87(),
            verifiers: Vec::new(),
            pure: false,
        };
        let (got, _) = call(&mut provider, Address::with_last_byte(0x14), vec![], u64::MAX);
        assert!(matches!(got, Some(Err(PrecompileError::Fatal(_)))), "{got:?}");
        // The covered addresses answer.
        let (got, _) = call(&mut provider, Address::with_last_byte(0x12), vec![], u64::MAX);
        assert!(matches!(got, Some(Ok(_))), "{got:?}");
        // With 0x14 covered it answers.
        let mut covered = provider_at(&MlDsaSchedule::single(settings()), T87);
        let (got, _) = call(&mut covered, Address::with_last_byte(0x14), vec![], u64::MAX);
        assert!(matches!(got, Some(Ok(_))), "{got:?}");
    }

    const EDGES: &str = include_str!("../../guest/mldsa/vectors/mldsa-edges.json");

    fn num(v: &serde_json::Value) -> u64 {
        v.as_str().unwrap().parse().unwrap()
    }

    /// The provider of the node's EVM (`configure_evm`'s), with the row's settings, at a block time when every level the settings carry is served:
    /// the way the node runs it.
    fn provider(row: &serde_json::Value) -> MlDsaPrecompiles {
        let st = &row["settings"];
        let settings = Settings {
            time: T,
            base44: num(&st["base44"]),
            base65: num(&st["base65"]),
            per_word: num(&st["perWord"]),
            // "base87": null is a setting with no ML-DSA-87
            l87: st["base87"].as_str().map(|b| Level87 { time87: T87, base87: b.parse().unwrap() }),
        };
        MlDsaPrecompiles {
            inner: CachedPrecompileProvider::new(Precompiles::base(SPEC), PrecompileCacheMap::default(), SPEC, PrecompileCachePolicy::All, false),
            served: served_at(&settings, T87),
            settings,
            verifiers: Vec::new(),
            pure: false,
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
                    // Not ours: the stock provider's call. The stock set has 0x11 (and nothing at 0x00, 0x14, 0x15 and 0xff), and the node adds nothing there,
                    // 0x14 with no ML-DSA-87 in the settings included.
                    unknown += 1;
                    assert!(!p.ours(&address), "row {i}");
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
            let mut p = provider(row);
            if !p.ours(&address) || len > 1 << 20 {
                continue;
            }
            checked += 1;
            let want = num(&row["gas"]);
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
        assert!(checked >= 70, "checked {checked}");
    }
}
