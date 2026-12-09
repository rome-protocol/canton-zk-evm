// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The EVM factory and the executor builder of the Ostia node.
//!
//! Besides the ML-DSA precompiles, the factory owns the node's evm2 type family (`exec::OstiaTypes`), whose registry carries the frame handler of type `0x06`, and
//! from the first frame rule set's time the claim-only verifier addresses (`0x7713`, `0x7714`) are in the precompile provider, where any call to them halts.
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
    Evm, PrecompileError, Precompiles, SpecId,
};
use ostia_mldsa::{Error, Settings, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};
use reth_chainspec::ChainSpec;
use reth_ethereum_primitives::EthPrimitives;
use reth_evm::precompile_cache::{CachedPrecompileProvider, PrecompileCacheMap, PrecompileCachePolicy};
use reth_evm_ethereum::{EthEvmConfig, EvmFactory};
use reth_node_api::{FullNodeTypes, NodeTypes};
use reth_node_builder::{components::ExecutorBuilder, BuilderContext};

use crate::exec::{self, FrameSettings, OstiaTypes};

/// The three addresses of the crate, in the order of their levels. Which of them a block has is `ostia_mldsa::serves`.
const ADDRESSES: [Address; 3] =
    [Address::with_last_byte(ADDR_MLDSA44), Address::with_last_byte(ADDR_MLDSA65), Address::with_last_byte(ADDR_MLDSA87)];

/// The addresses of the crate that a block at `time` has under `settings`.
fn served_at(settings: &Settings, time: u64) -> Vec<Address> {
    ADDRESSES.into_iter().filter(|a| ostia_mldsa::serves(a.0[19], Some(settings), time)).collect()
}

/// The claim-only verifier addresses of the frame rules.
const VERIFIERS: [Address; 2] = [Address::new(ostia_frames::MLDSA65_VERIFIER), Address::new(ostia_frames::MLDSA87_VERIFIER)];

/// The node's EVM factory: evm2's Ethereum rules on the node's type family, 0x12 and 0x13 from the settings' time and 0x14 from its own, and frame transactions
/// (type `0x06`) from the time of the first rule set of `ostiaFrames`.
#[derive(Debug, Clone)]
pub struct OstiaEvmFactory {
    settings: Option<Settings>,
    frames: Option<ostia_frames::Settings>,
    /// The result cache of the stock precompiles once the provider is swapped (reth's own cache is behind
    /// the provider that the swap replaces). The addresses of the crate never go through it.
    cache: PrecompileCacheMap<SpecId>,
}

impl OstiaEvmFactory {
    pub fn new(settings: Option<Settings>) -> Self {
        Self { settings, frames: None, cache: PrecompileCacheMap::default() }
    }

    /// The factory with the genesis' `ostiaFrames` settings.
    pub fn with_frames(mut self, frames: Option<ostia_frames::Settings>) -> Self {
        self.frames = frames;
        self
    }

    fn frame_settings(&self) -> FrameSettings {
        FrameSettings { frames: self.frames, mldsa: self.settings }
    }
}

impl EvmFactory for OstiaEvmFactory {
    type Types = OstiaTypes;
    type SpecId = SpecId;

    fn spec_id(&self, spec: SpecId) -> SpecId {
        spec
    }

    fn tx_registry(&self, _spec: SpecId) -> evm2::registry::TxRegistry<OstiaTypes, evm2::TxResult<OstiaTypes>> {
        exec::registry(self.frame_settings())
    }

    fn precompiles(&self, spec: SpecId) -> Precompiles<OstiaTypes> {
        Precompiles::<OstiaTypes>::base(spec)
    }

    fn precompile_cache_policy(&self, _spec: SpecId) -> PrecompileCachePolicy {
        PrecompileCachePolicy::All
    }

    fn configure_evm(&self, evm: &mut Evm<'_, OstiaTypes>) {
        let time = u64::try_from(evm.block().timestamp).unwrap_or(u64::MAX);
        let served = self.settings.map(|s| served_at(&s, time)).unwrap_or_default();
        let verifiers = ostia_frames::rules_at(self.frames.as_ref(), self.settings.as_ref(), time).is_some();
        if served.is_empty() && !verifiers {
            return;
        }
        let spec = evm.spec_id();
        let stock = CachedPrecompileProvider::new(
            Precompiles::<OstiaTypes>::base(spec),
            self.cache.clone(),
            spec,
            PrecompileCachePolicy::All,
            false,
        );
        // Settings the provider needs only for the addresses it serves; with none served they are never read.
        let settings = self.settings.unwrap_or(Settings { time: u64::MAX, base44: 0, base65: 0, per_word: 0, l87: None });
        evm.set_precompiles(MlDsaPrecompiles { inner: stock, settings, served, verifiers: if verifiers { VERIFIERS.to_vec() } else { Vec::new() }, pure: false });
    }
}

/// The stock precompiles, the crate's addresses that the block has on top, and from the first frame rule set the claim-only verifier addresses.
struct MlDsaPrecompiles {
    inner: CachedPrecompileProvider<OstiaTypes, SpecId>,
    settings: Settings,
    served: Vec<Address>,
    /// The claim-only verifiers: not precompiles (not warm, never answer), but any call to them halts in the callee.
    verifiers: Vec<Address>,
    /// The pure context of a contract verifier: every address counts as a precompile, so that a `STATICCALL` to an account that is not an active precompile reaches
    /// `execute`, which records it in the EVM's context and halts the call. The verifier then fails as the EIP says.
    pure: bool,
}

impl MlDsaPrecompiles {
    fn ours(&self, address: &Address) -> bool {
        self.served.contains(address)
    }

    fn verifier(&self, address: &Address) -> bool {
        self.verifiers.contains(address)
    }
}

/// The precompiles of the pure-context EVM of a contract verifier at block time `time`: the active ones, and a record of any call to another account.
pub(crate) fn pure_precompiles(spec: SpecId, settings: Option<Settings>, time: u64) -> impl PrecompileProvider<OstiaTypes> + 'static {
    let served = settings.map(|s| served_at(&s, time)).unwrap_or_default();
    let stock = CachedPrecompileProvider::new(Precompiles::<OstiaTypes>::base(spec), PrecompileCacheMap::default(), spec, PrecompileCachePolicy::All, false);
    let settings = settings.unwrap_or(Settings { time: u64::MAX, base44: 0, base65: 0, per_word: 0, l87: None });
    MlDsaPrecompiles { inner: stock, settings, served, verifiers: Vec::new(), pure: true }
}

fn id_of(address: &Address) -> PrecompileId {
    PrecompileId::custom(match address.0[19] {
        ADDR_MLDSA44 => "ostia-mldsa-44",
        ADDR_MLDSA65 => "ostia-mldsa-65",
        _ => "ostia-mldsa-87",
    })
}

impl PrecompileProvider<OstiaTypes> for MlDsaPrecompiles {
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
        self.pure || self.ours(address) || self.verifier(address) || self.inner.contains(address)
    }

    fn move_precompiles(&mut self, moves: &[(Address, Address)]) -> Result<(), MovePrecompileError> {
        self.inner.move_precompiles(moves)
    }

    fn execute(
        &mut self,
        evm: &mut Evm<'_, OstiaTypes>,
        message: &Message<OstiaTypes>,
        gas: &mut GasTracker,
    ) -> Option<Result<PrecompileOutput, PrecompileError>> {
        let address = message.call_target;
        if self.verifier(&address) {
            // Claim-only: only a proof frame reaches the verifier, and the frame loop evaluates it itself. Any other call halts in the callee.
            gas.spend_all();
            return Some(Err(PrecompileHalt::OutOfGas.into()));
        }
        if !self.ours(&address) {
            if self.pure && !self.inner.contains(&address) {
                evm.ext_mut().pure_violation = true;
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
        let frames = ostia_frames::settings_from_config(&config, settings.as_ref())
            .map_err(|err| eyre::eyre!("the genesis' ostiaFrames is not valid: {err:?}"))?;
        let mut evm_config = EthEvmConfig::new_with_evm_factory(chain_spec, OstiaEvmFactory::new(settings).with_frames(frames));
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

    fn has(evm: &Evm<'_, OstiaTypes>, last_byte: u8) -> bool {
        evm.precompiles().contains(&Address::with_last_byte(last_byte))
    }

    /// An EVM the way the factory builds one (stock precompiles, then `configure_evm`), with a block at `time`.
    fn evm_at(factory: &OstiaEvmFactory, time: u64) -> Evm<'static, OstiaTypes> {
        let mut block = BlockEnv::<OstiaTypes>::default();
        block.timestamp = U256::from(time);
        let mut evm = Evm::<OstiaTypes>::new(SPEC, block, factory.tx_registry(SPEC), InMemoryDB::default(), factory.precompiles(SPEC));
        factory.configure_evm(&mut evm);
        evm
    }

    fn message(address: Address, input: Vec<u8>, gas: u64) -> Message<OstiaTypes> {
        Message::<OstiaTypes> {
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
        let stock = Precompiles::<OstiaTypes>::base(SPEC);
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
        let mut evm = Evm::<OstiaTypes>::new(SPEC, BlockEnv::<OstiaTypes>::default(), TxRegistry::new(), InMemoryDB::default(), NoPrecompiles::default());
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

    fn evm() -> Evm<'static, OstiaTypes> {
        Evm::<OstiaTypes>::new(SPEC, BlockEnv::<OstiaTypes>::default(), TxRegistry::new(), InMemoryDB::default(), NoPrecompiles::default())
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
