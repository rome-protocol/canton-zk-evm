// The runner's reader of Rundler: its JSON-RPC on the loopback port. Every request names the project's own contact.
const UA = 'Rome Protocol rome@romeprotocol.com'

export function rundlerClient(url, fetchImpl = fetch) {
  let id = 0
  async function raw(body) {
    const r = await fetchImpl(url, { method: 'POST', headers: { 'content-type': 'application/json', 'user-agent': UA }, body })
    if (!r.ok) throw new Error(`rundler answered ${r.status}`)
    return r.text()
  }
  return {
    /** The body of a request as it came in, and the answer's text as it came back. */
    raw,
    /** A call whose result is wanted; a JSON-RPC error is thrown. */
    async call(method, params) {
      const j = JSON.parse(await raw(JSON.stringify({ jsonrpc: '2.0', id: ++id, method, params })))
      if (j.error) throw new Error(`${method}: ${j.error.message}`)
      return j.result
    },
  }
}
