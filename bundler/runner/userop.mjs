// User-operation shapes for the runner: the EntryPoint v0.6 shape translated to the v0.7+ fields Rundler takes, the packing of a v0.7+ operation as the
// EntryPoint's PackedUserOperation, and the two EntryPoint calls the relay makes (handleOps, getUserOpHash). No dependency but keccak, no key, no network.
import { keccak_256 } from '@noble/hashes/sha3'
import { bytesToHex } from '@noble/hashes/utils'

export const INVALID_PARAMS = -32602

export class RpcError extends Error {
  constructor(code, message, data) {
    super(message)
    this.code = code
    this.data = data
  }
}
const invalid = (m) => new RpcError(INVALID_PARAMS, m)

const HEX = /^0x([0-9a-fA-F]{2})*$/
const ADDRESS = /^0x[0-9a-fA-F]{40}$/
const QUANTITY = /^0x[0-9a-fA-F]{1,64}$/
const isObject = (x) => x !== null && typeof x === 'object' && !Array.isArray(x)
const present = (v) => v !== undefined && v !== null
const byteLength = (h) => (h.length - 2) / 2

/**
 * Translates an operation in the v0.6 shape (initCode, paymasterAndData) to the v0.7+ fields. Anything without those two fields is returned as it is.
 * The EntryPoint's userOpHash covers the packed paymasterAndData, so a non-empty one is split as the packed v0.9 field it is (20-byte paymaster, 16-byte
 * verification gas limit, 16-byte post-op gas limit, the rest as data) and packs back to the very bytes given. One shorter than 52 bytes, a mixed shape
 * or a malformed one throws -32602.
 */
export function toV07(op) {
  if (!isObject(op) || (!('initCode' in op) && !('paymasterAndData' in op))) return op
  const out = { ...op }
  if ('initCode' in op) {
    if (present(op.factory) || present(op.factoryData)) throw invalid('initCode and factory or factoryData are both set')
    const init = op.initCode
    if (typeof init !== 'string' || !HEX.test(init)) throw invalid('initCode is not a hex string')
    delete out.initCode
    if (byteLength(init) > 0) {
      if (byteLength(init) < 20) throw invalid('initCode is shorter than a factory address')
      out.factory = init.slice(0, 42)
      out.factoryData = '0x' + init.slice(42)
    }
  }
  if ('paymasterAndData' in op) {
    if (['paymaster', 'paymasterVerificationGasLimit', 'paymasterPostOpGasLimit', 'paymasterData'].some((k) => present(op[k]))) throw invalid('paymasterAndData and paymaster fields are both set')
    const pm = op.paymasterAndData
    if (typeof pm !== 'string' || !HEX.test(pm)) throw invalid('paymasterAndData is not a hex string')
    delete out.paymasterAndData
    if (byteLength(pm) > 0) {
      if (byteLength(pm) < 52) throw invalid('paymasterAndData is shorter than a paymaster address and its two gas limits (52 bytes)')
      out.paymaster = pm.slice(0, 42)
      out.paymasterVerificationGasLimit = '0x' + BigInt('0x' + pm.slice(42, 74)).toString(16)
      out.paymasterPostOpGasLimit = '0x' + BigInt('0x' + pm.slice(74, 106)).toString(16)
      out.paymasterData = '0x' + pm.slice(106)
    }
  }
  return out
}

/** True for an operation that deploys its account: it has a factory (a v0.7+ operation, or a v0.6 one after `toV07`). */
export const hasInitCode = (op) => isObject(op) && typeof op.factory === 'string' && op.factory !== '0x'

/** A v0.7+ operation as the EntryPoint's PackedUserOperation, every field checked. Throws -32602. */
export function pack(op) {
  if (!isObject(op)) throw invalid('the user operation is not an object')
  const addr = (k) => {
    if (typeof op[k] !== 'string' || !ADDRESS.test(op[k])) throw invalid(`${k} is not an address`)
    return op[k].toLowerCase()
  }
  const qty = (k, bits = 256) => {
    const v = op[k]
    if (typeof v !== 'string' || !QUANTITY.test(v) || BigInt(v) >= 1n << BigInt(bits)) throw invalid(`${k} is not a quantity of ${bits} bits`)
    return BigInt(v)
  }
  const bytes = (k, dflt) => {
    const v = present(op[k]) ? op[k] : dflt
    if (typeof v !== 'string' || !HEX.test(v)) throw invalid(`${k} is not a hex string`)
    return v.toLowerCase()
  }
  const w128 = (n) => n.toString(16).padStart(32, '0')
  const sender = addr('sender')
  const nonce = qty('nonce')
  const factoryData = bytes('factoryData', '0x')
  let initCode = '0x'
  if (present(op.factory)) initCode = addr('factory') + factoryData.slice(2)
  else if (factoryData.length > 2) throw invalid('factoryData without a factory')
  let paymasterAndData = '0x'
  if (present(op.paymaster)) paymasterAndData = addr('paymaster') + w128(qty('paymasterVerificationGasLimit', 128)) + w128(qty('paymasterPostOpGasLimit', 128)) + bytes('paymasterData', '0x').slice(2)
  else if (['paymasterVerificationGasLimit', 'paymasterPostOpGasLimit', 'paymasterData'].some((k) => present(op[k]))) throw invalid('paymaster fields without a paymaster')
  return {
    sender,
    nonce,
    initCode,
    callData: bytes('callData', '0x'),
    accountGasLimits: w128(qty('verificationGasLimit', 128)) + w128(qty('callGasLimit', 128)),
    preVerificationGas: qty('preVerificationGas'),
    gasFees: w128(qty('maxPriorityFeePerGas', 128)) + w128(qty('maxFeePerGas', 128)),
    paymasterAndData,
    signature: bytes('signature', '0x'),
  }
}

const word = (n) => BigInt(n).toString(16).padStart(64, '0')
const selector = (sig) => bytesToHex(keccak_256(new TextEncoder().encode(sig)).slice(0, 4))
const TUPLE = '(address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes)'
export const SELECTORS = { handleOps: selector(`handleOps(${TUPLE}[],address)`), getUserOpHash: selector(`getUserOpHash(${TUPLE})`) }

function bytesTail(h) {
  const hex = h.slice(2)
  return word(hex.length / 2) + hex + '00'.repeat((32 - ((hex.length / 2) % 32)) % 32)
}
/** The ABI encoding of one PackedUserOperation (a dynamic tuple), hex without 0x. */
function encodeTuple(p) {
  const tails = [p.initCode, p.callData, p.paymasterAndData, p.signature].map(bytesTail)
  let offset = 9 * 32
  const offsets = tails.map((t) => {
    const o = offset
    offset += t.length / 2
    return o
  })
  const head = [word(BigInt(p.sender)), word(p.nonce), word(offsets[0]), word(offsets[1]), p.accountGasLimits, word(p.preVerificationGas), p.gasFees, word(offsets[2]), word(offsets[3])]
  return head.join('') + tails.join('')
}
/** EntryPoint.handleOps([op], beneficiary) calldata. */
export const encodeHandleOps = (p, beneficiary) => '0x' + SELECTORS.handleOps + word(0x40) + word(BigInt(beneficiary)) + word(1) + word(0x20) + encodeTuple(p)
/** EntryPoint.getUserOpHash(op) calldata. */
export const encodeGetUserOpHash = (p) => '0x' + SELECTORS.getUserOpHash + word(0x20) + encodeTuple(p)

/** A readable reason from revert data: Error(string) and the EntryPoint's FailedOp(uint256,string); otherwise null. */
export function revertReason(data) {
  if (typeof data !== 'string' || !HEX.test(data)) return null
  const sel = data.slice(2, 10)
  const at = sel === '08c379a0' ? 0 : sel === '220266b6' ? 1 : -1 // the argument that holds the string's offset
  if (at < 0) return null
  try {
    const args = data.slice(10)
    const off = Number(BigInt('0x' + args.slice(at * 64, at * 64 + 64))) * 2
    const len = Number(BigInt('0x' + args.slice(off, off + 64))) * 2
    const text = Buffer.from(args.slice(off + 64, off + 64 + len), 'hex').toString('utf8')
    return /^[\x20-\x7e]*$/.test(text) ? text : null
  } catch {
    return null
  }
}
