// Starts the runner beside Rundler. Settings come from the environment; the sender keys come from the secret store, the same SIGNER_PRIVATE_KEYS as Rundler's.
//   RUNNER_HOST, RUNNER_PORT        where the front door listens (default 0.0.0.0 inside the container, 3000)
//   RUNDLER_RPC                     Rundler's JSON-RPC on its loopback port (default http://127.0.0.1:3001)
//   NODE_HTTP                       reth's local HTTP port (default http://127.0.0.1:8545)
//   EXPLORER_URL                    the explorer's address (needed)
//   CHAIN_ID, ENTRY_POINT           the chain and the EntryPoint Rundler serves (defaults 770101 and the v0.9.0 address)
//   SIGNER_PRIVATE_KEYS             the senders' keys, comma separated (needed; never printed)
//   RUNNER_LEDGER                   a file that keeps the operations passed on (default ./ledger.json)
//   RUNNER_POLL_MS                  how often the loop looks (default 1000)
//   RELAYER_PRIVATE_KEY             the first-use relay's own key (needed; never one of SIGNER_PRIVATE_KEYS; never printed). It holds gas only.
//   PQ_ACCOUNT_FACTORY              the one account factory the relay serves (needed)
//   RELAY_MIN_BALANCE               the relayer's balance floor, in the chain's smallest unit (default 50000000000000000)
//   RELAY_MAX_PER_HOUR, RELAY_SENDER_WINDOW_MS, RELAY_MAX_GAS   the relay's caps (defaults 30, 600000, 6000000)
//   PAYMASTER_VERIFICATION_GAS_LIMIT, PAYMASTER_POST_OP_GAS_LIMIT   the gas limits given to a paymaster of a v0.6-shaped operation (default 100000 each)
//   COOLDOWN_BASE_MS, COOLDOWN_MAX_MS, FEE_BUMP_PERCENT   the rule's settings (its defaults: 600000, 86400000, 25)
import { explorerClient, nodeClient } from '../drop/io.mjs'
import { createRunner } from './runner.mjs'
import { createRelay } from './relay.mjs'
import { makeSigner, makeRelayerSigner } from './signer.mjs'

const env = (name, dflt) => {
  const v = process.env[name] ?? dflt
  if (v === undefined || v === '') throw new Error(`${name} is needed`)
  return v
}
const num = (name) => (process.env[name] ? Number(process.env[name]) : undefined)

const keys = env('SIGNER_PRIVATE_KEYS').split(',').map((k) => k.trim()).filter(Boolean)
const signer = makeSigner(keys)
const relayer = makeRelayerSigner(env('RELAYER_PRIVATE_KEY'))
if (signer.addresses.includes(relayer.address)) throw new Error('RELAYER_PRIVATE_KEY is one of the sender keys: the relayer needs a key of its own')
const node = nodeClient(env('NODE_HTTP', 'http://127.0.0.1:8545'))
const chainId = Number(env('CHAIN_ID', '770101'))
const entryPoint = env('ENTRY_POINT', '0x433709009B8330FDa32311DF1C2AFA402eD8D009')
const relay = createRelay({
  node, relayer, chainId, entryPoint, factory: env('PQ_ACCOUNT_FACTORY'),
  log: (m) => console.log(`${new Date().toISOString()} ${m}`),
  minBalance: BigInt(env('RELAY_MIN_BALANCE', '50000000000000000')),
  maxPerHour: Number(env('RELAY_MAX_PER_HOUR', '30')),
  perSenderMs: Number(env('RELAY_SENDER_WINDOW_MS', '600000')),
  maxGas: BigInt(env('RELAY_MAX_GAS', '6000000')),
})
const runner = createRunner({
  rundlerUrl: env('RUNDLER_RPC', 'http://127.0.0.1:3001'),
  explorer: explorerClient(env('EXPLORER_URL')),
  node,
  sign: signer.sign,
  chainId,
  entryPoint,
  relay,
  paymasterGas: { verification: BigInt(env('PAYMASTER_VERIFICATION_GAS_LIMIT', '100000')), postOp: BigInt(env('PAYMASTER_POST_OP_GAS_LIMIT', '100000')) },
  ledgerFile: env('RUNNER_LEDGER', './ledger.json'),
  log: (m) => console.log(`${new Date().toISOString()} ${m}`),
  ...Object.fromEntries(
    Object.entries({ cooldownBaseMs: num('COOLDOWN_BASE_MS'), cooldownMaxMs: num('COOLDOWN_MAX_MS'), feeBumpPercent: num('FEE_BUMP_PERCENT') }).filter(([, v]) => v !== undefined),
  ),
})

const server = await runner.listen(Number(env('RUNNER_PORT', '3000')), env('RUNNER_HOST', '0.0.0.0'))
console.log(`runner: front door on ${server.address().address}:${server.address().port}, ${signer.addresses.length} sender keys, relayer ${relayer.address}`)
const every = Number(env('RUNNER_POLL_MS', '1000'))
for (;;) {
  await runner.tick()
  await new Promise((r) => setTimeout(r, every))
}
