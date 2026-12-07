// The first-use relay. An operation that deploys its account (init code) cannot pass Rundler's ERC-7562 simulation, so the front door does not hand it to
// Rundler. It sends it itself: EntryPoint.handleOps([op], relayer) from the relayer's own key, after an eth_call of exactly that call passes. The account's
// address is the same, and the user signs no transaction; the EntryPoint pays the relayer from the account's prefund. The spend is bounded: one relayed
// operation per account per window, a cap per hour, a balance floor. Ports: the node, the clock, the relayer's signer. Nothing here holds a key.
import { RpcError, INVALID_PARAMS, pack, encodeHandleOps, encodeGetUserOpHash, revertReason } from './userop.mjs'

const REJECTED = -32500 // ERC-4337: rejected by the EntryPoint's simulation
const THROTTLED = -32504 // ERC-4337: throttled
const UNAVAILABLE = -32000

/**
 * node: { getCode, getBalance, getTransactionCount, ethCall, estimateGas, fees, sendRaw } (drop/io.mjs nodeClient); relayer: { address, sign }
 * (runner/signer.mjs makeRelayerSigner); entryPoint and factory: the only ones served.
 */
export function createRelay({
  node, relayer, chainId, entryPoint, factory, now = Date.now, log = () => {},
  perSenderMs = 10 * 60_000, maxPerHour = 30, minBalance = 5n * 10n ** 16n, maxGas = 6_000_000n,
}) {
  if (!node || !relayer || !chainId || !entryPoint || !factory) throw new Error('relay: node, relayer, chainId, entryPoint and factory are needed')
  const ep = entryPoint.toLowerCase()
  const fac = factory.toLowerCase()
  const lastBySender = new Map() // sender -> time of its last relayed operation
  const sent = [] // times of the relayed operations in the last hour
  let chain = Promise.resolve() // one at a time: the relayer's nonce and the caps are read and written in order

  async function relayOne(op, entryPointParam) {
    if (String(entryPointParam).toLowerCase() !== ep) throw new RpcError(INVALID_PARAMS, 'this entry point is not served')
    if (String(op.factory).toLowerCase() !== fac) throw new RpcError(REJECTED, 'the factory is not the account factory this bundler serves')
    const packed = pack(op)
    const t = now()
    for (const [k, v] of lastBySender) if (t - v >= perSenderMs) lastBySender.delete(k)
    const last = lastBySender.get(packed.sender)
    if (last !== undefined && t - last < perSenderMs) throw new RpcError(THROTTLED, 'one first-use operation per account in the window', { sender: packed.sender })
    while (sent.length && t - sent[0] >= 3_600_000) sent.shift()
    if (sent.length >= maxPerHour) throw new RpcError(THROTTLED, 'first-use operations are at their cap for this hour')

    const balance = await node.getBalance(relayer.address)
    if (balance < minBalance) throw new RpcError(UNAVAILABLE, 'the relayer is below its balance floor')
    const fees = await node.fees()
    if (BigInt(op.maxFeePerGas) < fees.gasPrice) throw new RpcError(INVALID_PARAMS, 'maxFeePerGas is below the current gas price')

    const data = encodeHandleOps(packed, relayer.address)
    const call = { from: relayer.address, to: entryPoint, data }
    try {
      await node.ethCall(call)
    } catch (e) {
      const reason = revertReason(e.data)
      throw new RpcError(REJECTED, `handleOps reverted${reason ? `: ${reason}` : ''}`, e.data ?? null)
    }
    const gas = ((await node.estimateGas(call)) * 12n + 9n) / 10n
    if (gas > maxGas) throw new RpcError(REJECTED, 'the operation needs more gas than a relayed operation may use')
    if (balance < gas * fees.maxFeePerGas) throw new RpcError(UNAVAILABLE, 'the relayer cannot pay for this call')
    const userOpHash = await node.ethCall({ to: entryPoint, data: encodeGetUserOpHash(packed) })

    const nonce = await node.getTransactionCount(relayer.address)
    const raw = await relayer.sign({
      type: 2, chainId, from: relayer.address, nonce, to: entryPoint, value: 0n, gas,
      maxFeePerGas: fees.maxFeePerGas, maxPriorityFeePerGas: fees.maxPriorityFeePerGas, data,
    })
    const txHash = await node.sendRaw(raw)
    lastBySender.set(packed.sender, t)
    sent.push(t)
    log(`relayed the first operation of ${packed.sender}: ${txHash}`)
    return userOpHash
  }

  return {
    /** Sends the operation (v0.7+ fields, init code set, its account without code) and returns its userOpHash. Throws RpcError. */
    send(op, entryPointParam) {
      const run = chain.then(() => relayOne(op, entryPointParam))
      chain = run.catch(() => {})
      return run
    },
  }
}
