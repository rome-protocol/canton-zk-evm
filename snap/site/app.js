// The install page of the Ostia Quantum Account Snap: add Ostia TestNet to MetaMask (a Snap cannot add a network), install the Snap, then open it from MetaMask's menu.
// The page never sees a key: the Snap's own home page in MetaMask does everything else.
import { CHAIN, findSnap, pickProvider, snapIdFromQuery, snapRequest } from "./lib.js";

const $ = (id) => document.getElementById(id);
const SNAP_ID = snapIdFromQuery(location.search);
const announced = [];
window.addEventListener("eip6963:announceProvider", (e) => announced.push(e.detail));
window.dispatchEvent(new Event("eip6963:requestProvider"));

let provider = null;
const request = (args) => provider.request(args);
const say = (id, text, warn = false) => { const el = $(id); el.textContent = text; el.className = warn ? "status warn" : "status"; };

async function refresh() {
  let snap = null;
  try { snap = findSnap(await request({ method: "wallet_getSnaps" }), SNAP_ID); } catch { /* not installed, or not asked yet */ }
  say("installed", snap ? `The Snap is installed (version ${snap.version}). Open MetaMask, then Snaps in its menu, then Ostia Quantum Account.` : "The Snap is not installed yet.");
}

async function detect() {
  await new Promise((r) => setTimeout(r, 300));
  provider = pickProvider(announced, window.ethereum);
  if (!provider) { say("wallet", "No MetaMask found. Install MetaMask in this browser, then reload.", true); return; }
  say("wallet", "MetaMask found.");
  $("addchain").disabled = $("install").disabled = false;
  await refresh();
}

$("addchain").onclick = async () => {
  try { await request({ method: "wallet_addEthereumChain", params: [CHAIN] }); say("chain", "Ostia TestNet is in MetaMask."); }
  catch (e) { say("chain", `The network was not added: ${e.message}`, true); }
};
$("install").onclick = async () => {
  try { await request({ method: "wallet_requestSnaps", params: snapRequest(SNAP_ID) }); await refresh(); }
  catch (e) { say("installed", `The Snap was not installed: ${e.message}`, true); }
};

detect();
