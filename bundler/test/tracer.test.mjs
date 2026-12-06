// Tests Rundler's compiled v0.7 validation tracer (also used for EntryPoint v0.8 and v0.9) against a stand-in for the node's tracer interface.
//   TRACER_JS             the compiled tracer of the patched build (required)
//   TRACER_JS_UNPATCHED   the compiled tracer of the same release without our patch (the control; when unset the control tests are skipped)
// Run with: node --test tracer.test.mjs
// What it shows: during validation the patched tracer lets a call to 0x12 and 0x13 pass (it does not record the address), and still records
// every other address that is no allowed precompile. Rundler turns a recorded address with no code under 0x10000 into a forbidden-precompile
// rejection (crates/sim/src/simulation/v0_7/context.rs, "[OP-062]"); forbidden() below does the same.
import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const hex = (bytes) => '0x' + Buffer.from(bytes).toString('hex')
const pad = (s, n) => Uint8Array.from(Buffer.from(s.replace(/^0x/, '').padStart(n * 2, '0'), 'hex'))
// the functions the node gives a tracer
const toAddress = (s) => (typeof s === 'string' ? pad(s, 20) : Uint8Array.from(s))
const toWord = (s) => (typeof s === 'string' ? pad(s, 32) : Uint8Array.from(s))
const toHex = (x) => hex(x)

function load(path) {
  const src = readFileSync(path, 'utf8').trim().replace(/;export\{\};$/, '')
  return new Function('toAddress', 'toHex', 'toWord', 'return ' + src)(toAddress, toHex, toWord)
}

const ACCOUNT = 0xaaaa0000000000000000000000000000000000a1n
const OTHER = 0xbbbb0000000000000000000000000000000000b2n // a normal contract, with code

const db = {
  getCode: (addr) => (BigInt(hex(addr)) === ACCOUNT || BigInt(hex(addr)) === OTHER ? Uint8Array.from([0x60, 0x80, 0x60, 0x40]) : new Uint8Array(0)),
  getState: () => new Uint8Array(32),
}

// a step of the node's tracer: `stack` lists the stack from the top
function step(op, depth, stack, memory = new Uint8Array(64)) {
  return {
    op: { toString: () => op },
    stack: { length: () => stack.length, peek: (i) => ({ toString: (r) => stack[i].toString(r) }) },
    memory: { slice: (a, b) => memory.slice(a, b) },
    contract: { getAddress: () => pad(ACCOUNT.toString(16), 20) },
    getGas: () => 1_000_000,
    getCost: () => 3,
    getDepth: () => depth,
    getError: () => undefined,
  }
}

// EntryPoint calls the account's validateUserOp (depth 1), and the account calls `target` with `op` (depth 2). Returns what the tracer recorded for the call.
function validate(tracerPath, op, target) {
  const t = load(tracerPath)
  const memory = new Uint8Array(64)
  memory.set([0x19, 0x82, 0x2f, 0x7c]) // validateUserOp
  t.step(step('CALL', 1, [100000n, ACCOUNT, 0n, 0n, 4n, 0n, 0n], memory), db)
  const stack = op === 'CALL' ? [50000n, BigInt(target), 0n, 0n, 0n, 0n, 0n] : [50000n, BigInt(target), 0n, 0n, 0n, 0n]
  t.step(step(op, 2, stack), db)
  return t.result({}, db).callsFromEntryPoint[0].contractInfo
}

// The rule of context.rs: a recorded address with no code under 0x10000 is a forbidden precompile.
function forbidden(info) {
  return Object.entries(info).filter(([addr, i]) => i.length === 0 && BigInt(addr) < 0x10000n).map(([addr]) => BigInt(addr))
}

const PATCHED = process.env.TRACER_JS
const CONTROL = process.env.TRACER_JS_UNPATCHED
const range = (a, b) => Array.from({ length: b - a + 1 }, (_, i) => a + i)
const OPS = ['STATICCALL', 'CALL']
const allowedSet = (path, op) => new Set(range(0, 0x1ff).filter((a) => forbidden(validate(path, op, a)).length === 0))

test('the patched tracer needs TRACER_JS', () => {
  assert.ok(PATCHED, 'set TRACER_JS to the compiled validationTracerV0_7.js of the patched build')
})

for (const op of OPS) {
  test(`patched: a ${op} to 0x13 and to 0x12 passes validation`, () => {
    for (const a of [0x13, 0x12]) {
      const info = validate(PATCHED, op, a)
      assert.deepEqual(forbidden(info), [], `0x${a.toString(16)} was recorded as a forbidden precompile`)
    }
  })

  test(`patched: a ${op} to a precompile that is not allowed is still refused`, () => {
    for (const a of [0x00, 0x14, 0x15, 0x20, 0xff, 0x101, 0x1000, 0xffff]) {
      const info = validate(PATCHED, op, a)
      assert.deepEqual(forbidden(info), [BigInt(a)], `0x${a.toString(16)} was not refused`)
    }
  })

  test(`patched: the allowed set is exactly 0x01 to 0x13 and 0x100 (${op})`, () => {
    assert.deepEqual([...allowedSet(PATCHED, op)].sort((x, y) => x - y), [...range(1, 0x13), 0x100])
  })
}

test('patched: a call to an ordinary contract is recorded as before, with its code size', () => {
  const info = validate(PATCHED, 'STATICCALL', OTHER)
  const key = '0x' + OTHER.toString(16)
  assert.equal(info[key].length, 4)
  assert.deepEqual(forbidden(info), [])
})

test('control: without the patch 0x12 and 0x13 are refused', { skip: !CONTROL && 'TRACER_JS_UNPATCHED is not set' }, () => {
  for (const op of OPS) for (const a of [0x12, 0x13]) assert.deepEqual(forbidden(validate(CONTROL, op, a)), [BigInt(a)])
})

test('control: the patch changes only the allowed set, from 0x01 to 0x09 and 0x100 to 0x01 to 0x13 and 0x100', { skip: !CONTROL && 'TRACER_JS_UNPATCHED is not set' }, () => {
  for (const op of OPS) {
    assert.deepEqual([...allowedSet(CONTROL, op)].sort((x, y) => x - y), [...range(1, 9), 0x100])
  }
})
