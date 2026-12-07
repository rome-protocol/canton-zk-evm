// The first-use relay. An operation that deploys its account (init code) cannot pass Rundler's ERC-7562 simulation, so the front door does not hand it to
// Rundler. It sends it itself: EntryPoint.handleOps([op], relayer) from the relayer's own key, after an eth_call of exactly that call passes. The account's
// address is the same, and the user signs no transaction; the EntryPoint pays the relayer from the account's prefund. The spend is bounded: one relayed
// operation per account per window, a cap per hour, a balance floor. Ports: the node, the clock, the relayer's signer. Nothing here holds a key.
// The relayer is one sender with one nonce sequence, and its transactions go straight to reth, where the public RPC's leg check never sees them. A relayed
// transaction the block builder leaves out would hold every later one behind it, so no new operation is relayed while the relayer has a transaction not yet
// in a block, and the runner's loop calls `watch`: a transaction left out goes to the drop rule (replaced by a self-transfer at the same nonce and a higher
// fee, and the account held back).
import fs from 'node:fs'
import { RpcError, INVALID_PARAMS, pack, encodeHandleOps, encodeGetUserOpHash, revertReason } from './userop.mjs'

const REJECTED = -32500 // ERC-4337: rejected by the EntryPoint's simulation
const THROTTLED = -32504 // ERC-4337: throttled
const UNAVAILABLE = -32000

/**
 * node: { getCode, getBalance, getTransactionCount, getMinedTransactionCount, getTransaction, ethCall, estimateGas, fees, sendRaw } (drop/io.mjs nodeClient); relayer: { address, sign }
 * (runner/signer.mjs makeRelayerSigner); entryPoint and factory: the only ones served.
 */
export function createRelay({
  node, relayer, chainId, entryPoint, factory, now = Date.now, log = () => {},
  perSenderMs = 10 * 60_000, maxPerHour = 30, minBalance = 5n * 10n ** 16n, maxGas = 6_000_000n, stateFile,
}) {
  if (!node || !relayer || !chainId || !entryPoint || !factory) throw new Error('relay: node, relayer, chainId, entryPoint and factory are needed')
  const ep = entryPoint.toLowerCase()
  const fac = factory.toLowerCase()
  const lastBySender = new Map() // sender -> time of its last relayed operation
  const sent = [] // times of the relayed operations in the last hour
  let chain = Promise.resolve() // one at a time: the relayer's nonce and the caps are read and written in order
  // The relayer's last transaction while it is not in a block: { txHash, nonce, sender, userOpHash, retry?, handled? }. Kept in `stateFile`, so a restart watches it.
  let inflight = null
  if (stateFile && fs.existsSync(stateFile)) inflight = JSON.parse(fs.readFileSync(stateFile, 'utf8'))
  function save() {
    if (!stateFile) return
    const tmp = `${stateFile}.tmp`
    fs.writeFileSync(tmp, JSON.stringify(inflight))
    fs.renameSync(tmp, stateFile)
  }

  /**
   * True when the relayer has no transaction waiting. A transaction that is in a block, or is gone from reth's pool (so its nonce is free), is let go;
   * one whose call to the rule failed (`retry`) is kept, as its first step may have replaced the transaction already.
   */
  async function settle() {
    const mined = await node.getMinedTransactionCount(relayer.address)
    if (inflight && !inflight.retry && (mined > inflight.nonce || !(await node.getTransaction(inflight.txHash)))) {
      inflight = null
      save()
    }
    return inflight === null && (await node.getTransactionCount(relayer.address)) <= mined
  }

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
    if (!(await settle())) throw new RpcError(THROTTLED, 'a relayed transaction is not yet in a block: no new first-use operation is sent until it is')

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
    inflight = { txHash, nonce, sender: packed.sender, userOpHash }
    save()
    lastBySender.set(packed.sender, t)
    sent.push(t)
    log(`relayed the first operation of ${packed.sender}: ${txHash}`)
    return userOpHash
  }

  /** A relayed transaction the block builder left out goes to the rule; the replacement (a self-transfer) is then watched until it is in a block. */
  async function watchOne({ explorer, rule }) {
    await settle()
    if (!inflight || inflight.handled) return
    if (!inflight.retry) {
      const t = await explorer.tx(inflight.txHash)
      if (!t || t.state !== 'pending' || !(t.lifecycle?.leftOutReason ?? t.reason)) return // not known, not waiting, or no reason given: not left out
      inflight.retry = true
      save()
    }
    const result = await rule.handle({ op: { hash: inflight.userOpHash, sender: inflight.sender }, builder: relayer.address, txHash: inflight.txHash })
    log(`relayed transaction ${inflight.txHash} of ${inflight.sender}: ${result.outcome}${result.reason ? ` (${result.reason})` : ''}`)
    delete inflight.retry
    if (result.outcome === 'dropped') inflight = result.replacedWith ? { ...inflight, txHash: result.replacedWith, handled: true } : null
    save()
  }

  return {
    /** Looks at the relayer's last transaction (the runner's loop calls it every pass). `explorer` and `rule` are the runner's. */
    watch(ports) {
      const run = chain.then(() => watchOne(ports))
      chain = run.catch(() => {})
      return run
    },
    /** Sends the operation (v0.7+ fields, init code set, its account without code) and returns its userOpHash. Throws RpcError. */
    send(op, entryPointParam) {
      const run = chain.then(() => relayOne(op, entryPointParam))
      chain = run.catch(() => {})
      return run
    },
  }
}
