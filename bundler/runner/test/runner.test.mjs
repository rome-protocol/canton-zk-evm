// Tests the runner (bundler/runner/runner.mjs) the way it is used: the proxy in front of Rundler on a real loopback port, a stand-in Rundler behind it
// (its pool, its status call, its debug calls), a stand-in reth with a pool that takes a replacement only at a fee at least 10% higher, a stand-in block
// builder that leaves a transaction out, and a stand-in explorer that reports it. No key and no network beyond the loopback.
// Run with: cd bundler/runner && npm ci --ignore-scripts && node --test test/runner.test.mjs
import test from 'node:test'
import assert from 'node:assert/strict'
import http from 'node:http'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { createRunner } from '../runner.mjs'

const CHAIN_ID = 770101
const ENTRY_POINT = '0x433709009B8330FDa32311DF1C2AFA402eD8D009'
const BUILDER1 = '0x' + 'b1'.repeat(20)
const BUILDER2 = '0x' + 'b2'.repeat(20)
const acct = (n) => '0x' + n.toString(16).padStart(2, '0').repeat(20)
const h = (n) => '0x' + n.toString(16).padStart(64, '0')
const GWEI = 10n ** 9n

/** A reth stand-in: a pool, a nonce per sender, and the builder's choice of what a block takes. */
function fakeNode() {
  const pool = new Map()
  const nonces = new Map([[BUILDER1, 7], [BUILDER2, 3]])
  const sent = []
  let seq = 5000
  const node = {
    pool, nonces, sent,
    add(tx) { const hash = h(seq++); pool.set(hash, { ...tx, hash }); return hash },
    async getTransaction(hash) { return pool.get(hash) ?? null },
    async sendRaw(raw) {
      const tx = JSON.parse(raw, (k, v) => (typeof v === 'string' && /^\d+n$/.test(v) ? BigInt(v.slice(0, -1)) : v))
      sent.push(tx)
      for (const [hash, old] of pool) {
        if (old.from === tx.from && old.nonce === tx.nonce) {
          if (tx.maxFeePerGas * 100n < old.maxFeePerGas * 110n || tx.maxPriorityFeePerGas * 100n < old.maxPriorityFeePerGas * 110n) throw new Error('replacement transaction underpriced')
          pool.delete(hash)
          node.replaced.set(hash, old)
        }
      }
      return node.add(tx)
    },
    /** A block: takes every pool transaction except the ones left out, in nonce order per sender. */
    mine(leftOut = new Set()) {
      for (const [hash, tx] of pool) {
        if (leftOut.has(hash)) continue
        nonces.set(tx.from, Math.max(nonces.get(tx.from), tx.nonce + 1))
        pool.delete(hash)
        node.mined.add(hash)
      }
    },
    mined: new Set(),
    replaced: new Map(),
  }
  return node
}

/** The explorer: a transaction in reth's pool is `pending`, with the reason the block builder gave when it left it out. */
function fakeExplorer(node, leftOut) {
  return {
    async tx(hash) {
      if (node.mined.has(hash)) return { hash, state: 'final', reason: null, lifecycle: { state: 'final', leftOutReason: null } }
      const gone = node.replaced.get(hash)
      if (gone) return { hash, from: gone.from, nonce: gone.nonce, state: 'replaced', reason: null, lifecycle: { state: 'replaced', leftOutReason: null } }
      const tx = node.pool.get(hash)
      if (!tx) return null
      const why = leftOut.get(hash) ?? null
      return { hash, from: tx.from, nonce: tx.nonce, state: 'pending', reason: null, lifecycle: { state: 'pending', leftOutReason: why } }
    },
  }
}

/** A Rundler stand-in on a loopback port: eth_sendUserOperation, rundler_getUserOperationStatus, debug_bundler_clearMempool. */
async function fakeRundler(node) {
  const ops = new Map() // hash -> { op, status, pendingBundle }
  const calls = []
  const failures = { clear: false, send: 0 }
  let seq = 1
  const server = http.createServer((req, res) => {
    let body = ''
    req.on('data', (c) => (body += c))
    req.on('end', () => {
      const { id, method, params } = JSON.parse(body)
      calls.push({ method, params })
      const ok = (result) => res.end(JSON.stringify({ jsonrpc: '2.0', id, result }))
      const err = (code, message) => res.end(JSON.stringify({ jsonrpc: '2.0', id, error: { code, message } }))
      if (method === 'eth_sendUserOperation') {
        if (failures.send > 0) { failures.send -= 1; return err(-32500, 'simulation failed') }
        const hash = h(100 + seq++)
        ops.set(hash, { op: params[0], status: 'pending', pendingBundle: null })
        return ok(hash)
      }
      if (method === 'rundler_getUserOperationStatus') {
        const e = ops.get(params[0])
        if (!e) return ok({ status: 'unknown' })
        return ok({ status: e.status, userOperation: e.op, pendingBundle: e.pendingBundle })
      }
      if (method === 'debug_bundler_clearMempool') {
        if (failures.clear) return err(-32000, 'clear failed')
        for (const [hash, e] of ops) if (e.status === 'pending' || e.status === 'pendingBundle') ops.delete(hash)
        return ok('ok')
      }
      if (method === 'eth_chainId') return ok('0xbbfb5')
      return err(-32601, 'method not found')
    })
  })
  await new Promise((r) => server.listen(0, '127.0.0.1', r))
  return {
    ops, calls, failures,
    url: `http://127.0.0.1:${server.address().port}`,
    close: () => new Promise((r) => server.close(r)),
    /** The builder picks an operation: a bundle transaction in reth from its sender, the operation now in a pending bundle. */
    bundle(hash, builder) {
      const nonce = node.nonces.get(builder) + [...node.pool.values()].filter((t) => t.from === builder).length
      const txHash = node.add({ from: builder, nonce, to: ENTRY_POINT, value: 0n, maxFeePerGas: 4n * GWEI, maxPriorityFeePerGas: 1n * GWEI })
      const e = ops.get(hash)
      e.status = 'pendingBundle'
      e.pendingBundle = { txHash, sentAtBlock: '0x10', bundlerAddress: builder }
      return { txHash, nonce }
    },
    /** A mined transaction takes its operations with it. */
    minedBundles() { for (const e of ops.values()) if (e.pendingBundle && node.mined.has(e.pendingBundle.txHash)) e.status = 'mined' },
  }
}

// The signer stand-in: the self-transfer is from the address it is to; it keeps BigInts readable. No key.
const signSelf = async (tx) => JSON.stringify({ ...tx, from: tx.to }, (k, v) => (typeof v === 'bigint' ? v + 'n' : v))
const userOp = (sender, nonce) => ({ sender, nonce: '0x' + nonce.toString(16), callData: '0x', signature: '0x' + 'ab'.repeat(8) })

async function rpc(url, method, params) {
  const r = await fetch(url, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }) })
  return r.json()
}

async function setup(opts = {}) {
  const node = fakeNode()
  const leftOut = new Map()
  const rundler = await fakeRundler(node)
  const clock = { t: 1_000_000 }
  const logs = []
  const runner = createRunner({
    rundlerUrl: rundler.url, explorer: fakeExplorer(node, leftOut), node, sign: signSelf, chainId: CHAIN_ID, entryPoint: ENTRY_POINT,
    now: () => clock.t, log: (m) => logs.push(m), ...opts,
  })
  const server = await runner.listen(0, '127.0.0.1')
  const url = `http://127.0.0.1:${server.address().port}`
  const stop = async () => { await new Promise((r) => server.close(r)); await rundler.close() }
  return { node, leftOut, rundler, clock, runner, url, stop, logs }
}

test('the front door passes the eth and rundler calls to Rundler and refuses debug and admin', async () => {
  const s = await setup()
  try {
    assert.equal((await rpc(s.url, 'eth_chainId', [])).result, '0xbbfb5')
    const sent = await rpc(s.url, 'eth_sendUserOperation', [userOp(acct(1), 0), ENTRY_POINT])
    assert.match(sent.result, /^0x[0-9a-f]{64}$/)
    for (const m of ['debug_bundler_clearMempool', 'debug_bundler_dumpMempool', 'admin_clearState']) {
      const r = await rpc(s.url, m, [])
      assert.equal(r.error.code, -32601, m)
    }
    assert.ok(!s.rundler.calls.some((c) => c.method.startsWith('debug_') || c.method.startsWith('admin_')), 'a debug or admin call reached Rundler from outside')
    // A batch is answered one by one.
    const r = await fetch(s.url, { method: 'POST', body: JSON.stringify([{ jsonrpc: '2.0', id: 1, method: 'eth_chainId' }, { jsonrpc: '2.0', id: 2, method: 'debug_bundler_clearMempool' }]) })
    const batch = await r.json()
    assert.equal(batch[0].result, '0xbbfb5')
    assert.equal(batch[1].error.code, -32601)
  } finally { await s.stop() }
})

test('a left-out operation is dropped, its builder transaction becomes a self-transfer that frees the nonce, and its account is held back; other accounts are not', async () => {
  const s = await setup()
  try {
    const A = acct(0xa1), B = acct(0xb2), C = acct(0xc3)
    const hashA = (await rpc(s.url, 'eth_sendUserOperation', [userOp(A, 0), ENTRY_POINT])).result
    const hashB = (await rpc(s.url, 'eth_sendUserOperation', [userOp(B, 0), ENTRY_POINT])).result
    const hashC = (await rpc(s.url, 'eth_sendUserOperation', [userOp(C, 0), ENTRY_POINT])).result
    const a = s.rundler.bundle(hashA, BUILDER1) // nonce 7
    const b = s.rundler.bundle(hashB, BUILDER2) // nonce 3
    assert.equal(a.nonce, 7)
    // The block builder takes B's transaction and leaves A's out, with its reason.
    s.leftOut.set(a.txHash, 'A party of its legs has no Canton side.')
    s.node.mine(new Set([a.txHash]))
    s.rundler.minedBundles()
    assert.equal(s.node.nonces.get(BUILDER1), 7, 'the nonce of the left-out transaction is not used')
    assert.equal(s.node.nonces.get(BUILDER2), 4)

    await s.runner.tick()

    // A's operation is gone from Rundler; C's was put back; B's is mined and no longer watched.
    assert.equal(s.rundler.ops.has(hashA), false, 'the left-out operation is out of the pool')
    assert.equal(s.rundler.ops.get(hashA)?.status, undefined)
    assert.equal([...s.rundler.ops.values()].filter((e) => e.status === 'pending' && e.op.sender === C).length, 1, 'C was put back')
    // The builder's waiting transaction was replaced by a self-transfer at a higher fee, same nonce.
    assert.equal(s.node.sent.length, 1)
    const repl = s.node.sent[0]
    assert.equal(repl.from, BUILDER1)
    assert.equal(repl.to, BUILDER1)
    assert.equal(repl.nonce, 7)
    assert.equal(repl.value, 0n)
    assert.ok(repl.maxFeePerGas >= 5n * GWEI)
    assert.equal(s.node.pool.has(a.txHash), false)
    // The next block takes the self-transfer: the nonce is free again.
    s.node.mine()
    assert.equal(s.node.nonces.get(BUILDER1), 8)

    // A is held back (600 s), nobody else is, and the bundler's senders are not charged.
    assert.equal(s.runner.isCoolingDown(A), true)
    assert.equal(s.runner.isCoolingDown(B), false)
    assert.equal(s.runner.isCoolingDown(BUILDER1), false)
    const refused = await rpc(s.url, 'eth_sendUserOperation', [userOp(A, 1), ENTRY_POINT])
    assert.equal(refused.error.code, -32504)
    assert.match(refused.error.message, /held back/)
    assert.equal(refused.error.data.sender, A)
    assert.ok((await rpc(s.url, 'eth_sendUserOperation', [userOp(B, 1), ENTRY_POINT])).result)
    // Later the hold ends.
    s.clock.t += 600_001
    assert.equal(s.runner.isCoolingDown(A), false)
    assert.ok((await rpc(s.url, 'eth_sendUserOperation', [userOp(A, 1), ENTRY_POINT])).result)
  } finally { await s.stop() }
})

test('an operation that is not left out is not touched: a transaction in a block, one waiting with no reason, and one the explorer does not know', async () => {
  const s = await setup()
  try {
    const hashes = []
    for (const n of [1, 2, 3]) hashes.push((await rpc(s.url, 'eth_sendUserOperation', [userOp(acct(n), 0), ENTRY_POINT])).result)
    const t1 = s.rundler.bundle(hashes[0], BUILDER1)
    const t2 = s.rundler.bundle(hashes[1], BUILDER2)
    s.rundler.bundle(hashes[2], BUILDER1)
    s.node.mine(new Set([t2.txHash, ...[...s.node.pool.keys()].filter((k) => k !== t1.txHash)]))
    s.rundler.minedBundles()
    // t2 waits with no reason (the builder has not looked at it yet); the third is waiting and the explorer knows it with no reason either.
    await s.runner.tick()
    assert.equal(s.node.sent.length, 0)
    assert.equal(s.rundler.calls.filter((c) => c.method === 'debug_bundler_clearMempool').length, 0)
    for (const n of [1, 2, 3]) assert.equal(s.runner.isCoolingDown(acct(n)), false)
    assert.equal(s.rundler.ops.get(hashes[0]).status, 'mined')
  } finally { await s.stop() }
})

test('an operation already in a pending bundle is not put back when the pool is cleared; it stays watched', async () => {
  const s = await setup()
  try {
    const A = acct(0xa1), D = acct(0xd4)
    const hashA = (await rpc(s.url, 'eth_sendUserOperation', [userOp(A, 0), ENTRY_POINT])).result
    const hashD = (await rpc(s.url, 'eth_sendUserOperation', [userOp(D, 0), ENTRY_POINT])).result
    const a = s.rundler.bundle(hashA, BUILDER1)
    const d = s.rundler.bundle(hashD, BUILDER2)
    s.leftOut.set(a.txHash, 'over the proof budget on its own')
    await s.runner.tick()
    assert.equal(s.rundler.ops.has(hashA), false)
    assert.equal(s.rundler.ops.has(hashD), false, 'D has a bundle transaction; it is not put back, so it is not bundled twice')
    // D's transaction is left out later: the runner still watches it from what it saw, and handles it (its builder transaction, its account's hold).
    s.leftOut.set(d.txHash, 'another reason')
    await s.runner.tick()
    assert.equal(s.runner.isCoolingDown(D), true)
    assert.equal(s.node.sent.length, 2)
    assert.equal(s.node.sent[1].from, BUILDER2)
    assert.equal(s.node.sent[1].nonce, 3)
    assert.equal(s.rundler.calls.filter((c) => c.method === 'debug_bundler_clearMempool').length, 1, 'D is already out of the pool: no second clear')
  } finally { await s.stop() }
})

test('if clearing the pool fails nothing is charged and nothing is lost; the next tick does it', async () => {
  const s = await setup()
  try {
    const A = acct(0xa1), C = acct(0xc3)
    const hashA = (await rpc(s.url, 'eth_sendUserOperation', [userOp(A, 0), ENTRY_POINT])).result
    await rpc(s.url, 'eth_sendUserOperation', [userOp(C, 0), ENTRY_POINT])
    const a = s.rundler.bundle(hashA, BUILDER1)
    s.leftOut.set(a.txHash, 'a reason')
    s.rundler.failures.clear = true
    await s.runner.tick()
    assert.equal(s.runner.isCoolingDown(A), false, 'a failure before the pool changed charges nobody')
    assert.equal(s.rundler.ops.has(hashA), true)
    assert.ok(s.logs.some((m) => /failed/.test(m)))
    // The transaction was replaced already; the retry finds it gone and goes on to the pool.
    s.rundler.failures.clear = false
    await s.runner.tick()
    assert.equal(s.rundler.ops.has(hashA), false)
    assert.equal(s.runner.isCoolingDown(A), true)
    assert.equal(s.node.sent.length, 1, 'one replacement, not two')
  } finally { await s.stop() }
})

test('an operation Rundler refuses when it is put back is tried again on the next tick', async () => {
  const s = await setup()
  try {
    const A = acct(0xa1), C = acct(0xc3)
    const hashA = (await rpc(s.url, 'eth_sendUserOperation', [userOp(A, 0), ENTRY_POINT])).result
    await rpc(s.url, 'eth_sendUserOperation', [userOp(C, 0), ENTRY_POINT])
    const a = s.rundler.bundle(hashA, BUILDER1)
    s.leftOut.set(a.txHash, 'a reason')
    s.rundler.failures.send = 1 // C's put-back is refused once
    await s.runner.tick()
    assert.equal([...s.rundler.ops.values()].filter((e) => e.op.sender === C).length, 0)
    await s.runner.tick()
    assert.equal([...s.rundler.ops.values()].filter((e) => e.op.sender === C).length, 1, 'put back on the next tick')
  } finally { await s.stop() }
})

test('the runner remembers its operations across a restart', async () => {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'runner-')), 'ledger.json')
  const s = await setup({ ledgerFile: file })
  try {
    const A = acct(0xa1)
    const hashA = (await rpc(s.url, 'eth_sendUserOperation', [userOp(A, 0), ENTRY_POINT])).result
    const a = s.rundler.bundle(hashA, BUILDER1)
    s.leftOut.set(a.txHash, 'a reason')
    // A new runner over the same file (the old one is gone) finds the operation and handles it.
    const again = createRunner({
      rundlerUrl: s.rundler.url, explorer: fakeExplorer(s.node, s.leftOut), node: s.node, sign: signSelf, chainId: CHAIN_ID, entryPoint: ENTRY_POINT,
      now: () => s.clock.t, ledgerFile: file,
    })
    await again.tick()
    assert.equal(s.rundler.ops.has(hashA), false)
    assert.equal(again.isCoolingDown(A), true)
  } finally { await s.stop() }
})
