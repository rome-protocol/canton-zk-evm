import { useEffect, useRef, useState } from "react";
import { getBlockRecord, type ApiStatus } from "../api.ts";
import { Icon } from "../components/Icon.tsx";
import { short } from "../format.ts";
import { keysAround, pinsAt } from "../pins.ts";
import { checkBlock, fetchVerifier, missingProofNote, parseAnswer, ProofNotHeld, type LoadedVerifier } from "../verify/verifier.ts";
import { formatTime } from "../verify/VerifyPanel.tsx";
import { moduleUrlFor } from "../verify/module-size.ts";

type State =
  | { kind: "idle" }
  | { kind: "running"; step: "record" | "proof" | "check" }
  | { kind: "passed"; ms: number }
  | { kind: "failed"; reason: string }
  | { kind: "otherBlock"; provenHash: string }
  | { kind: "error"; message: string }
  | { kind: "noProof"; soon: boolean; text: string };

const hex = (s: string) => s.replace(/^0x/i, "").toLowerCase();

/**
 * "Verify block N in your browser", on a transaction's page. The block's record is read when the button is pressed and not before: the page itself holds none of it: it reads the block's summary, which has no record hex.
 * The check is the one the confirmers run; a pass must commit to this block's own hash.
 */
export function TxVerify({ number, blockHash, pins, final, unindexed = false, proofBytes, load, finalAt = null, clock = () => Date.now(), proofRoute = false }: {
  number: number; blockHash: string; pins: ApiStatus["pins"]; final: boolean; /** Final on Canton, and the explorer has not read the record yet. */ unindexed?: boolean; proofBytes: number | null; load?: (module: "plonk" | "stark") => Promise<LoadedVerifier>;
  /** When the block became final (its record time, an ISO time), if the page knows it: it tells a proof on its way to the archive from one the archive does not hold. */ finalAt?: string | null; clock?: () => number;
  /** `proofRoute` of /api/status: a missing proof is the archive's delay or gap only when this explorer serves proofs. */ proofRoute?: boolean;
}) {
  const [state, setState] = useState<State>({ kind: "idle" });
  const run = useRef(0);
  useEffect(() => { run.current++; setState({ kind: "idle" }); }, [number, blockHash]);

  async function press() {
    const mine = ++run.current;
    setState({ kind: "running", step: "record" });
    try {
      const record = await getBlockRecord(number);
      if (run.current !== mine) return;
      // A STARK block's record holds the proof's hash and no proof bytes; a block with neither has no proof.
      if (record.proof === null && !record.proofSha256) { setState({ kind: "failed", reason: "the block's record holds no proof" }); return; }
      setState({ kind: "running", step: "check" });
      const key = pinsAt(pins, number);
      // The STARK module only for a block of a STARK range: any other block downloads the PLONK module, as it always did.
      const module = key.kind === "stark" ? "stark" : "plonk";
      const { verify } = await (load ?? ((m: "plonk" | "stark") => fetchVerifier(moduleUrlFor(m))))(module);
      if (run.current !== mine) return;
      const { line, ms } = await checkBlock(verify, { proofHex: record.proof ?? "", proofSha256: record.proofSha256 ?? null, headerHex: record.header, txsHex: record.txs }, { ...key, keys: keysAround(pins, number) }, {
        step: (step) => { if (run.current === mine) setState({ kind: "running", step }); },
      });
      const answer = parseAnswer(line);
      if (run.current !== mine) return;
      if (!answer.ok) setState({ kind: "failed", reason: answer.reason });
      else if (hex(answer.blockHash) !== hex(blockHash)) setState({ kind: "otherBlock", provenHash: answer.blockHash });
      else setState({ kind: "passed", ms });
    } catch (e) {
      if (e instanceof ProofNotHeld && proofRoute) { if (run.current === mine) setState({ kind: "noProof", ...missingProofNote(finalAt, clock()) }); return; }
      if (run.current === mine) setState({ kind: "error", message: e instanceof Error ? e.message : String(e) });
    }
  }

  const busy = state.kind === "running";
  return (
    <div className="txv">
      <div className="txv-row">
        <button type="button" className="btn primary" disabled={!final || busy} onClick={press}>
          <Icon name="check" size={13} /> {busy ? "Checking…" : state.kind === "idle" ? `Verify block ${number} in your browser` : state.kind === "noProof" ? "Try again" : "Run again"}
        </button>
        <span className="muted small">{!final ? (unindexed ? "opens once the explorer has read the record" : "opens once the block is final on Canton") : proofBytes !== null ? `${proofBytes.toLocaleString("en-US")}-byte proof` : ""}</span>
      </div>
      {state.kind === "running" && <p className="small muted" role="status">{state.step === "record" ? "Reading the block's record…" : state.step === "proof" ? "Downloading the block's proof…" : "Running the check in your browser…"}</p>}
      {state.kind === "passed" && <p className="small fact-ok" role="status"><Icon name="check" size={13} />Passed. The proof, header and transactions of block {number} check out, and the proof commits to this block's hash. Ran in your browser in {formatTime(state.ms)}.</p>}
      {state.kind === "failed" && <p className="small fact-bad" role="status"><Icon name="cross" size={13} />Failed: {state.reason}.</p>}
      {state.kind === "otherBlock" && <p className="small fact-bad" role="status"><Icon name="cross" size={13} />The check passed, but the proof is for block <span className="mono">{short(state.provenHash)}</span>, not for this block.</p>}
      {state.kind === "noProof" && (state.soon ? <p className="small muted" role="status">{state.text}</p> : <p className="small fact-bad" role="status"><Icon name="cross" size={13} />{state.text}</p>)}
      {state.kind === "error" && <p className="small fact-bad" role="status"><Icon name="cross" size={13} />Could not run the check here: {state.message}</p>}
    </div>
  );
}
