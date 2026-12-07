// The runner: the drop rule (../drop/drop-rule.mjs) running beside Rundler.
//  - The front door: a JSON-RPC proxy in front of Rundler. It passes eth_, rundler_, web3_ and net_ calls to Rundler, refuses debug_ and admin_ (they stay on
//    Rundler's loopback port for this runner alone), and refuses eth_sendUserOperation from an account in its cool-down (isCoolingDown of the rule).
//  - The loop (`tick`): for each operation it has passed on, it asks Rundler for its status. An operation whose bundle transaction the explorer reports
//    as waiting, with the reason the block builder left it out, goes to the rule.
//  - The pool: Rundler v0.11.0 has no call that drops one operation by hash (rundler_dropLocalUserOperation needs the account's own signature). What it
//    has is debug_bundler_clearMempool, which empties the pool and leaves reputations alone. So `pool.drop` reads the status of every operation the
//    runner has passed on, clears the pool, and puts back the ones that were waiting in it. An operation already in a pending bundle is not put back:
//    it has a transaction already, and a second one would bundle it twice. It stays watched from what the runner saw of its bundle.
//  - The v0.6 shape: eth_sendUserOperation and eth_estimateUserOperationGas take an operation with initCode or paymasterAndData and pass it on in the v0.7+ fields.
//  - The first-use relay (relay.mjs): an operation with init code for an account that has no code does not go to Rundler (it cannot pass ERC-7562 simulation
//    while it deploys). It is sent by the relay as EntryPoint.handleOps from the relayer's own key. Off when no `relay` is handed in. The loop also
//    watches the relayer's last transaction like a bundle: one the block builder left out goes to the rule (replaced by a self-transfer, the account held back).
//  - The ledger: the operations passed on (hash, sender, the bundle last seen), kept in a file so a restart loses none.
// All input and output goes through ports, so no key and no address of a service is held here: the explorer, reth, the signer and the clock are handed in.
import http from 'node:http'
import fs from 'node:fs'
import { makeDropRule } from '../drop/drop-rule.mjs'
import { rundlerClient } from './io.mjs'
import { RpcError, toV07, hasInitCode } from './userop.mjs'

const ALLOWED = /^(eth|rundler|web3|net)_/
const HASH = /^0x[0-9a-f]{64}$/
const MISSES_BEFORE_FORGET = 3
const RESTORE_ATTEMPTS = 5
// ERC-4337: "UserOperation rejected because entity is throttled or banned".
const THROTTLED = -32504
const METHOD_NOT_FOUND = -32601

const rpcError = (id, code, message, data) => ({ jsonrpc: '2.0', id: id ?? null, error: { code, message, ...(data === undefined ? {} : { data }) } })

export function createRunner({ rundlerUrl, rundler = rundlerClient(rundlerUrl), explorer, node, sign, chainId, entryPoint, ledgerFile, relay, log = () => {}, now = Date.now, ...ruleSettings }) {
  if (!rundler || !explorer || !node || !sign || !chainId || !entryPoint) throw new Error('rundlerUrl (or rundler), explorer, node, sign, chainId and entryPoint are needed')
  const ledger = new Map() // operation hash -> { sender, misses, bundle: { txHash, builder } | null, retry?: { txHash, builder } }
  const restoreQueue = [] // { op, attempts }: operations Rundler refused when they were put back
  let chain = Promise.resolve() // one thing at a time touches the pool

  if (ledgerFile && fs.existsSync(ledgerFile)) {
    for (const [hash, e] of Object.entries(JSON.parse(fs.readFileSync(ledgerFile, 'utf8')))) ledger.set(hash, { misses: 0, bundle: null, ...e })
  }
  function save() {
    if (!ledgerFile) return
    const tmp = `${ledgerFile}.tmp`
    fs.writeFileSync(tmp, JSON.stringify(Object.fromEntries(ledger)))
    fs.renameSync(tmp, ledgerFile)
  }
  const serial = (fn) => {
    const run = chain.then(fn, fn)
    chain = run.catch(() => {})
    return run
  }
  // No operation goes into Rundler's pool while `pool.drop` clears it and puts back what was waiting, or it would be cleared and lost.
  let poolLock = Promise.resolve()
  const withPool = (fn) => {
    const run = poolLock.then(fn, fn)
    poolLock = run.catch(() => {})
    return run
  }

  const status = (hash) => rundler.call('rundler_getUserOperationStatus', [hash])

  async function putBack(item) {
    try {
      await rundler.call('eth_sendUserOperation', [item.op, entryPoint])
    } catch (e) {
      item.attempts += 1
      if (item.attempts < RESTORE_ATTEMPTS) restoreQueue.push(item)
      else log(`gave up putting an operation of ${item.op.sender} back: ${e.message}`)
    }
  }

  const pool = {
    /** Removes one operation from Rundler's pool, and puts back what was waiting in it beside it. Throws before the pool changes, never after. */
    drop: (op) => withPool(() => dropOne(op)),
  }
  async function dropOne(op) {
    const mine = await status(op.hash)
    if (mine.status === 'unknown' || mine.status === 'mined' || mine.status === 'preconfirmed') {
      ledger.delete(op.hash)
      save()
      return // not in the pool: nothing to remove
    }
    const waiting = []
    for (const [hash, e] of ledger) {
      if (hash === op.hash) continue
      const st = await status(hash)
      if (st.status === 'pending' && st.userOperation) waiting.push({ op: st.userOperation, attempts: 0 })
      else if (st.status === 'pendingBundle' && st.pendingBundle) e.bundle = { txHash: st.pendingBundle.txHash, builder: st.pendingBundle.bundlerAddress }
    }
    await rundler.call('debug_bundler_clearMempool', [])
    ledger.delete(op.hash)
    save()
    for (const item of waiting) await putBack(item)
  }

  const rule = makeDropRule({ explorer, node, sign, pool, chainId, now, ...ruleSettings })

  /** One round of the loop. What was refused is put back again, then every operation is looked at. */
  function tick() {
    return serial(async () => {
      for (const item of restoreQueue.splice(0)) await withPool(() => putBack(item))
      for (const [hash, e] of [...ledger]) {
        if (!ledger.has(hash)) continue
        try {
          await look(hash, e)
        } catch (err) {
          log(`operation ${hash}: ${err.message} (failed; tried again on the next pass)`)
        }
      }
      save()
      if (relay) {
        try {
          await relay.watch({ explorer, rule })
        } catch (err) {
          log(`relay watch: ${err.message} (failed; tried again on the next pass)`)
        }
      }
    })
  }

  async function look(hash, e) {
    const st = await status(hash)
    if (st.status === 'mined' || st.status === 'preconfirmed') return void ledger.delete(hash)
    if (st.status === 'pendingBundle' && st.pendingBundle) e.bundle = { txHash: st.pendingBundle.txHash, builder: st.pendingBundle.bundlerAddress }
    else if (st.status === 'pending') e.bundle = null
    if (!e.bundle) {
      // Not in the pool and no bundle seen: forgotten after a few passes, so a refused or expired operation does not stay for ever.
      if (st.status === 'unknown' && !restoreQueue.some((i) => i.op.sender === e.sender) && ++e.misses >= MISSES_BEFORE_FORGET) ledger.delete(hash)
      return
    }
    e.misses = 0
    // A call to the rule that failed is repeated whatever the explorer says now: its first step may have replaced the transaction already.
    if (!e.retry) {
      const t = await explorer.tx(e.bundle.txHash)
      if (!t) return // the explorer does not know it (yet)
      if (t.state !== 'pending') return void ledger.delete(hash) // in a block, or replaced or dropped by someone else: not left out
      if (!(t.lifecycle?.leftOutReason ?? t.reason)) return // waiting, and the block builder has given no reason for leaving it out
      e.retry = { builder: e.bundle.builder, txHash: e.bundle.txHash }
      save()
    }
    const result = await rule.handle({ op: { hash, sender: e.sender }, builder: e.retry.builder, txHash: e.retry.txHash })
    log(`operation ${hash} of ${e.sender}: ${result.outcome}${result.reason ? ` (${result.reason})` : ''}`)
    if (result.outcome === 'dropped') ledger.delete(hash)
    else {
      delete e.retry
      save()
    }
  }

  /** The front door, for one JSON-RPC request object. */
  async function handleOne(req) {
    const { id, method, params } = req ?? {}
    if (typeof method !== 'string' || !ALLOWED.test(method)) return rpcError(id, METHOD_NOT_FOUND, 'the method does not exist or is not available')
    if (method === 'eth_sendUserOperation' || method === 'eth_estimateUserOperationGas') {
      let op
      try {
        op = toV07(params?.[0])
      } catch (e) {
        if (e instanceof RpcError) return rpcError(id, e.code, e.message, e.data)
        throw e
      }
      // The request goes to Rundler as it came in, unless the shape was translated.
      const forwarded = op === params?.[0] ? req : { ...req, params: [op, ...params.slice(1)] }
      if (method === 'eth_estimateUserOperationGas') return JSON.parse(await rundler.raw(JSON.stringify(forwarded)))
      const sender = String(op?.sender ?? '').toLowerCase()
      if (rule.isCoolingDown(sender)) {
        return rpcError(id, THROTTLED, 'the account is held back: an operation of it was left out of a block, and it takes no new operation until its cool-down ends', { sender })
      }
      if (relay && hasInitCode(op) && (await node.getCode(sender)) === '0x') {
        try {
          return { jsonrpc: '2.0', id: id ?? null, result: await relay.send(op, params[1]) }
        } catch (e) {
          if (e instanceof RpcError) return rpcError(id, e.code, e.message, e.data)
          throw e
        }
      }
      return withPool(async () => {
        const answer = JSON.parse(await rundler.raw(JSON.stringify(forwarded)))
        if (typeof answer.result === 'string' && HASH.test(answer.result)) {
          ledger.set(answer.result, { sender, misses: 0, bundle: null })
          save()
        }
        return answer
      })
    }
    return JSON.parse(await rundler.raw(JSON.stringify(req)))
  }

  async function handle(body) {
    let parsed
    try {
      parsed = JSON.parse(body)
    } catch {
      return rpcError(null, -32700, 'parse error')
    }
    return Array.isArray(parsed) ? Promise.all(parsed.map(handleOne)) : handleOne(parsed)
  }

  function listen(port, host = '127.0.0.1') {
    const server = http.createServer((req, res) => {
      if (req.method !== 'POST') {
        res.writeHead(405).end()
        return
      }
      let body = ''
      req.on('data', (c) => (body += c))
      req.on('end', async () => {
        try {
          const answer = await handle(body)
          res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(answer))
        } catch (e) {
          log(`front door: ${e.message}`)
          res.writeHead(502, { 'content-type': 'application/json' }).end(JSON.stringify(rpcError(null, -32603, 'the bundler is not reachable')))
        }
      })
    })
    return new Promise((resolve, reject) => {
      server.once('error', reject)
      server.listen(port, host, () => resolve(server))
    })
  }

  return { tick, listen, handle, isCoolingDown: rule.isCoolingDown, ledger }
}
