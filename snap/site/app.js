// The companion page of the Ostia PQ Snap: connect MetaMask Flask, install the local Snap, create or import the account, show its address and tROME balance.
// The page never sees a seed or the 24 words: the Snap shows them, and asks for them, in its own MetaMask windows.
import { CHAIN, FAUCET_URL, FLASK_PINNED, SNAP_ID, accountState, flaskSendSupport, formatTrome, keyringRequest, pickProvider } from "./lib.js";

const $ = (id) => document.getElementById(id);
const announced = [];
window.addEventListener("eip6963:announceProvider", (e) => announced.push(e.detail));
window.dispatchEvent(new Event("eip6963:requestProvider"));

let provider = null;
const say = (text, warn = false) => { const m = $("message"); m.textContent = text; m.className = warn ? "status warn" : "status"; };
const request = (args) => provider.request(args);
const invoke = (method, params) => request(keyringRequest(method, params));
$("faucet").href = FAUCET_URL;

async function rpc(method, params) {
  const res = await fetch(CHAIN.rpcUrls[0], { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
  const body = await res.json();
  if (body.error) throw new Error(body.error.message);
  return body.result;
}

async function detect() {
  await new Promise((r) => setTimeout(r, 300));
  provider = pickProvider(announced, window.ethereum);
  const w = $("wallet");
  if (!provider) { w.textContent = "No MetaMask found. Install MetaMask Flask (the developer build) in a browser profile of its own."; w.className = "status warn"; return; }
  let version = "";
  try { version = await request({ method: "web3_clientVersion" }); } catch { /* an older build: treat as not Flask */ }
  const flask = /flask/i.test(version);
  const removed = flask && flaskSendSupport(version) === "removed";
  w.textContent = !flask ? "This MetaMask is not Flask. A local Snap that manages accounts installs in Flask only; install it in a profile of its own."
    : removed ? `MetaMask Flask ${version.replace(/^MetaMask\/v?/, "")} found. You can create and import the account, but this Flask cannot send from it: MetaMask removed its UserOperation support in 13.59 (metamask-extension #43871), so a send from the Swap never reaches the Snap. Use Flask ${FLASK_PINNED} (the release zip, loaded unpacked).`
    : "MetaMask Flask found.";
  w.className = flask && !removed ? "status" : "status warn";
  await refresh();
}

async function installedSnap() {
  try { return Object.values(await request({ method: "wallet_getSnaps" })).find((s) => s.id === SNAP_ID) ?? null; } catch { return null; }
}

async function refresh() {
  const snap = await installedSnap();
  $("installed").textContent = snap ? `The Snap is installed (version ${snap.version}).` : "The Snap is not installed yet. Start it first: npm run build, then npm run serve, in the snap folder.";
  $("create").disabled = $("import").disabled = !snap;
  if (!snap) { $("accounts").replaceChildren(); return; }
  let accounts = [];
  try { accounts = await invoke("keyring_listAccounts"); } catch (e) { say(`Could not list the accounts: ${e.message}`, true); }
  const items = [];
  for (const a of accounts) {
    const li = document.createElement("li");
    const addr = document.createElement("div"); addr.className = "addr"; addr.textContent = a.address;
    const line = document.createElement("div"); line.className = "status";
    li.append(addr, line);
    items.push(li);
    try {
      const [balance, code] = await Promise.all([rpc("eth_getBalance", [a.address, "latest"]).then(BigInt), rpc("eth_getCode", [a.address, "latest"])]);
      line.textContent = `${formatTrome(balance)} tROME. ${accountState({ balance, hasCode: code !== "0x" })}`;
    } catch (e) { line.textContent = `The balance could not be read: ${e.message}`; line.className = "status warn"; }
  }
  $("accounts").replaceChildren(...items);
}

$("install").onclick = async () => {
  try { await request({ method: "wallet_requestSnaps", params: { [SNAP_ID]: {} } }); say("The Snap is installed."); await refresh(); }
  catch (e) { say(`The Snap was not installed: ${e.message}`, true); }
};
$("addchain").onclick = async () => {
  try { await request({ method: "wallet_addEthereumChain", params: [CHAIN] }); say("Ostia TestNet is in MetaMask."); }
  catch (e) { say(`The network was not added: ${e.message}`, true); }
};
const make = (mode) => async () => {
  say(mode === "create" ? "Approve the 24 words in the MetaMask window." : "Type the 24 words in the MetaMask window.");
  try { const a = await invoke("keyring_createAccount", { options: { mode } }); say(`Account ${a.address} is in MetaMask. Send it some tROME for gas.`); await refresh(); }
  catch (e) { say(`No account was made: ${e.message}`, true); }
};
$("create").onclick = make("create");
$("import").onclick = make("import");

detect();
