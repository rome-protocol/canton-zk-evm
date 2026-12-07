// Tests the runner's signer (bundler/runner/signer.mjs) against transactions made by another implementation (foundry's `cast mktx`).
// The test key is built at run time from a public label; no key is written in this file.
// Run with: cd bundler/runner && npm ci --ignore-scripts && node --test test/signer.test.mjs
import test from 'node:test'
import assert from 'node:assert/strict'
import { keccak_256 } from '@noble/hashes/sha3'
import { bytesToHex } from '@noble/hashes/utils'
import { makeSigner, makeRelayerSigner, withRelayer, addressOf } from '../signer.mjs'

const key = (label) => bytesToHex(keccak_256(new TextEncoder().encode(label)))
const ADDRESS = '0x47d427cc81edd9c9c9635f7782e6382602304b5c'
const GWEI = 10n ** 9n

test('the address of a key', () => {
  assert.equal(addressOf(Uint8Array.from(Buffer.from(key('Ostia bundler test key 1'), 'hex'))), ADDRESS)
})

test('a self-transfer is signed to the same bytes as cast mktx makes', async () => {
  const s = makeSigner([key('Ostia bundler test key 1'), key('Ostia bundler test key 2')])
  assert.equal(s.addresses.length, 2)
  assert.ok(s.addresses.includes(ADDRESS))
  const base = { type: 2, chainId: 770101, to: ADDRESS, value: 0n, gas: 21000n, data: '0x' }
  assert.equal(
    await s.sign({ ...base, nonce: 7, maxFeePerGas: 5n * GWEI, maxPriorityFeePerGas: 1_250_000_000n }),
    '0x02f86e830bc03507844a817c8085012a05f2008252089447d427cc81edd9c9c9635f7782e6382602304b5c8080c080a04e74588af436508b4a7765fd7a323798f87ee3d4ac53ecebeb0b188ca87dc6fba0302f13b2be7cb1dc2a611543aedfeb3f2dbdb2c139834a33278f4eb291e7c902',
  )
  assert.equal(
    await s.sign({ ...base, nonce: 0, maxFeePerGas: GWEI, maxPriorityFeePerGas: GWEI }),
    '0x02f86d830bc03580843b9aca00843b9aca008252089447d427cc81edd9c9c9635f7782e6382602304b5c8080c001a0c66f658e86d5f6dcb3ad225635e3f222e99faa73af4d0b58e6a521efe0408197a0258e69169095e7faa04b48e43ae6a869b998fe42c12b1bc03e7faa74f88cad16',
  )
})

test('it signs only for a sender it has a key for, and only type-2 transactions', async () => {
  const s = makeSigner([key('Ostia bundler test key 1')])
  const tx = { type: 2, chainId: 770101, nonce: 1, to: '0x' + 'ab'.repeat(20), value: 0n, gas: 21000n, maxFeePerGas: GWEI, maxPriorityFeePerGas: GWEI, data: '0x' }
  await assert.rejects(s.sign(tx), /no key/)
  await assert.rejects(s.sign({ ...tx, to: ADDRESS, type: 0 }), /type-2/)
  assert.throws(() => makeSigner(['ab']), /32 bytes/)
})

test('the relayer signer signs a call to the EntryPoint to the same bytes as cast mktx, and only from its own address', async () => {
  const r = makeRelayerSigner(key('Ostia bundler test key 1'))
  assert.equal(r.address, ADDRESS)
  const tx = {
    type: 2, chainId: 770101, from: ADDRESS, nonce: 9, to: '0x3727f1a34a72c573f3420713197e5df5e2cf19d2', value: 0n, gas: 300000n,
    maxFeePerGas: 5n * GWEI, maxPriorityFeePerGas: 1_250_000_000n, data: '0x765e827fdeadbeef',
  }
  assert.equal(
    await r.sign(tx),
    '0x02f877830bc03509844a817c8085012a05f200830493e0943727f1a34a72c573f3420713197e5df5e2cf19d28088765e827fdeadbeefc001a057296546a85650b35abd45c11bfb5dd1020e23602ac88fe25b888711a63f490ba0340981219f03a1852d701922e548eead48bc413e76a5902efdf831db3643bf95',
  )
  await assert.rejects(r.sign({ ...tx, from: '0x' + 'ab'.repeat(20) }), /only its own/)
  await assert.rejects(r.sign({ ...tx, type: 0 }), /type-2/)
  assert.throws(() => makeRelayerSigner('ab'), /32 bytes/)
  // The bundler's sender signer still signs nothing but the self-transfer.
  await assert.rejects(makeSigner([key('Ostia bundler test key 1')]).sign({ ...tx, to: tx.to }), /no key/)
})

test('withRelayer: the rule\'s self-transfer to the relayer is signed with the relayer key, any other goes to the sender signer', async () => {
  const relayer = makeRelayerSigner(key('Ostia bundler test key 1'))
  const senders = makeSigner([key('Ostia bundler test key 2')])
  const both = withRelayer(senders, relayer)
  assert.deepEqual(both.addresses, senders.addresses)
  const self = { type: 2, chainId: 770101, nonce: 3, to: relayer.address, value: 0n, gas: 21000n, maxFeePerGas: GWEI, maxPriorityFeePerGas: GWEI, data: '0x' }
  assert.equal(await both.sign(self), await relayer.sign({ ...self, from: relayer.address }))
  const mine = { ...self, to: senders.addresses[0] }
  assert.equal(await both.sign(mine), await senders.sign(mine))
  await assert.rejects(both.sign({ ...self, to: '0x' + 'ab'.repeat(20) }), /no key/)
})
