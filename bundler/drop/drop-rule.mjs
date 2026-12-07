// The drop rule: what happens to an operation the builder left out of its bundle.
//   1. Read the builder's transaction from the explorer (GET /api/tx/:hash): its state, and the reason the block builder gave for leaving the operation out
//      (lifecycle.leftOutReason; the top-level reason only when that is missing).
//   2. If that transaction is still waiting in reth's pool, replace it with a transaction from the builder to itself (value 0) at the same nonce
//      and a higher fee, so the nonce is free again.
//   3. Drop the operation from the bundler's pool.
//   4. Give the account that sent the operation a cool-down, which doubles each time (up to a cap). Nobody else is held back: not the bundler's senders.
// All input and output goes through the ports given to makeDropRule, so the rule itself holds no key and no address of any service.
//   explorer.tx(hash)         the explorer's answer for a transaction, or null when it does not know it
//   node.getTransaction(hash) { from, nonce, maxFeePerGas?, maxPriorityFeePerGas?, gasPrice? } of a transaction reth holds, or null
//   node.sendRaw(raw)         sends a signed transaction to reth, returns its hash
//   sign(tx)                  signs { type, chainId, nonce, to, value, gas, maxFeePerGas, maxPriorityFeePerGas, data } with the builder's key, returns the raw transaction
//   pool.drop(op)             removes the operation from the bundler's pool
const HASH = /^0x[0-9a-f]{64}$/
const ADDRESS = /^0x[0-9a-f]{40}$/

export const DEFAULTS = {
  // The same hold as the block builder gives a party (600 s, twice as long each time, up to a day).
  cooldownBaseMs: 600_000,
  cooldownMaxMs: 86_400_000,
  // reth takes a replacement only when both fees are at least 10% higher; 25% leaves room.
  feeBumpPercent: 25,
}

const reasonOf = (t) => t.lifecycle?.leftOutReason ?? t.reason ?? null

const bump = (x, percent) => (x * BigInt(100 + percent) + 99n) / 100n

export function makeDropRule({ explorer, node, sign, pool, chainId, now = Date.now, ...settings }) {
  const { cooldownBaseMs, cooldownMaxMs, feeBumpPercent } = { ...DEFAULTS, ...settings }
  if (!Number.isInteger(chainId) || chainId <= 0) throw new Error('chainId is needed')
  if (!Number.isInteger(feeBumpPercent) || feeBumpPercent < 10) throw new Error('feeBumpPercent must be at least 10 (reth refuses a smaller replacement)')
  const accounts = new Map() // account that sent an operation -> { count, until }
  const handled = new Map() // operation hash + transaction hash -> the result given for it

  /** The builder's waiting transaction is replaced by a self-transfer at a higher fee. Returns the new hash, or null when reth no longer holds the transaction. */
  async function replaceWaiting(txHash, builder, nonce) {
    const w = await node.getTransaction(txHash)
    if (!w) return null
    if (String(w.from).toLowerCase() !== builder || Number(w.nonce) !== nonce) throw new Error('reth holds another transaction under that hash')
    const maxFee = w.maxFeePerGas ?? w.gasPrice
    if (maxFee === undefined || maxFee === null) throw new Error('the waiting transaction has no fee')
    const maxFeePerGas = bump(BigInt(maxFee), feeBumpPercent)
    const maxPriorityFeePerGas = bump(BigInt(w.maxPriorityFeePerGas ?? maxFee), feeBumpPercent)
    const raw = await sign({ type: 2, chainId, nonce, to: builder, value: 0n, gas: 21000n, maxFeePerGas, maxPriorityFeePerGas, data: '0x' })
    return node.sendRaw(raw)
  }

  function chargeAccount(account) {
    const b = accounts.get(account) ?? { count: 0, until: 0 }
    b.count += 1
    const cooldownMs = Math.min(cooldownBaseMs * 2 ** (b.count - 1), cooldownMaxMs)
    b.until = now() + cooldownMs
    accounts.set(account, b)
    return { cooldownMs, cooldownUntil: b.until }
  }

  return {
    /**
     * op: { hash, sender }, the operation that was left out and the account that sent it.
     * builder: the builder's address. txHash: the builder's transaction whose bundle did not hold the operation.
     */
    async handle({ op, builder, txHash }) {
      builder = String(builder).toLowerCase()
      if (!HASH.test(op?.hash) || !ADDRESS.test(String(op?.sender).toLowerCase())) throw new Error('op needs a hash and a sender')
      if (!ADDRESS.test(builder) || !HASH.test(txHash)) throw new Error('builder needs an address and txHash a hash')
      const sender = String(op.sender).toLowerCase()
      // The same operation left out of the same transaction is charged once; sent again and left out of a new transaction, it is handled again.
      const key = `${op.hash}:${txHash}`
      if (handled.has(key)) {
        const done = handled.get(key)
        // A waiting transaction that reth did not hold at that pass (it may be in a head block the builder moves back) is replaced when reth holds it again; charged once.
        if (done.state === 'pending' && done.replacedWith === null) {
          const again = await replaceWaiting(txHash, builder, done.nonce)
          if (again) handled.set(key, { ...done, replacedWith: again })
        }
        return handled.get(key)
      }

      const t = await explorer.tx(txHash)
      // Nothing is done on what could not be read.
      if (!t) return { outcome: 'unread' }
      if (String(t.from).toLowerCase() !== builder) return { outcome: 'not-the-builders', state: t.state, reason: reasonOf(t) }

      // The replacement goes first: it is the only step that may fail after the reads, and a retry then starts again with the same state.
      const replacedWith = t.state === 'pending' ? await replaceWaiting(txHash, builder, t.nonce) : null
      await pool.drop(op)
      const result = { outcome: 'dropped', state: t.state, reason: reasonOf(t), replacedWith, nonce: t.nonce, ...chargeAccount(sender) }
      handled.set(key, result)
      return result
    },
    /** True while the cool-down of an account runs: the bundler takes no new operation from it. */
    isCoolingDown(account) {
      const b = accounts.get(String(account).toLowerCase())
      return !!b && now() < b.until
    },
  }
}
