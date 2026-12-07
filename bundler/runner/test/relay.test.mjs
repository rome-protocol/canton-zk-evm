// Tests the v0.6 shape and the first-use relay of the runner (runner.mjs, userop.mjs, relay.mjs): the front door on a loopback port in front of a stand-in
// Rundler, with a stand-in node and a stand-in relayer signer. No key and no network beyond the loopback.
// Run with: cd bundler/runner && npm ci --ignore-scripts && node --test test/relay.test.mjs
import test from 'node:test'
import assert from 'node:assert/strict'
import http from 'node:http'
import { createRunner } from '../runner.mjs'
import { createRelay } from '../relay.mjs'
import { toV07, pack, encodeHandleOps, encodeGetUserOpHash, revertReason, SELECTORS, RpcError } from '../userop.mjs'

const CHAIN_ID = 770101
const ENTRY_POINT = '0x3727f1a34a72c573f3420713197e5df5e2cf19d2'
const FACTORY = '0xb7773d6f5bef02e3bf84c5e406f6561368c0558d'
const RELAYER = '0x' + 'e1'.repeat(20)
const SENDER = '0x' + '11'.repeat(20)
const GWEI = 10n ** 9n
const HASH = '0x' + 'cd'.repeat(32)

// An operation in the v0.7+ shape, and the same one in the v0.6 shape.
const v07 = (over = {}) => ({
  sender: SENDER, nonce: '0x5', factory: FACTORY, factoryData: '0x1234', callData: '0xdeadbeef', verificationGasLimit: '0x30d40', callGasLimit: '0x186a0',
  preVerificationGas: '0x5208', maxFeePerGas: '0xb2d05e00', maxPriorityFeePerGas: '0x3b9aca00', signature: '0x' + 'ab'.repeat(40), ...over,
})
const plain = (o) => JSON.parse(JSON.stringify(o)) // no undefined fields: what goes over the wire
const v06 = (over = {}) => {
  const { factory, factoryData, ...rest } = v07()
  return { ...rest, initCode: factory + factoryData.slice(2), paymasterAndData: '0x', ...over }
}

// Calldata made by foundry's `cast calldata` for the operation above (v07()) with beneficiary 0x22...22.
const HANDLE_OPS = '0x765e827f0000000000000000000000000000000000000000000000000000000000000040000000000000000000000000222222222222222222222222222222222222222200000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000000000000000000000000000000000000020000000000000000000000000111111111111111111111111111111111111111100000000000000000000000000000000000000000000000000000000000000050000000000000000000000000000000000000000000000000000000000000120000000000000000000000000000000000000000000000000000000000000016000000000000000000000000000030d40000000000000000000000000000186a000000000000000000000000000000000000000000000000000000000000052080000000000000000000000003b9aca00000000000000000000000000b2d05e0000000000000000000000000000000000000000000000000000000000000001a000000000000000000000000000000000000000000000000000000000000001c00000000000000000000000000000000000000000000000000000000000000016b7773d6f5bef02e3bf84c5e406f6561368c0558d1234000000000000000000000000000000000000000000000000000000000000000000000000000000000004deadbeef0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000028abababababababababababababababababababababababababababababababababababababababab000000000000000000000000000000000000000000000000'
const GET_HASH = '0x22cdde4c0000000000000000000000000000000000000000000000000000000000000020' + HANDLE_OPS.slice(2 + 8 + 64 * 4)

test('the v0.6 shape is translated to the v0.7+ fields, both ways round, and anything else is left as it is', () => {
  const t = toV07(v06())
  assert.deepEqual(t, v07())
  // A paymaster: its address, the configured gas limits and its data.
  const pm = '0x' + '77'.repeat(20)
  const withPm = toV07(v06({ paymasterAndData: pm + 'cafe' }), { verification: 0x30d40n, postOp: 0x186a0n })
  assert.equal(withPm.paymaster, pm)
  assert.equal(withPm.paymasterVerificationGasLimit, '0x30d40')
  assert.equal(withPm.paymasterPostOpGasLimit, '0x186a0')
  assert.equal(withPm.paymasterData, '0xcafe')
  assert.ok(!('paymasterAndData' in withPm) && !('initCode' in withPm))
  // An empty initCode (an existing account) gives no factory at all; only one of the two fields may be there.
  const existing = toV07(v06({ initCode: '0x' }))
  assert.ok(!('factory' in existing) && !('factoryData' in existing) && !('initCode' in existing))
  assert.deepEqual(toV07({ ...v07(), paymasterAndData: '0x' }), v07())
  assert.equal(toV07(v06({ initCode: '0x' + FACTORY.slice(2) })).factoryData, '0x')
  // v0.7+ operations come back as the same object.
  const modern = v07()
  assert.equal(toV07(modern), modern)
  assert.equal(toV07(undefined), undefined)
})

test('a mixed or malformed v0.6 shape is refused with -32602', () => {
  const refused = (op) => assert.throws(() => toV07(op), (e) => e instanceof RpcError && e.code === -32602)
  refused(v06({ factory: FACTORY }))
  refused(v06({ factoryData: '0x12' }))
  refused(v06({ paymaster: '0x' + '77'.repeat(20) }))
  refused(v06({ paymasterData: '0x12' }))
  refused(v06({ paymasterVerificationGasLimit: '0x1' }))
  refused(v06({ initCode: '0x1234' }))
  refused(v06({ initCode: 'nothex' }))
  refused(v06({ initCode: 7 }))
  refused(v06({ initCode: '0x123' }))
  refused(v06({ paymasterAndData: '0x1234' }))
  refused(v06({ paymasterAndData: null }))
})

test('the packed operation and the two EntryPoint calls are encoded to the same bytes as cast calldata', () => {
  assert.deepEqual(SELECTORS, { handleOps: '765e827f', getUserOpHash: '22cdde4c' })
  const p = pack(v07())
  assert.equal(encodeHandleOps(p, '0x' + '22'.repeat(20)), HANDLE_OPS)
  assert.equal(encodeGetUserOpHash(p), GET_HASH)
  // A paymaster is packed as address, verification limit, post-op limit, data.
  const pm = '0x' + '77'.repeat(20)
  const packed = pack(v07({ paymaster: pm, paymasterVerificationGasLimit: '0x10', paymasterPostOpGasLimit: '0x20', paymasterData: '0xcafe' }))
  assert.equal(packed.paymasterAndData, pm + '00000000000000000000000000000010' + '00000000000000000000000000000020' + 'cafe')
  assert.equal(packed.accountGasLimits, '00000000000000000000000000030d40' + '000000000000000000000000000186a0')
  assert.equal(packed.gasFees, '0000000000000000000000003b9aca00' + '00000000000000000000000b2d05e00'.padStart(32, '0'))
})

test('a malformed operation is refused when packed', () => {
  const refused = (op) => assert.throws(() => pack(op), (e) => e instanceof RpcError && e.code === -32602)
  refused(v07({ sender: '0x12' }))
  refused(v07({ nonce: 'x' }))
  refused(v07({ callData: '0xz' }))
  refused(v07({ verificationGasLimit: '0x' + 'f'.repeat(33) }))
  refused(v07({ factory: undefined }))
  refused(v07({ factory: '0x7702' }))
  refused(v07({ paymaster: '0x' + '77'.repeat(20) }))
  refused(v07({ paymasterData: '0x12' }))
  refused(null)
})

test('revert data is read as a reason where it carries one', () => {
  const str = (s) => { const h = Buffer.from(s).toString('hex'); return h.padEnd(Math.ceil(h.length / 64) * 64, '0') }
  const len = (s) => Buffer.from(s).length.toString(16).padStart(64, '0')
  const failedOp = '0x220266b6' + '0'.repeat(63) + '0' + '0'.repeat(62) + '40' + len('AA13 initCode failed or OOG') + str('AA13 initCode failed or OOG')
  assert.equal(revertReason(failedOp), 'AA13 initCode failed or OOG')
  const error = '0x08c379a0' + '0'.repeat(62) + '20' + len('nope') + str('nope')
  assert.equal(revertReason(error), 'nope')
  assert.equal(revertReason('0x12345678'), null)
  assert.equal(revertReason(undefined), null)
})

/** A node stand-in: chain state the relay reads, every call recorded, a transaction pool of what it was sent. */
function fakeNode(over = {}) {
  const node = {
    code: new Map(), balance: 10n ** 18n, calls: [], sentRaw: [], revert: null, estimate: 400_000n, gasPrice: 2n * GWEI, nonce: 41,
    async getCode(a) { return node.code.get(a.toLowerCase()) ?? '0x' },
    async getBalance() { return node.balance },
    async getTransactionCount() { return node.nonce + node.sentRaw.length },
    async fees() { return { gasPrice: node.gasPrice, maxFeePerGas: node.gasPrice * 2n, maxPriorityFeePerGas: GWEI } },
    async ethCall(tx) {
      node.calls.push(['call', tx])
      if (tx.data.startsWith('0x' + SELECTORS.getUserOpHash)) return HASH
      if (node.revert) throw Object.assign(new Error('eth_call: execution reverted'), { data: node.revert })
      return '0x'
    },
    async estimateGas(tx) { node.calls.push(['estimate', tx]); return node.estimate },
    async sendRaw(raw) { node.calls.push(['send', raw]); node.sentRaw.push(raw); return '0x' + 'f0'.repeat(32) },
    ...over,
  }
  return node
}

/** A Rundler stand-in on a loopback port that records what it is asked. */
async function fakeRundler() {
  const calls = []
  const server = http.createServer((req, res) => {
    let body = ''
    req.on('data', (c) => (body += c))
    req.on('end', () => {
      const { id, method, params } = JSON.parse(body)
      calls.push({ method, params })
      const answer = { eth_sendUserOperation: '0x' + 'aa'.repeat(32), eth_chainId: '0xbbfb5', eth_supportedEntryPoints: [ENTRY_POINT], eth_getUserOperationReceipt: null, eth_getUserOperationByHash: null }
      if (method === 'eth_estimateUserOperationGas') return res.end(JSON.stringify({ jsonrpc: '2.0', id, result: { callGasLimit: '0x1' } }))
      if (method === 'rundler_getUserOperationStatus') return res.end(JSON.stringify({ jsonrpc: '2.0', id, result: { status: 'unknown' } }))
      if (method in answer) return res.end(JSON.stringify({ jsonrpc: '2.0', id, result: answer[method] }))
      res.end(JSON.stringify({ jsonrpc: '2.0', id, error: { code: -32601, message: 'method not found' } }))
    })
  })
  await new Promise((r) => server.listen(0, '127.0.0.1', r))
  return { calls, url: `http://127.0.0.1:${server.address().port}`, close: () => new Promise((r) => server.close(r)) }
}

async function rpc(url, method, params) {
  const r = await fetch(url, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }) })
  return r.json()
}

async function setup({ relayOn = true, nodeOver, relaySettings = {}, paymasterGas } = {}) {
  const node = fakeNode(nodeOver)
  const rundler = await fakeRundler()
  const clock = { t: 1_000_000 }
  const signed = []
  const relayer = { address: RELAYER, sign: async (tx) => { signed.push(tx); return '0xsigned' + signed.length } }
  const relay = relayOn ? createRelay({ node, relayer, chainId: CHAIN_ID, entryPoint: ENTRY_POINT, factory: FACTORY, now: () => clock.t, ...relaySettings }) : undefined
  const runner = createRunner({
    rundlerUrl: rundler.url, explorer: { tx: async () => null }, node, sign: async () => { throw new Error('no drop in this test') }, chainId: CHAIN_ID,
    entryPoint: ENTRY_POINT, relay, paymasterGas, now: () => clock.t,
  })
  const server = await runner.listen(0, '127.0.0.1')
  const url = `http://127.0.0.1:${server.address().port}`
  return { node, rundler, clock, signed, runner, url, stop: async () => { await new Promise((r) => server.close(r)); await rundler.close() } }
}

const asked = (s, method) => s.rundler.calls.filter((c) => c.method === method)

test('v0.6 shape in: send and estimate reach Rundler in the v0.7+ fields; a bad shape is refused and never reaches it', async () => {
  const s = await setup({ paymasterGas: { verification: 0x30d40n, postOp: 0x186a0n } })
  try {
    s.node.code.set(SENDER, '0x6080') // an existing account: the operation goes to Rundler
    const pm = '0x' + '77'.repeat(20)
    const sent = await rpc(s.url, 'eth_sendUserOperation', [v06({ initCode: '0x', paymasterAndData: pm + 'cafe' }), ENTRY_POINT])
    assert.match(sent.result, /^0x[0-9a-f]{64}$/)
    const [forwarded] = asked(s, 'eth_sendUserOperation')
    assert.deepEqual(forwarded.params, [plain(v07({ factory: undefined, factoryData: undefined, paymaster: pm, paymasterVerificationGasLimit: '0x30d40', paymasterPostOpGasLimit: '0x186a0', paymasterData: '0xcafe' })), ENTRY_POINT])
    const est = await rpc(s.url, 'eth_estimateUserOperationGas', [v06(), ENTRY_POINT])
    assert.equal(est.result.callGasLimit, '0x1')
    assert.deepEqual(asked(s, 'eth_estimateUserOperationGas')[0].params, [v07(), ENTRY_POINT])
    // A third parameter (a state override) goes on as it is.
    await rpc(s.url, 'eth_estimateUserOperationGas', [v06(), ENTRY_POINT, { '0x01': {} }])
    assert.deepEqual(asked(s, 'eth_estimateUserOperationGas')[1].params[2], { '0x01': {} })
    const before = s.rundler.calls.length
    for (const method of ['eth_sendUserOperation', 'eth_estimateUserOperationGas']) {
      assert.equal((await rpc(s.url, method, [v06({ factory: FACTORY }), ENTRY_POINT])).error.code, -32602)
      assert.equal((await rpc(s.url, method, [v06({ paymasterAndData: '0x12' }), ENTRY_POINT])).error.code, -32602)
    }
    assert.equal(s.rundler.calls.length, before)
    assert.equal(s.node.sentRaw.length, 0)
  } finally { await s.stop() }
})

test('relay: an operation with init code for an account with no code is checked with eth_call, then sent from the relayer as handleOps, and its userOpHash comes back', async () => {
  const s = await setup()
  try {
    for (const shape of [v07, v06]) {
      s.node.calls.length = 0
      s.signed.length = 0
      s.clock.t += 11 * 60_000
      const a = await rpc(s.url, 'eth_sendUserOperation', [shape(), ENTRY_POINT.toUpperCase().replace('0X', '0x')])
      assert.equal(a.result, HASH)
      const kinds = s.node.calls.map((c) => c[0])
      assert.deepEqual(kinds, ['call', 'estimate', 'call', 'send'])
      const data = encodeHandleOps(pack(v07()), RELAYER)
      assert.deepEqual(s.node.calls[0][1], { from: RELAYER, to: ENTRY_POINT, data })
      assert.deepEqual(s.node.calls[1][1], { from: RELAYER, to: ENTRY_POINT, data })
      const [tx] = s.signed
      assert.equal(tx.type, 2)
      assert.equal(tx.from, RELAYER)
      assert.equal(tx.to, ENTRY_POINT)
      assert.equal(tx.data, data)
      assert.equal(tx.nonce, 41 + s.node.sentRaw.length - 1)
      assert.equal(tx.gas, 480_000n) // the estimate times 1.2
      assert.equal(tx.chainId, CHAIN_ID)
    }
    assert.equal(asked(s, 'eth_sendUserOperation').length, 0, 'a relayed operation never reaches Rundler')
    // The userOpHash comes from the EntryPoint's getUserOpHash.
    assert.equal(s.node.calls[2][1].data, encodeGetUserOpHash(pack(v07())))
    // The receipt calls go to Rundler as before; it finds the operation by its UserOperationEvent.
    await rpc(s.url, 'eth_getUserOperationReceipt', [HASH])
    await rpc(s.url, 'eth_getUserOperationByHash', [HASH])
    await rpc(s.url, 'eth_supportedEntryPoints', [])
    assert.equal(asked(s, 'eth_getUserOperationReceipt').length, 1)
    assert.equal(asked(s, 'eth_getUserOperationByHash').length, 1)
    assert.equal(asked(s, 'eth_supportedEntryPoints').length, 1)
  } finally { await s.stop() }
})

test('relay: a revert of the call is refused with its revert data, and nothing is sent or counted', async () => {
  const s = await setup()
  try {
    const failed = '0x220266b6' + '0'.repeat(64) + '0'.repeat(62) + '40' + '0'.repeat(62) + '08' + Buffer.from('AA21 fund').toString('hex').padEnd(64, '0').slice(0, 64)
    s.node.revert = failed
    const a = await rpc(s.url, 'eth_sendUserOperation', [v07(), ENTRY_POINT])
    assert.equal(a.error.code, -32500)
    assert.equal(a.error.data, failed)
    assert.equal(s.node.sentRaw.length, 0)
    assert.equal(s.signed.length, 0)
    // It did not count against the account's window: the same account is relayed once it passes.
    s.node.revert = null
    assert.equal((await rpc(s.url, 'eth_sendUserOperation', [v07(), ENTRY_POINT])).result, HASH)
  } finally { await s.stop() }
})

test('relay: a wrong factory and a wrong entry point are refused before the node is asked to call', async () => {
  const s = await setup()
  try {
    const f = await rpc(s.url, 'eth_sendUserOperation', [v07({ factory: '0x' + '99'.repeat(20) }), ENTRY_POINT])
    assert.equal(f.error.code, -32500)
    const e = await rpc(s.url, 'eth_sendUserOperation', [v07(), '0x' + '88'.repeat(20)])
    assert.equal(e.error.code, -32602)
    assert.equal(s.node.calls.length, 0)
    assert.equal(asked(s, 'eth_sendUserOperation').length, 0)
  } finally { await s.stop() }
})

test('an operation for an account that already has code, or with no init code, goes to Rundler', async () => {
  const s = await setup()
  try {
    s.node.code.set(SENDER, '0x6080')
    assert.match((await rpc(s.url, 'eth_sendUserOperation', [v07(), ENTRY_POINT])).result, /^0x[0-9a-f]{64}$/)
    assert.match((await rpc(s.url, 'eth_sendUserOperation', [v06({ initCode: '0x' }), ENTRY_POINT])).result, /^0x[0-9a-f]{64}$/)
    s.node.code.clear()
    const other = '0x' + '12'.repeat(20)
    const { factory, factoryData, ...noInit } = v07({ sender: other })
    assert.match((await rpc(s.url, 'eth_sendUserOperation', [noInit, ENTRY_POINT])).result, /^0x[0-9a-f]{64}$/)
    assert.equal(asked(s, 'eth_sendUserOperation').length, 3)
    assert.equal(s.node.sentRaw.length, 0)
  } finally { await s.stop() }
})

test('relay: one operation per account in the window, and a cap per hour', async () => {
  const s = await setup({ relaySettings: { maxPerHour: 3 } })
  try {
    const op = (n) => v07({ sender: '0x' + n.toString(16).padStart(2, '0').repeat(20) })
    assert.equal((await rpc(s.url, 'eth_sendUserOperation', [op(1), ENTRY_POINT])).result, HASH)
    s.clock.t += 9 * 60_000
    const again = await rpc(s.url, 'eth_sendUserOperation', [op(1), ENTRY_POINT])
    assert.equal(again.error.code, -32504)
    assert.equal(s.node.sentRaw.length, 1)
    // Another account is not held by it; after the window the first is let through again.
    assert.equal((await rpc(s.url, 'eth_sendUserOperation', [op(2), ENTRY_POINT])).result, HASH)
    s.clock.t += 2 * 60_000
    assert.equal((await rpc(s.url, 'eth_sendUserOperation', [op(1), ENTRY_POINT])).result, HASH) // the third of the hour
    const capped = await rpc(s.url, 'eth_sendUserOperation', [op(3), ENTRY_POINT])
    assert.equal(capped.error.code, -32504)
    assert.equal(s.node.sentRaw.length, 3)
    // The hour moves on: the first of the three leaves it.
    s.clock.t += 50 * 60_000
    assert.equal((await rpc(s.url, 'eth_sendUserOperation', [op(3), ENTRY_POINT])).result, HASH)
  } finally { await s.stop() }
})

test('relay: the relayer is not asked to spend below its balance floor, nor more than its balance covers', async () => {
  const s = await setup({ relaySettings: { minBalance: 10n ** 17n } })
  try {
    s.node.balance = 10n ** 17n - 1n
    const low = await rpc(s.url, 'eth_sendUserOperation', [v07(), ENTRY_POINT])
    assert.equal(low.error.code, -32000)
    assert.equal(s.node.sentRaw.length, 0)
    assert.equal(s.node.calls.length, 0)
    // At the floor, but the call itself would cost more than there is: 480000 gas at 4 gwei is 0.00192.
    s.node.balance = 10n ** 17n
    s.node.gasPrice = 10n ** 12n
    const dear = await rpc(s.url, 'eth_sendUserOperation', [v07({ maxFeePerGas: '0x' + (10n ** 13n).toString(16) }), ENTRY_POINT])
    assert.equal(dear.error.code, -32000)
    assert.equal(s.node.sentRaw.length, 0)
    s.node.gasPrice = 2n * GWEI
    assert.equal((await rpc(s.url, 'eth_sendUserOperation', [v07(), ENTRY_POINT])).result, HASH)
  } finally { await s.stop() }
})

test('relay: an operation priced below the gas price, or needing more gas than the cap, is refused', async () => {
  const s = await setup({ relaySettings: { maxGas: 500_000n } })
  try {
    const cheap = await rpc(s.url, 'eth_sendUserOperation', [v07({ maxFeePerGas: '0x1' }), ENTRY_POINT])
    assert.equal(cheap.error.code, -32602)
    s.node.estimate = 500_000n // times 1.2 is over the cap
    const big = await rpc(s.url, 'eth_sendUserOperation', [v07(), ENTRY_POINT])
    assert.equal(big.error.code, -32500)
    assert.equal(s.node.sentRaw.length, 0)
  } finally { await s.stop() }
})

test('with no relay, an operation with init code goes to Rundler as it did before', async () => {
  const s = await setup({ relayOn: false })
  try {
    const a = await rpc(s.url, 'eth_sendUserOperation', [v07(), ENTRY_POINT])
    assert.match(a.result, /^0x[0-9a-f]{64}$/)
    assert.deepEqual(asked(s, 'eth_sendUserOperation')[0].params, [v07(), ENTRY_POINT])
  } finally { await s.stop() }
})

test('regression: a v0.7 operation and every other method are passed on exactly as before; debug and admin are still refused', async () => {
  const s = await setup()
  try {
    s.node.code.set(SENDER, '0x6080')
    const op = v07({ factory: undefined, factoryData: undefined, paymaster: '0x' + '77'.repeat(20), paymasterVerificationGasLimit: '0x1', paymasterPostOpGasLimit: '0x2', paymasterData: '0x', extra: 'kept' })
    await rpc(s.url, 'eth_sendUserOperation', [op, ENTRY_POINT])
    assert.deepEqual(asked(s, 'eth_sendUserOperation')[0].params, [plain(op), ENTRY_POINT])
    assert.equal((await rpc(s.url, 'eth_chainId', [])).result, '0xbbfb5')
    assert.equal((await rpc(s.url, 'eth_supportedEntryPoints', [])).result[0], ENTRY_POINT)
    for (const m of ['debug_bundler_clearMempool', 'admin_clearState']) assert.equal((await rpc(s.url, m, [])).error.code, -32601)
    assert.ok(!s.rundler.calls.some((c) => /^(debug|admin)_/.test(c.method)))
    assert.equal(s.node.calls.length, 0, 'a v0.7 operation of an existing account costs the node nothing')
    // A batch is answered one by one, a relayed operation among them.
    s.node.code.clear()
    const r = await fetch(s.url, { method: 'POST', body: JSON.stringify([{ jsonrpc: '2.0', id: 1, method: 'eth_chainId' }, { jsonrpc: '2.0', id: 2, method: 'eth_sendUserOperation', params: [v06(), ENTRY_POINT] }]) })
    const batch = await r.json()
    assert.equal(batch[0].result, '0xbbfb5')
    assert.equal(batch[1].result, HASH)
  } finally { await s.stop() }
})
