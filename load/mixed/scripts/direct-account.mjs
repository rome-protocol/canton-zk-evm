// The vector file of the user account (accounts/direct/DirectAccount.yul): accounts/test/vectors/direct-account.json.
//   node scripts/direct-account.mjs --write   writes every field but `creation`, which accounts/check-frame-account.sh writes from the Yul
//   node scripts/direct-account.mjs --check   recomputes every field and fails on any difference (CI runs it in the job `load-frames`)
// The account's runtime is the last RUNTIME_LEN bytes of its creation code, with V (the verifier, 20 bytes) at byte V_OFFSET and KEY (keccak256 of the public key, 32 bytes) at byte KEY_OFFSET.
// The creation code of a level is `creation` followed by V, and an account's follows that with KEY. The standard deployer makes it from `salt (32 zero bytes) ++ creation code`.
// `transferGas` and `deployLimit` are measured in accounts/test/DirectAccount.t.sol, which fails if they are not what the file says (the node's test too).
import { readFileSync, writeFileSync } from "node:fs";
import { Transaction, concat, getBytes, getCreate2Address, hexlify, keccak256, toUtf8Bytes, ZeroHash } from "ethers";
import { ml_dsa65, ml_dsa87 } from "@noble/post-quantum/ml-dsa.js";

const FILE = new URL("../../../accounts/test/vectors/direct-account.json", import.meta.url);
const CONTRACTS = new URL("../../../network/standard-contracts/contracts.json", import.meta.url);
const LEVELS = {
  mldsa65: { alg: ml_dsa65, verifier: "0x0000000000000000000000000000000000007713" },
  mldsa87: { alg: ml_dsa87, verifier: "0x0000000000000000000000000000000000007714" },
};
const RUNTIME_LEN = 102, V_OFFSET = 61, KEY_OFFSET = 28;
const TRANSFER_GAS = 41, DEPLOY_LIMIT = 55564;
const SEED_LABELS = ["direct account seed 1", "direct account seed 2", "direct account seed 3"];

const patch = (bytes, at, value) => getBytes(concat([bytes.slice(0, at), value, bytes.slice(at + value.length)]));

/** The deployer's address, salt and runtime, from the standard contracts' file (the runtime is the creation code's payload after its prefix). */
function deployer() {
  const c = JSON.parse(readFileSync(CONTRACTS, "utf8")).contracts.find((x) => x.name === "create2-deployer");
  const runtime = hexlify(getBytes(Transaction.from(c.presignedTx).data).slice(c.runtimeStart));
  if (keccak256(runtime) !== c.runtimeCodeHash) throw new Error("the deployer's runtime is not the file's runtimeCodeHash");
  return { address: c.address, salt: ZeroHash, runtime, runtimeCodeHash: c.runtimeCodeHash };
}

/** Every field of the vector file but `creation`, from `creation`. */
function fields(creation) {
  const d = deployer();
  const runtime = getBytes(creation).slice(-RUNTIME_LEN);
  if (runtime[V_OFFSET - 1] !== 0x73 || runtime[KEY_OFFSET - 1] !== 0x7f) throw new Error("the runtime has no PUSH20 at byte 60 or no PUSH32 at byte 27");
  const levels = {}, level = {};
  for (const [name, { verifier }] of Object.entries(LEVELS)) {
    const template = hexlify(patch(patch(runtime, V_OFFSET, getBytes(verifier)), KEY_OFFSET, new Uint8Array(32)));
    levels[name] = { verifier, initcode: concat([creation, verifier]), template, keyOffset: KEY_OFFSET, templateHash: keccak256(template) };
    level[name] = levels[name];
  }
  const accounts = [];
  for (const label of SEED_LABELS) {
    const seed = keccak256(toUtf8Bytes(label));
    for (const [name, { alg }] of Object.entries(LEVELS)) {
      const publicKey = hexlify(alg.keygen(getBytes(seed)).publicKey);
      const keyHash = keccak256(publicKey);
      const initcode = concat([level[name].initcode, keyHash]);
      accounts.push({ level: name, seed, publicKey, keyHash, initcode, address: getCreate2Address(d.address, d.salt, keccak256(initcode)) });
    }
  }
  return { deployer: d, transferGas: TRANSFER_GAS, deployLimit: DEPLOY_LIMIT, levels, accounts };
}

const text = (creation) => JSON.stringify({
  about: "The user account's creation code (compiled from accounts/direct/DirectAccount.yul by accounts/check-frame-account.sh), and what follows from it, written by load/mixed/scripts/direct-account.mjs: the standard deployer, the template of each level (the runtime with its key field zeroed), and address vectors.",
  creation, ...fields(creation),
}, null, 2) + "\n";

const mode = process.argv[2];
const current = readFileSync(FILE, "utf8");
const creation = JSON.parse(current).creation;
if (mode === "--write") writeFileSync(FILE, text(creation));
else if (mode === "--check") {
  if (current !== text(creation)) throw new Error("accounts/test/vectors/direct-account.json is not what direct-account.mjs computes: run it with --write");
  console.log("direct account vectors: PASS");
} else throw new Error("usage: node scripts/direct-account.mjs --write | --check");
