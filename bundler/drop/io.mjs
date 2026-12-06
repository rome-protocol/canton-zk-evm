// The two readers the drop rule uses in production: the explorer's HTTP API and reth's JSON-RPC. Every request names the project's own contact.
const UA = 'Rome Protocol rome@romeprotocol.com'

export function explorerClient(baseUrl, fetchImpl = fetch) {
  const base = baseUrl.replace(/\/+$/, '')
  return {
    /** GET /api/tx/:hash; null for a 404 (the explorer does not know the transaction). */
    async tx(hash) {
      const r = await fetchImpl(`${base}/api/tx/${hash}`, { headers: { 'user-agent': UA, accept: 'application/json' } })
      if (r.status === 404) return null
      if (!r.ok) throw new Error(`explorer answered ${r.status}`)
      return r.json()
    },
  }
}

export function nodeClient(url, fetchImpl = fetch) {
  let id = 0
  async function call(method, params) {
    const r = await fetchImpl(url, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'user-agent': UA },
      body: JSON.stringify({ jsonrpc: '2.0', id: ++id, method, params }),
    })
    if (!r.ok) throw new Error(`${method}: node answered ${r.status}`)
    const j = await r.json()
    if (j.error) throw new Error(`${method}: ${j.error.message}`)
    return j.result
  }
  const big = (x) => (x === undefined || x === null ? undefined : BigInt(x))
  return {
    async getTransaction(hash) {
      const t = await call('eth_getTransactionByHash', [hash])
      if (!t || t.blockNumber) return null // not held in the pool (gone, or already in a block)
      return { from: t.from, nonce: Number(BigInt(t.nonce)), maxFeePerGas: big(t.maxFeePerGas), maxPriorityFeePerGas: big(t.maxPriorityFeePerGas), gasPrice: big(t.gasPrice) }
    },
    sendRaw: (raw) => call('eth_sendRawTransaction', [raw]),
  }
}
