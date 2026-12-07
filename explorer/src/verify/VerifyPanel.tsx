import { useEffect, useRef, useState } from "react";
import "./VerifyPanel.css";
import { Info } from "../components/Info.tsx";
import { checkBlock, checkCheckpoint, fetchVerifier, missingProofNote, ProofNotHeld, parseAnswer, parseFoldAnswer, type BlockFields, type BlockPins, type CheckpointFields, type LoadedVerifier } from "./verifier.ts";
import { getCheckpoint, type CheckpointRef } from "../api.ts";
import { STARK_MODULE_URL } from "./module-size.ts";

/** The pins as /api/status gives them, with the file they came from. For a block of a STARK range they also carry its kind and the key ranges around it (`pinsAt` and `keysAround`). */
export type PinsWithFile = BlockPins & { file: string };

export interface VerifyPanelProps {
  /** The block record's proof (or, for a STARK block, the proof's SHA-256), header and transactions, as /api/block gives them. Null when the block has no record yet. */
  block: BlockFields | null;
  /** The block's hash as reth gives it. A pass must commit to this hash. */
  blockHash: string;
  /** This explorer's pins and the file they came from, from /api/status. */
  pins: PinsWithFile;
  /** True while the block is being proven. The panel is greyed and does nothing. */
  proving: boolean;
  /** Where the PLONK check's .wasm file is served from. It is fetched on the first press of Verify, and not before. */
  moduleUrl: string;
  /** Where the STARK check's file is served from; it is fetched, instead of the PLONK file, only for a block of a STARK range. */
  starkModuleUrl?: string;
  /** The size in bytes of the file the press will download (the STARK file for a block of a STARK range), if the page knows it, to say before the press what the download is. */
  moduleSize?: number;
  /** Downloads and loads the check, the STARK module or the PLONK one. The default fetches `starkModuleUrl` or `moduleUrl`. */
  load?: (module: "plonk" | "stark") => Promise<LoadedVerifier>;
  /** The clock the check is timed by, in milliseconds. The default is the browser's `performance.now`. */
  now?: () => number;
  /** Fetches a STARK block's proof by its hash. The default downloads it from this explorer's `/api/proof/<sha256>`. */
  fetchProof?: (sha256: string) => Promise<Uint8Array>;
  /** When the block became final on Canton (its record time, an ISO time), if the page knows it: it tells a block whose proof is still on its way to the archive from one the archive does not hold. */
  finalAt?: string | null;
  /** The wall clock in milliseconds, for that comparison. The default is `Date.now`. */
  clock?: () => number;
  /** `proofRoute` of /api/status: the explorer serves proofs from the public archive. Only then is a 404 for the proof the archive's delay or gap; on an explorer that does not serve proofs, the 404 stays the plain "does not hold this block's proof" failure. */
  proofRoute?: boolean;
  /**
   * The checkpoint that covers the block, when one does: once the block's own check has passed, the folded proof of its window is checked too. `foldRoot` is the fold key this
   * explorer's pins name for the window (null when they name none: the checkpoint is then not checked here).
   */
  checkpoint?: { ref: CheckpointRef; foldRoot: string | null } | null;
  /** Downloads the checkpoint's folded proof and the hashes of its window. The default reads this explorer's `/api/checkpoints/{first}`. */
  fetchCheckpoint?: (first: number) => Promise<CheckpointFields>;
}

/** What the checkpoint's own check came to, shown beside the block's pass. */
type Fold =
  | { kind: "ok"; ms: number; first: number; last: number; count: number; foldRoot: string }
  | { kind: "failed"; reason: string }
  | { kind: "unchecked"; reason: string };

type State =
  | { kind: "idle" }
  | { kind: "running"; step?: "proof" | "check" | "checkpoint" }
  | { kind: "passed"; ms: number; txCount: number; blockHash: string; fold: Fold | null }
  | { kind: "failed"; ms: number; reason: string }
  | { kind: "otherBlock"; ms: number; provenHash: string }
  | { kind: "error"; message: string }
  | { kind: "noProof"; soon: boolean; text: string };

const hex = (s: string) => s.replace(/^0x/i, "").toLowerCase();
/** The page moved to another block while the check was going: it stops without a word. */
class Stale extends Error {}
const short = (s: string) => { const h = hex(s); return h.length > 12 ? `0x${h.slice(0, 4)}…${h.slice(-4)}` : `0x${h}`; };

/** "12 ms" under a second, "1.3 s" after. */
export function formatTime(ms: number): string {
  if (ms < 0.5) return "under 1 ms";
  if (ms < 999.5) return `${Math.round(ms)} ms`;
  return `${(ms / 1000).toFixed(1)} s`;
}

/** "170 KB" (1,000 bytes to the KB), "2.5 MB" from a million up. */
export function formatSize(bytes: number): string {
  if (bytes >= 1_000_000) return `${(bytes / 1_000_000).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(bytes / 1000))} KB`;
}

const Tick = ({ size }: { size: number }) => (
  <svg className="ic" width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M3 8.4l3.1 3.1L13 4.6" /></svg>
);
const Cross = ({ size }: { size: number }) => (
  <svg className="ic" width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg>
);

/**
 * Lets the browser draw "Checking…" before the check, which holds the page while it runs: waits for the next frame, then one turn of
 * the event loop. A tab that is hidden draws no frames, so the wait for the frame is cut off after a short time.
 */
const paint = () => new Promise<void>((resolve) => {
  const later = () => setTimeout(resolve, 0);
  if (typeof requestAnimationFrame !== "function") return later();
  let done = false;
  const next = () => { if (!done) { done = true; later(); } };
  requestAnimationFrame(next);
  setTimeout(next, 100);
});

/** The checkpoint's result under the block's: the folded proof covers this block's hash under the pinned fold key, or why it was not shown to. */
function CheckpointResult({ fold }: { fold: Fold | null }) {
  if (fold === null) return null;
  if (fold.kind === "ok") {
    return (
      <p className="v-fold"><Tick size={13} /> The checkpoint of blocks {fold.first} to {fold.last} covers this block: one folded proof verifies under the fold key <span className="mono">{short(fold.foldRoot)}</span> (this explorer's pin) and commits to the hashes of its {fold.count} blocks, this block's among them. <span className="muted small">Ran in your browser in {formatTime(fold.ms)}.</span></p>
    );
  }
  if (fold.kind === "failed") return <div className="v-res bad-res" role="status"><Cross size={16} /><b>The checkpoint's check failed: {fold.reason}.</b></div>;
  return <p className="small muted">{fold.reason}</p>;
}

function transactions(n: number): string {
  if (n === 0) return "the header is that block's, and it holds no transactions.";
  return `the header and the ${n === 1 ? "1 transaction" : `${n} transactions`} are that block's.`;
}

/**
 * The "Verify this block in your browser" card. It runs the check the confirmers' sidecars run, on the record's proof, header and
 * transactions, and shows pass or fail with the check's own reason and how long it took here.
 */
export function VerifyPanel({ block, blockHash, pins, proving, moduleUrl, starkModuleUrl = STARK_MODULE_URL, moduleSize, load, now = () => performance.now(), fetchProof, finalAt = null, clock = () => Date.now(), proofRoute = false, checkpoint = null, fetchCheckpoint = getCheckpoint }: VerifyPanelProps) {
  const [state, setState] = useState<State>({ kind: "idle" });
  // The check is downloaded once per panel. A failed download is dropped so that the next press tries again.
  const loaded = useRef<Record<"plonk" | "stark", Promise<LoadedVerifier> | null>>({ plonk: null, stark: null });
  // Which block the last press was for: an answer that arrives after the page moved to another block is dropped.
  const run = useRef(0);
  const loadModule = load ?? ((module: "plonk" | "stark") => fetchVerifier(module === "stark" ? starkModuleUrl : moduleUrl));

  // The checkpoint can arrive after the press (the block's detail comes late, or a checkpoint lands while the page is open): it is read when the block's check has passed, and a change of it never resets a press.
  const latest = useRef(checkpoint);
  latest.current = checkpoint;
  useEffect(() => { run.current++; setState({ kind: "idle" }); }, [blockHash, block?.proofHex, block?.proofSha256, block?.headerHex, block?.txsHex]);
  const stark = block?.proofSha256 != null;

  const greyed = proving || block === null;
  const pinLine = (
    <>This explorer's pins: program <span className="mono">{short(pins.programVK)}</span> and ZisK release <span className="mono">{short(pins.rootC)}</span>, from <span className="mono">{pins.file}</span>.</>
  );
  const notChecked = "Not checked here: the Daml legs, the head and gas-cap checks Daml makes, and that Canton committed the block. The proof, header, transactions, pins and the check's code all come from this explorer.";

  if (greyed) {
    return (
      <section className="card verify muted-card">
        <div className="v-h"><h3>Verify this block in your browser</h3><button type="button" className="btn" disabled>Verify</button></div>
        <p className="muted">Verify works on the block record, so it opens once this block is final on Canton.</p>
      </section>
    );
  }

  async function press() {
    if (!block) return;
    const mine = ++run.current;
    setState({ kind: "running" });
    try {
      // A block of a STARK range needs the module with the STARK check in it; any other block, the PLONK module, which is the download it always was.
      const module = pins.kind === "stark" ? "stark" : "plonk";
      loaded.current[module] ??= loadModule(module);
      const { verify } = await loaded.current[module]!.catch((e: unknown) => { loaded.current[module] = null; throw e; });
      const { line, ms } = await checkBlock(verify, block, pins, {
        now, fetchProof,
        beforeCheck: async () => { await paint(); if (run.current !== mine) throw new Stale(); },
        step: (step) => { if (run.current === mine) setState({ kind: "running", step }); },
      });
      const answer = parseAnswer(line);
      if (run.current !== mine) return;
      if (!answer.ok) setState({ kind: "failed", ms, reason: answer.reason });
      else if (hex(answer.blockHash) !== hex(blockHash)) setState({ kind: "otherBlock", ms, provenHash: answer.blockHash });
      else {
        // The block's own check passed. The checkpoint that covers it is checked after, and only then: its result stands beside the block's and never changes it.
        const cover = latest.current;
        const fold = cover ? await foldOf(verify, cover, mine) : null;
        if (run.current !== mine) return;
        setState({ kind: "passed", ms, txCount: Number(answer.txCount), blockHash: answer.blockHash, fold });
      }
    } catch (e) {
      if (e instanceof Stale) return;
      if (e instanceof ProofNotHeld && proofRoute) { if (run.current === mine) setState({ kind: "noProof", ...missingProofNote(finalAt, clock()) }); return; }
      if (run.current === mine) setState({ kind: "error", message: e instanceof Error ? e.message : String(e) });
    }
  }

  /** The checkpoint's check, after the block's: the folded proof and the window's hashes are downloaded and the module's fold check runs under the pins' keys. A refusal or an error is a result here, not a failure of the block's. */
  async function foldOf(verify: LoadedVerifier["verify"], cover: NonNullable<VerifyPanelProps["checkpoint"]>, mine: number): Promise<Fold> {
    if (cover.foldRoot === null) return { kind: "unchecked", reason: "This explorer's pins have no fold key for these blocks, so the checkpoint is not checked here." };
    try {
      setState({ kind: "running", step: "checkpoint" });
      const cp = await fetchCheckpoint(cover.ref.first);
      if (run.current !== mine) throw new Stale();
      if (!cp.hashes.some((h) => hex(h) === hex(blockHash))) return { kind: "failed", reason: "this block's hash is not among the hashes of its window" };
      const { line, ms } = await checkCheckpoint(verify, cp, pins, cover.foldRoot, { now, beforeCheck: async () => { setState({ kind: "running", step: "check" }); await paint(); if (run.current !== mine) throw new Stale(); } });
      const answer = parseFoldAnswer(line);
      if (!answer.ok) return { kind: "failed", reason: answer.reason };
      if (answer.first !== cp.first || answer.count !== cp.count) return { kind: "failed", reason: "the check answered for another window" };
      return { kind: "ok", ms, first: cp.first, last: cp.last, count: cp.count, foldRoot: answer.foldRoot };
    } catch (e) {
      if (e instanceof Stale) throw e;
      return { kind: "unchecked", reason: `The checkpoint could not be checked: ${e instanceof Error ? e.message : String(e)}` };
    }
  }

  const button = (label: string, primary: boolean) => (
    <button type="button" className={primary ? "btn primary" : "btn"} onClick={press}>{label}</button>
  );
  const timing = (s: { ms: number }) => <span className="muted small">Ran in your browser in {formatTime(s.ms)}.</span>;

  if (state.kind === "running") {
    return (
      <section className="card verify" aria-busy="true">
        <div className="v-h"><h3>Verify this block in your browser</h3><button type="button" className="btn" disabled>Checking…</button></div>
        <div className="v-run" role="status"><span className="spinner" aria-hidden="true" />{state.step === "proof" ? "Downloading the block's proof…" : state.step === "checkpoint" ? "Downloading the checkpoint…" : "Running the check in your browser…"}</div>
      </section>
    );
  }

  if (state.kind === "passed") {
    return (
      <section className="card verify v-pass">
        <div className="v-h"><h3>Verify this block in your browser</h3>{button("Run again", false)}</div>
        <div className="v-res ok-res" role="status"><Tick size={16} /><b>Passed.</b>{timing(state)}</div>
        <p>Canton's confirmers ran this check before the commit. It just ran again here, in your browser, on the same proof, header and transactions:</p>
        <ul className="v-list">
          {stark && <li><Tick size={13} />the proof you downloaded is the one the record names: its SHA-256, worked out here, is <span className="mono">{short(block!.proofSha256!)}</span>;</li>}
          <li><Tick size={13} />the proof verifies under the program key below;</li>
          <li><Tick size={13} />program <span className="mono">{short(pins.programVK)}</span> and ZisK release <span className="mono">{short(pins.rootC)}</span> made it (this explorer's pins, from <span className="mono">{pins.file}</span>);</li>
          <li><Tick size={13} />it commits to block hash <span className="mono">{short(state.blockHash)}</span>, which is this block;</li>
          <li><Tick size={13} />{transactions(state.txCount)}</li>
        </ul>
        <CheckpointResult fold={state.fold} />
        {state.fold === null && checkpoint && <p className="small muted">A checkpoint now covers this block: Run again checks it too.</p>}
        <p className="small muted">{notChecked}</p>
      </section>
    );
  }

  if (state.kind === "failed") {
    return (
      <section className="card verify v-fail">
        <div className="v-h"><h3>Verify this block in your browser</h3>{button("Run again", false)}</div>
        <div className="v-res bad-res" role="status"><Cross size={16} /><b>Failed: {state.reason}.</b>{timing(state)}</div>
        <p>That is the check's own answer. It stops at the first thing that does not hold. It ran on the proof, header and transactions of this block's record, with this explorer's pins.</p>
        <p className="small muted">{pinLine} {notChecked}</p>
      </section>
    );
  }

  if (state.kind === "otherBlock") {
    // The check itself passed. It is this page's own comparison of the hash it commits to with the block's hash that does not hold.
    return (
      <section className="card verify v-fail">
        <div className="v-h"><h3>Verify this block in your browser</h3>{button("Run again", false)}</div>
        <div className="v-res bad-res" role="status"><Cross size={16} /><b>The check passed, but the proof is for block <span className="mono">{short(state.provenHash)}</span>, not this block (<span className="mono">{short(blockHash)}</span>).</b>{timing(state)}</div>
        <p>The proof, header and transactions hold together, but they belong to another block, so they say nothing about this one.</p>
        <dl className="v-facts">
          <dt>The proof is for</dt><dd className="mono">0x{hex(state.provenHash)}</dd>
          <dt>This block is</dt><dd className="mono">0x{hex(blockHash)}</dd>
        </dl>
        <p className="small muted">{pinLine} {notChecked}</p>
      </section>
    );
  }

  if (state.kind === "noProof" && state.soon) {
    // Not a fault: a proof reaches the public archive a few minutes after the block is final.
    return (
      <section className="card verify">
        <div className="v-h"><h3>Verify this block in your browser</h3>{button("Try again", true)}</div>
        <div className="v-res wait-res" role="status"><b>{state.text}</b></div>
        <p className="small muted">The check did not run. Nothing is wrong with this block.</p>
      </section>
    );
  }

  if (state.kind === "noProof") {
    return (
      <section className="card verify v-fail">
        <div className="v-h"><h3>Verify this block in your browser</h3>{button("Try again", false)}</div>
        <div className="v-res bad-res" role="status"><Cross size={16} /><b>{state.text}</b></div>
        <p>The check did not run, so nothing was found about this block's proof either way.</p>
      </section>
    );
  }

  if (state.kind === "error") {
    return (
      <section className="card verify v-fail">
        <div className="v-h"><h3>Verify this block in your browser</h3>{button("Try again", false)}</div>
        <div className="v-res bad-res" role="status"><Cross size={16} /><b>Could not run the check here: {state.message}</b></div>
        <p>The check did not run, so nothing was found about this block's proof either way.</p>
      </section>
    );
  }

  return (
    <section className="card verify">
      <div className="v-h"><span className="v-t"><h3>Verify this block in your browser</h3><Info about="Verify">Canton's confirmers checked this block's proof before it committed. Verify runs the same check again, here, on your own machine, on the proof, header and transactions this block's record holds.</Info></span>{button("Verify", true)}</div>
      <p>The same check Canton's confirmers ran, on your own machine.</p>
      <p className="small muted">{pinLine} The check downloads once{moduleSize !== undefined && <>, about {formatSize(moduleSize)},</>} when you press Verify{stark && <>, with the block's proof (about 400 KB), which is fetched by the hash the record holds and checked against it</>}{checkpoint && checkpoint.foldRoot !== null && <>, and the checkpoint's folded proof (about {formatSize(checkpoint.ref.proofBytes)}) that covers it</>}.</p>
    </section>
  );
}
