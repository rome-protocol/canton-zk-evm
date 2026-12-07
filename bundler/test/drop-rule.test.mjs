// Tests the drop rule (bundler/drop/drop-rule.mjs) against stand-ins for the explorer, reth and the bundler's pool.
// Run with: node --test drop-rule.test.mjs
import test from 'node:test'
import assert from 'node:assert/strict'
import http from 'node:http'
import { makeDropRule } from '../drop/drop-rule.mjs'
import { explorerClient, nodeClient } from '../drop/io.mjs'

const CHAIN_ID = 770101
const BUILDER = '0x' + 'b1'.repeat(20)
const BUILDER2 = '0x' + 'b2'.repeat(20)
const ACCOUNT = '0x' + 'a1'.repeat(20)
const h = (n) => '0x' + n.toString(16).padStart(64, '0')
const GWEI = 10n ** 9n

// A reth with a pool that takes a replacement of the same sender and nonce only at a fee at least 10% higher, as reth does.
function fakeNode() {
  const pool = new Map() // hash -> tx
  const nonces = new Map() // address -> next nonce
  const sent = []
  let seq = 1000
  return {
    pool, nonces, sent,
    add(tx) { const hash = h(seq++); pool.set(hash, tx); return hash },
    async getTransaction(hash) { return pool.get(hash) ?? null },
    async sendRaw(raw) {
      const tx = JSON.parse(raw, (k, v) => (typeof v === 'string' && /^\d+n$/.test(v) ? BigInt(v.slice(0, -1)) : v))
      sent.push(tx)
      for (const [hash, old] of pool) {
        if (old.from === tx.from && old.nonce === tx.nonce) {
          if (tx.maxFeePerGas * 100n < old.maxFeePerGas * 110n || tx.maxPriorityFeePerGas * 100n < old.maxPriorityFeePerGas * 110n) throw new Error('replacement transaction underpriced')
          pool.delete(hash)
        }
      }
      return this.add(tx)
    },
    mine() { for (const [hash, tx] of pool) { nonces.set(tx.from, Math.max(nonces.get(tx.from) ?? 0, tx.nonce + 1)); pool.delete(hash) } },
  }
}
const explorerFor = (answers) => ({ tx: async (hash) => answers[hash] ?? null })
// The signer of the builder: a stand-in that names the sender and keeps BigInts readable. No key.
const signAs = (from) => async (tx) => JSON.stringify({ ...tx, from }, (k, v) => (typeof v === 'bigint' ? v + 'n' : v))
const fakePool = () => { const dropped = []; return { dropped, drop: async (op) => { dropped.push(op.hash) } } }

function setup({ state = 'pending', reason = null, from = BUILDER, waiting = true } = {}) {
  const node = fakeNode()
  node.nonces.set(BUILDER, 7)
  const txHash = waiting ? node.add({ from: BUILDER, nonce: 7, to: '0x' + 'cc'.repeat(20), value: 0n, maxFeePerGas: 4n * GWEI, maxPriorityFeePerGas: 1n * GWEI }) : h(999)
  const pool = fakePool()
  const clock = { t: 1_000_000 }
  const rule = makeDropRule({
    explorer: explorerFor({ [txHash]: { hash: txHash, state, reason: null, lifecycle: { state, leftOutReason: reason }, from, nonce: 7 } }),
    node, sign: signAs(BUILDER), pool, chainId: CHAIN_ID, now: () => clock.t,
  })
  return { node, txHash, pool, clock, rule }
}
const op = (n) => ({ hash: h(n), sender: ACCOUNT })

test('a left-out operation is dropped, and the builder\'s waiting transaction becomes a self-transfer at a higher fee that frees the nonce', async () => {
  const { node, txHash, pool, rule } = setup({ reason: 'Another transaction from the same sender holds nonce 7.' })
  const r = await rule.handle({ op: op(1), builder: BUILDER, txHash })
  assert.equal(r.outcome, 'dropped')
  assert.equal(r.state, 'pending')
  assert.equal(r.reason, 'Another transaction from the same sender holds nonce 7.')
  assert.deepEqual(pool.dropped, [h(1)])
  // the replacement: from the builder to the builder, value 0, same nonce, plain transfer gas, chain 770101, both fees at least 10% higher
  assert.equal(node.sent.length, 1)
  const s = node.sent[0]
  assert.equal(s.from, BUILDER); assert.equal(s.to, BUILDER); assert.equal(s.value, 0n); assert.equal(s.nonce, 7)
  assert.equal(s.gas, 21000n); assert.equal(s.chainId, CHAIN_ID); assert.equal(s.data, '0x')
  assert.ok(s.maxFeePerGas * 100n >= 4n * GWEI * 110n && s.maxPriorityFeePerGas * 100n >= GWEI * 110n)
  assert.equal(r.replacedWith, [...node.pool.keys()][0])
  // the waiting transaction is gone from the pool, and once the self-transfer is mined the builder's next nonce is 8: nonce 7 is not held by the old transaction
  assert.equal(node.pool.has(txHash), false)
  node.mine()
  assert.equal(node.nonces.get(BUILDER), 8)
  assert.equal(node.pool.size, 0)
})

test('the account that sent the operation gets the cool-down; the bundler\'s sender and every other account are held back by nothing', async () => {
  const { txHash, rule } = setup()
  await rule.handle({ op: op(1), builder: BUILDER, txHash })
  assert.equal(rule.isCoolingDown(ACCOUNT), true)
  assert.equal(rule.isCoolingDown(BUILDER), false)
  assert.equal(rule.isCoolingDown(BUILDER2), false)
  assert.equal(rule.isCoolingDown('0x' + 'a2'.repeat(20)), false)
})

test('three left-out operations of one account cool down that account only, not the bundler\'s three senders', async () => {
  const node = fakeNode(); const pool = fakePool()
  const senders = ['0x' + 'b1'.repeat(20), '0x' + 'b2'.repeat(20), '0x' + 'b3'.repeat(20)]
  const answers = {}
  senders.forEach((from, i) => { answers[h(600 + i)] = { state: 'dropped', from, nonce: 1, lifecycle: { leftOutReason: null } } })
  const rule = makeDropRule({ explorer: explorerFor(answers), node, sign: signAs(BUILDER), pool, chainId: CHAIN_ID })
  for (let i = 0; i < 3; i++) await rule.handle({ op: op(i + 1), builder: senders[i], txHash: h(600 + i) })
  for (const s of senders) assert.equal(rule.isCoolingDown(s), false)
  assert.equal(rule.isCoolingDown(ACCOUNT), true)
})

test('the account\'s cool-down starts at 600 s and doubles each time, as the block builder\'s hold does, up to a day', async () => {
  const node = fakeNode(); const pool = fakePool()
  const answers = {}
  for (let i = 1; i <= 10; i++) answers[h(700 + i)] = { state: 'dropped', from: BUILDER, nonce: i }
  const rule = makeDropRule({ explorer: explorerFor(answers), node, sign: signAs(BUILDER), pool, chainId: CHAIN_ID, now: () => 0 })
  const got = []
  for (let i = 1; i <= 10; i++) got.push((await rule.handle({ op: op(i), builder: BUILDER, txHash: h(700 + i) })).cooldownMs)
  assert.deepEqual(got.slice(0, 4), [600_000, 1_200_000, 2_400_000, 4_800_000])
  assert.equal(got[9], 86_400_000)
})

test('the account\'s cool-down doubles each time, up to the cap, and ends when its time has passed', async () => {
  const node = fakeNode()
  const pool = fakePool()
  const clock = { t: 0 }
  const answers = {}
  for (let i = 1; i <= 6; i++) answers[h(500 + i)] = { state: 'dropped', reason: null, from: BUILDER, nonce: i }
  const rule = makeDropRule({ explorer: explorerFor(answers), node, sign: signAs(BUILDER), pool, chainId: CHAIN_ID, now: () => clock.t, cooldownBaseMs: 1000, cooldownMaxMs: 10_000 })
  const got = []
  for (let i = 1; i <= 6; i++) got.push((await rule.handle({ op: op(i), builder: BUILDER, txHash: h(500 + i) })).cooldownMs)
  assert.deepEqual(got, [1000, 2000, 4000, 8000, 10_000, 10_000])
  assert.equal(rule.isCoolingDown(ACCOUNT), true)
  clock.t = 9_999; assert.equal(rule.isCoolingDown(ACCOUNT), true)
  clock.t = 10_000; assert.equal(rule.isCoolingDown(ACCOUNT), false)
})

test('a transaction that is no longer waiting is not replaced; the operation is still dropped', async () => {
  for (const state of ['final', 'proving', 'replaced', 'dropped']) {
    const { node, txHash, pool, rule } = setup({ state, waiting: false })
    const r = await rule.handle({ op: op(1), builder: BUILDER, txHash })
    assert.equal(r.outcome, 'dropped', state)
    assert.equal(r.replacedWith, null, state)
    assert.equal(node.sent.length, 0, state)
    assert.deepEqual(pool.dropped, [h(1)], state)
  }
})

test('a waiting transaction that reth no longer holds is not replaced either', async () => {
  // the explorer still says pending (its tracker has not settled it), reth has lost it
  const { node, txHash, pool, rule } = setup({ waiting: false })
  const r = await rule.handle({ op: op(1), builder: BUILDER, txHash })
  assert.equal(r.replacedWith, null)
  assert.equal(node.sent.length, 0)
  assert.deepEqual(pool.dropped, [h(1)])
})

test('a waiting transaction reth did not hold in one pass is replaced in a later pass, and charged once', async () => {
  const { node, txHash, pool, rule } = setup()
  const tx = node.pool.get(txHash)
  node.pool.delete(txHash) // in a head block the builder has not settled
  const first = await rule.handle({ op: op(1), builder: BUILDER, txHash })
  assert.equal(first.replacedWith, null)
  assert.equal(node.sent.length, 0)
  assert.deepEqual(await rule.handle({ op: op(1), builder: BUILDER, txHash }), first, 'still not held: the same answer')
  node.pool.set(txHash, tx) // moved back
  const later = await rule.handle({ op: op(1), builder: BUILDER, txHash })
  assert.equal(later.replacedWith, [...node.pool.keys()][0])
  assert.equal(node.sent.length, 1)
  assert.equal(later.cooldownMs, 600_000)
  assert.deepEqual(pool.dropped, [h(1)], 'dropped once')
  assert.deepEqual(await rule.handle({ op: op(1), builder: BUILDER, txHash }), later, 'and not replaced again')
  assert.equal(node.sent.length, 1)
})

test('what the explorer does not know is left alone: no drop, no replacement, no cool-down', async () => {
  const node = fakeNode(); const pool = fakePool()
  const rule = makeDropRule({ explorer: explorerFor({}), node, sign: signAs(BUILDER), pool, chainId: CHAIN_ID })
  assert.deepEqual(await rule.handle({ op: op(1), builder: BUILDER, txHash: h(1) }), { outcome: 'unread' })
  assert.equal(pool.dropped.length, 0); assert.equal(node.sent.length, 0); assert.equal(rule.isCoolingDown(ACCOUNT), false)
})

test('a transaction of another sender is never replaced', async () => {
  const { node, txHash, pool, rule } = setup({ from: BUILDER2 })
  const r = await rule.handle({ op: op(1), builder: BUILDER, txHash })
  assert.equal(r.outcome, 'not-the-builders')
  assert.equal(node.sent.length, 0); assert.equal(pool.dropped.length, 0); assert.equal(rule.isCoolingDown(ACCOUNT), false)
})

test('the same operation is charged once; a failed replacement charges nothing and can be retried', async () => {
  const { node, txHash, pool, rule } = setup()
  const first = await rule.handle({ op: op(1), builder: BUILDER, txHash })
  assert.deepEqual(await rule.handle({ op: op(1), builder: BUILDER, txHash }), first)
  assert.equal(first.cooldownMs, 600_000)
  assert.equal(node.sent.length, 1)
  assert.deepEqual(pool.dropped, [h(1)])

  const t = setup()
  const real = t.node.sendRaw.bind(t.node)
  t.node.sendRaw = async () => { throw new Error('boom') }
  await assert.rejects(t.rule.handle({ op: op(2), builder: BUILDER, txHash: t.txHash }), /boom/)
  assert.equal(t.pool.dropped.length, 0); assert.equal(t.rule.isCoolingDown(ACCOUNT), false)
  t.node.sendRaw = real
  const again = await t.rule.handle({ op: op(2), builder: BUILDER, txHash: t.txHash })
  assert.equal(again.cooldownMs, 600_000)
})

test('the reason is read from lifecycle.leftOutReason, and from the top-level reason when that is missing', async () => {
  const node = fakeNode(); const pool = fakePool()
  const answers = {
    [h(801)]: { state: 'dropped', from: BUILDER, nonce: 1, reason: null, lifecycle: { leftOutReason: 'held back until later: it could not be proven' } },
    [h(802)]: { state: 'dropped', from: BUILDER, nonce: 2, reason: 'top-level words' },
    [h(803)]: { state: 'dropped', from: BUILDER, nonce: 3, reason: 'top-level words', lifecycle: { leftOutReason: null } },
    [h(804)]: { state: 'dropped', from: BUILDER, nonce: 4 },
  }
  const rule = makeDropRule({ explorer: explorerFor(answers), node, sign: signAs(BUILDER), pool, chainId: CHAIN_ID })
  const got = []
  for (let i = 1; i <= 4; i++) got.push((await rule.handle({ op: op(i), builder: BUILDER, txHash: h(800 + i) })).reason)
  assert.deepEqual(got, ['held back until later: it could not be proven', 'top-level words', 'top-level words', null])
})

test('an operation sent again after its drop and left out of a new transaction is dropped and charged again', async () => {
  const node = fakeNode(); const pool = fakePool()
  const answers = { [h(901)]: { state: 'dropped', from: BUILDER, nonce: 1 }, [h(902)]: { state: 'dropped', from: BUILDER2, nonce: 1 } }
  const rule = makeDropRule({ explorer: explorerFor(answers), node, sign: signAs(BUILDER), pool, chainId: CHAIN_ID, now: () => 0 })
  const a = await rule.handle({ op: op(1), builder: BUILDER, txHash: h(901) })
  assert.deepEqual(await rule.handle({ op: op(1), builder: BUILDER, txHash: h(901) }), a) // the same pair: once
  assert.deepEqual(pool.dropped, [h(1)])
  const b = await rule.handle({ op: op(1), builder: BUILDER2, txHash: h(902) })
  assert.equal(b.outcome, 'dropped')
  assert.deepEqual(pool.dropped, [h(1), h(1)])
  assert.equal(a.cooldownMs, 600_000); assert.equal(b.cooldownMs, 1_200_000)
})

test('a failed drop charges nothing', async () => {
  const { txHash, node } = setup()
  const rule = makeDropRule({ explorer: explorerFor({ [txHash]: { state: 'dropped', from: BUILDER, nonce: 7 } }), node, sign: signAs(BUILDER), pool: { drop: async () => { throw new Error('no pool') } }, chainId: CHAIN_ID })
  await assert.rejects(rule.handle({ op: op(1), builder: BUILDER, txHash }), /no pool/)
  assert.equal(rule.isCoolingDown(ACCOUNT), false)
})

test('a fee bump below reth\'s 10% is refused at set-up', () => {
  assert.throws(() => makeDropRule({ explorer: {}, node: {}, sign: {}, pool: {}, chainId: CHAIN_ID, feeBumpPercent: 9 }), /at least 10/)
})

test('the explorer and node readers use /api/tx/:hash, JSON-RPC, and the project contact as User-Agent', async () => {
  const seen = []
  const srv = http.createServer((req, res) => {
    let body = ''
    req.on('data', (c) => (body += c))
    req.on('end', () => {
      seen.push({ method: req.method, url: req.url, ua: req.headers['user-agent'], body })
      res.setHeader('content-type', 'application/json')
      if (req.url === `/api/tx/${h(1)}`) return res.end(JSON.stringify({ state: 'pending', from: BUILDER, nonce: 7, reason: null }))
      if (req.url.startsWith('/api/tx/')) { res.statusCode = 404; return res.end('{"error":"not found"}') }
      const rpc = JSON.parse(body)
      if (rpc.method === 'eth_getTransactionByHash') return res.end(JSON.stringify({ id: rpc.id, result: { from: BUILDER, nonce: '0x7', blockNumber: null, maxFeePerGas: '0xee6b2800', maxPriorityFeePerGas: '0x3b9aca00' } }))
      res.end(JSON.stringify({ id: rpc.id, result: h(42) }))
    })
  })
  await new Promise((r) => srv.listen(0, '127.0.0.1', r))
  const base = `http://127.0.0.1:${srv.address().port}`
  try {
    const ex = explorerClient(base + '/')
    assert.equal((await ex.tx(h(1))).state, 'pending')
    assert.equal(await ex.tx(h(2)), null)
    const nd = nodeClient(base)
    assert.deepEqual(await nd.getTransaction(h(1)), { from: BUILDER, nonce: 7, maxFeePerGas: 4n * GWEI, maxPriorityFeePerGas: GWEI, gasPrice: undefined })
    assert.equal(await nd.sendRaw('0x02'), h(42))
    assert.equal(seen.length, 4)
    for (const s of seen) assert.equal(s.ua, 'Rome Protocol rome@romeprotocol.com')
    assert.equal(seen[0].method, 'GET'); assert.equal(seen[0].url, `/api/tx/${h(1)}`)
  } finally { srv.close() }
})
