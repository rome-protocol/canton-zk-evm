// Signs the one transaction the drop rule sends: a type-2 (EIP-1559) self-transfer from one of the bundler's sender keys.
// The keys are EOAs that hold gas only. They come from the secret store when the runner starts; nothing here prints or keeps them beyond memory.
import { secp256k1 } from '@noble/curves/secp256k1'
import { keccak_256 } from '@noble/hashes/sha3'
import { bytesToHex, hexToBytes } from '@noble/hashes/utils'

const hex = (b) => '0x' + bytesToHex(b)
const bytes = (h) => hexToBytes(h.startsWith('0x') ? h.slice(2) : h)

function rlp(x) {
  if (Array.isArray(x)) {
    const body = x.map(rlp)
    const payload = Uint8Array.from(body.flatMap((b) => [...b]))
    return Uint8Array.from([...lengthPrefix(payload.length, 0xc0), ...payload])
  }
  if (x.length === 1 && x[0] < 0x80) return x
  return Uint8Array.from([...lengthPrefix(x.length, 0x80), ...x])
}
function lengthPrefix(len, offset) {
  if (len < 56) return [offset + len]
  const l = []
  for (let n = len; n > 0; n = Math.floor(n / 256)) l.unshift(n % 256)
  return [offset + 55 + l.length, ...l]
}
/** A non-negative integer as the shortest big-endian bytes (zero is empty), as RLP wants it. */
function int(n) {
  n = BigInt(n)
  if (n < 0n) throw new Error('negative number')
  if (n === 0n) return new Uint8Array(0)
  let h = n.toString(16)
  if (h.length % 2) h = '0' + h
  return bytes(h)
}

export function addressOf(privateKey) {
  const pub = secp256k1.getPublicKey(privateKey, false).slice(1)
  return hex(keccak_256(pub).slice(12))
}

function signType2(tx, key) {
  const fields = [int(tx.chainId), int(tx.nonce), int(tx.maxPriorityFeePerGas), int(tx.maxFeePerGas), int(tx.gas), bytes(tx.to), int(tx.value), bytes(tx.data ?? '0x'), []]
  const digest = keccak_256(Uint8Array.from([2, ...rlp(fields)]))
  const sig = secp256k1.sign(digest, key, { lowS: true })
  const signed = [...fields, int(sig.recovery), int(sig.r), int(sig.s)]
  return hex(Uint8Array.from([2, ...rlp(signed)]))
}

/**
 * keys: 32-byte private keys, hex. Returns { addresses, sign(tx) } where sign takes the transaction the rule builds
 * ({ type: 2, chainId, nonce, to, value, gas, maxFeePerGas, maxPriorityFeePerGas, data }) and returns the signed raw transaction, hex.
 * The sender is the key whose address is `to`: the rule sends a transaction from the builder to itself.
 */
export function makeSigner(keys) {
  const byAddress = new Map()
  for (const k of keys) {
    const key = bytes(k)
    if (key.length !== 32) throw new Error('a signer key is not 32 bytes')
    byAddress.set(addressOf(key), key)
  }
  return {
    addresses: [...byAddress.keys()],
    async sign(tx) {
      if (tx.type !== 2) throw new Error('only type-2 transactions are signed')
      const key = byAddress.get(String(tx.to).toLowerCase())
      if (!key) throw new Error('no key for the sender of this self-transfer')
      return signType2(tx, key)
    },
  }
}

/**
 * The relayer's signer: one key of its own, never one of the bundler's senders (Rundler manages their nonces). It signs a type-2 transaction
 * whose `from` is its own address, to any `to`: the relay's handleOps call. Returns { address, sign(tx) }.
 */
export function makeRelayerSigner(privateKey) {
  const key = bytes(privateKey)
  if (key.length !== 32) throw new Error('the relayer key is not 32 bytes')
  const address = addressOf(key)
  return {
    address,
    async sign(tx) {
      if (tx.type !== 2) throw new Error('only type-2 transactions are signed')
      if (String(tx.from).toLowerCase() !== address) throw new Error('the relayer signs only its own transactions')
      return signType2(tx, key)
    },
  }
}

/**
 * The signer the drop rule gets: its self-transfer to the relayer's address (which frees the nonce of a left-out relayed transaction) is signed by the
 * relayer, every other one by the senders' signer. Returns { addresses (the senders'), sign(tx) }.
 */
export function withRelayer(senders, relayer) {
  return {
    addresses: senders.addresses,
    sign: (tx) => (String(tx.to).toLowerCase() === relayer.address ? relayer.sign({ ...tx, from: relayer.address }) : senders.sign(tx)),
  }
}
