/** The addresses a node of this chain can serve a precompile at: 0x01 to 0x11 (reth's stock set), 0x12 to 0x14 (ML-DSA), 0x15 to 0x17 (SLH-DSA) and 0x100 (P256VERIFY). The Precompiles view of the Contracts page lists what a chain serves; this only says where a link goes. */
const AT = new Set([...Array.from({ length: 0x17 }, (_, i) => i + 1), 0x100]);

/** The place of a precompile's row in the Precompiles view of the Contracts page, or null for an address that is not a precompile's. */
export function precompilePath(address: string): string | null {
  const m = /^0x(0{37}[0-9a-f]{3}|0{38}[0-9a-f]{2})$/i.exec(address);
  return m && AT.has(parseInt(address.slice(2), 16)) ? `/contracts?view=precompiles#${address.toLowerCase()}` : null;
}
