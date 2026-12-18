// Loads the WebAssembly leanSPHINCS (160-bit) signer (snap/leansphincs/) and gives it a typed face. Nothing in the Snap imports it yet.
// A Signer is one key's state: the kept top tree, in the module's memory. Its serialized form is the 32-byte seed it was made from, and
// restoring it is `keygen(seed)`. Signing does not change it. The 40-byte message (the EIP-8141 signing hash) is signed as given.

export interface Signer {
  /** The 40-byte public key. */
  readonly publicKey: Uint8Array;
  /** The 6,772-byte signature of the 40-byte message. Throws after `free`. */
  sign(message: Uint8Array): Uint8Array;
  /** Gives the key's memory back; the module wipes its seed (best effort). */
  free(): void;
}

export interface LeanSphincs {
  /** The most signing requests a key may take, read from the module (`SIGNATURE_LIMIT` at the pinned leanVM). It counts requests, so a repeat counts; the module does not count them. */
  readonly signatureLimit: number;
  /** Throws a RangeError unless `seed` is 32 bytes. */
  keygen(seed: Uint8Array): Signer;
  /** False for anything that is not a 40-byte public key, a 40-byte message and a 6,772-byte signature that verify. */
  verify(publicKey: Uint8Array, message: Uint8Array, signature: Uint8Array): boolean;
}

const SEED = 32, PUBLIC_KEY = 40, MESSAGE = 40, SIGNATURE = 6772;

interface Exports {
  memory: WebAssembly.Memory;
  alloc(len: number): number;
  dealloc(ptr: number, len: number): void;
  keygen(seed: number, publicKeyOut: number): number;
  sign(key: number, message: number, signatureOut: number): void;
  verify(publicKey: number, message: number, signature: number): number;
  free_key(key: number): void;
  signature_limit(): bigint;
}

/** Loads the module from its bytes. */
export async function loadLeanSphincs(wasm: BufferSource): Promise<LeanSphincs> {
  const x = (await WebAssembly.instantiate(wasm, {})).instance.exports as unknown as Exports;
  if (!(x.memory instanceof WebAssembly.Memory) || typeof x.keygen !== "function" || typeof x.sign !== "function" || typeof x.verify !== "function") throw new Error("This is not the leanSPHINCS module.");

  const size = (what: string, a: Uint8Array, len: number) => { if (a.length !== len) throw new RangeError(`${what} must be ${len} bytes, not ${a.length}.`); };
  /** Copies each input into the module's memory, with room for an output of `outLen` bytes (0 for none); `run` gets the pointers, inputs first. Returns what `run` returns and the output. The memory may grow while the module runs, so each view is taken after the call. */
  const call = <T>(inputs: Uint8Array[], outLen: number, run: (at: number[]) => T): [T, Uint8Array] => {
    const lens = [...inputs.map((a) => a.length), outLen];
    const at = lens.map((n) => x.alloc(n));
    try {
      inputs.forEach((a, i) => new Uint8Array(x.memory.buffer).set(a, at[i]!));
      const result = run(at);
      return [result, new Uint8Array(x.memory.buffer, at[inputs.length]!, outLen).slice()];
    } finally {
      // The seed is the one secret that goes in: wipe every buffer before it is given back.
      at.forEach((p, i) => { new Uint8Array(x.memory.buffer, p, lens[i]!).fill(0); x.dealloc(p, lens[i]!); });
    }
  };

  return {
    signatureLimit: Number(x.signature_limit()),
    keygen(seed) {
      size("A seed", seed, SEED);
      const [handle, publicKey] = call([seed], PUBLIC_KEY, ([s, pk]) => x.keygen(s!, pk!));
      let key: number | undefined = handle;
      return {
        publicKey,
        sign(message) {
          size("A message", message, MESSAGE);
          if (key === undefined) throw new Error("This signer has been freed.");
          return call([message], SIGNATURE, ([m, sig]) => x.sign(key!, m!, sig!))[1];
        },
        free() {
          if (key !== undefined) x.free_key(key);
          key = undefined;
        },
      };
    },
    verify(publicKey, message, signature) {
      if (publicKey.length !== PUBLIC_KEY || message.length !== MESSAGE || signature.length !== SIGNATURE) return false;
      return call([publicKey, message, signature], 0, ([pk, m, sig]) => x.verify(pk!, m!, sig!))[0] === 1;
    },
  };
}
