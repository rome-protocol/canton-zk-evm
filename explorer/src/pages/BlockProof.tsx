import { Info } from "../components/Info.tsx";
import type { ReactNode } from "react";
import type { ApiStatus, CantonSummary, CheckpointRef, Fact } from "../api.ts";
import { HashLink } from "../components/HashLink.tsx";
import { Icon } from "../components/Icon.tsx";
import { Item, Kv } from "../components/Kv.tsx";
import { count, dateTime, short } from "../format.ts";
import { Bad, Good } from "./BlockSides.tsx";
import { FIRST_ZISK_RELEASE, pinsAt } from "../pins.ts";
import "./block.css";

const PROOF_LENGTH = "This proof is not 1,344 bytes, so its facts cannot be read.";
/** A wrapped proof is four fields one after the other: the proof (768 bytes), the program key (32), the release root (32) and the public values (512). */
const PARTS = "proof 768, program key 32, release 32, public values 512";

/** One fact read from the proof, with the value that was read and whether it matches. The value is always shown. */
function FactRows({ label, fact, match, mismatch }: { label: string; fact: Fact; match: string; mismatch: ReactNode }) {
  return (
    <>
      <dt className="f-k">{label}</dt>
      <dd className="f-v">{fact.value === null ? <span className="muted">none in its public values</span> : <HashLink value={fact.value} />}</dd>
      <dd className="f-s">{fact.ok ? <Good>{match}</Good> : <Bad>{mismatch}</Bad>}</dd>
    </>
  );
}

/** The plain STARK is not in the record: only its SHA-256 is. Its facts (program key, release root, block hash) are read from the proof itself, by Verify, after the proof is fetched by that hash and checked against it. */
function StarkHash({ sha, plain = false, route }: { sha: string; plain?: boolean; /** The explorer serves the proof by its hash; with the route off there is nothing to link to. */ route: boolean }) {
  return (
    <>
      <span className="mono" title={sha}>{plain ? short(sha, 8, 6) : sha}</span>
      {route && <>{" "}<a className="muted small" href={`/api/proof/${sha}`} download={`${sha}.stark`}>download the proof</a></>}
    </>
  );
}
const STARK_NOTE = "The record holds this hash and not the proof. Verify downloads the proof by the hash, checks it against the hash, and reads its program key, release root and block hash from it.";

/** The release the block's key range is under, as the pins name it. */
const release = (pins: { zisk: string | undefined } | undefined) => (pins && pins.zisk === undefined ? "ZisK release not named by the pins" : `ZisK ${pins?.zisk ?? FIRST_ZISK_RELEASE}`);

/** The compact form of a transaction's page: the three facts as rows of the card, value and verdict on one line, with nothing around them. */
function CompactFacts({ c, pins, block, route }: { c: CantonSummary; pins: ReturnType<typeof pinsAt> | undefined; block: number; route: boolean }) {
  if (c.proofKind === "stark" && c.proofSha256) {
    return (
      <Kv wide label="The proof">
        <Item label="Kind">STARK <span className="muted">· plain, no wrap</span></Item>
        <Item label="SHA-256"><StarkHash sha={c.proofSha256} plain route={route} /></Item>
        <Item label="Facts"><span className="muted">read from the proof by Verify</span></Item>
      </Kv>
    );
  }
  if (!c.proof) return <div className="alert bad-alert flat facts-gap"><Icon name="cross" size={15} /><div>{PROOF_LENGTH}</div></div>;
  const { programVK, rootC, blockHash } = c.proof;
  const pin = (v: string | undefined) => <>does not match this explorer's pin{v && <> <span className="mono">{short(v)}</span></>}</>;
  const row = (label: string, fact: Fact, match: string, mismatch: ReactNode) => (
    <Item label={label}>{fact.value === null ? <span className="muted">none in its public values</span> : <HashLink value={fact.value} plain lead={8} tail={4} />} {fact.ok ? <Good>{match}</Good> : <Bad>{mismatch}</Bad>}</Item>
  );
  const red = !(programVK.ok && rootC.ok && blockHash.ok);
  return (
    <>
      <Kv wide label="Facts read from the proof">
        {row("Program key", programVK, "ours", pin(pins?.programVK))}
        {row("ZisK release", rootC, release(pins), pin(pins?.rootC))}
        {row("Block hash", blockHash, `block ${block}`, "not this block's hash")}
      </Kv>
      {red && <div className="facts-note small muted">The status word stays Final: Canton's confirmers checked the proof against their own pins when the block committed. A red fact means the proof differs from the pins this explorer was given.</div>}
    </>
  );
}

/**
 * The checkpoint line of a STARK block's facts: the checkpoint that covers it, or that none does yet. Nothing where checkpoints are not on (the pins name no fold key) and where the
 * server does not say (`checkpoint` undefined): a line that could never change would be noise.
 */
function CheckpointRow({ checkpoint, on }: { checkpoint: CheckpointRef | null | undefined; on: boolean }) {
  if (checkpoint === undefined || (checkpoint === null && !on)) return null;
  return (
    <>
      <dt className="f-k">Checkpoint</dt>
      <dd className="f-v wide2">{checkpoint ? <>Covered: blocks {checkpoint.first} to {checkpoint.last} ({checkpoint.count} blocks), recorded {dateTime(checkpoint.recordTime)}</> : <span className="muted">Not covered yet: the next checkpoint will hold it</span>}</dd>
    </>
  );
}

function ProofFacts({ c, pins, route, checkpoint, folds }: { c: CantonSummary; pins: ReturnType<typeof pinsAt> | undefined; route: boolean; checkpoint?: CheckpointRef | null; folds: boolean }) {
  if (c.proofKind === "stark" && c.proofSha256) {
    return (
      <>
        <dl className="facts" role="group" aria-label="The block's proof">
          <dt className="f-k">Kind</dt>
          <dd className="f-v wide2">STARK <span className="muted">· plain, no wrap</span></dd>
          <dt className="f-k">SHA-256</dt>
          <dd className="f-v wide2"><StarkHash sha={c.proofSha256} route={route} /></dd>
          {pins && (
            <>
              <dt className="f-k">Checked under</dt>
              <dd className="f-v"><HashLink value={pins.programVK} /></dd>
              <dd className="f-s muted">key from block {pins.fromBlock}</dd>
            </>
          )}
          <CheckpointRow checkpoint={checkpoint} on={folds} />
        </dl>
        <div className="facts-note small muted">{STARK_NOTE}</div>
      </>
    );
  }
  if (!c.proof) return <div className="alert bad-alert flat facts-gap"><Icon name="cross" size={15} /><div>{PROOF_LENGTH}</div></div>;
  const { programVK, rootC, blockHash } = c.proof;
  const pin = (v: string | undefined) => <>does not match this explorer's pin{v && <> <span className="mono">{short(v)}</span></>}</>;
  const red = !(programVK.ok && rootC.ok && blockHash.ok);
  return (
    <>
      <dl className={`facts${red ? " facts-bad" : ""}`} role="group" aria-label="Facts read from the proof">
        <FactRows label="Program key" fact={programVK} match="ours" mismatch={pin(pins?.programVK)} />
        <FactRows label="ZisK release" fact={rootC} match={release(pins)} mismatch={pin(pins?.rootC)} />
        <FactRows label="Block hash committed" fact={blockHash} match="this block" mismatch="not this block's hash" />
        {pins && (
          <>
            <dt className="f-k">Checked under</dt>
            <dd className="f-v"><HashLink value={pins.programVK} /></dd>
            <dd className="f-s muted">key from block {pins.fromBlock}</dd>
          </>
        )}
        <dt className="f-k">Proof</dt>
        <dd className="f-v wide2"><span className="num">{count(c.proofBytes ?? 0)} bytes</span>{c.proofBytes === 1344 && <span className="muted"> · {PARTS}</span>}</dd>
      </dl>
      {red && <div className="facts-note small muted">The status word stays Final: Canton's confirmers checked the proof against their own pins when the block committed. A red fact means the proof differs from the pins this explorer was given.</div>}
    </>
  );
}

/** "The proof": what the proof's own bytes say, next to this explorer's pins, with the in-browser check under it. */
export function ProofCard({ c, pins: all, block, children, compactFor, proofRoute = false, checkpoint }: { c: CantonSummary; pins: ApiStatus["pins"] | undefined; /** The checkpoint that covers the block, null when none does yet, undefined while it is not known (the block's detail has not come, or the server does not say). */ checkpoint?: CheckpointRef | null; /** `proofRoute` of /api/status: the cards link to the proof only when the explorer serves it. */ proofRoute?: boolean; /** The block's number: the key it is checked under is the one for this height. */ block: number; children: ReactNode; /** A transaction's page passes its block's number and gets the compact form. */ compactFor?: number }) {
  const compact = compactFor !== undefined;
  const pins = all && pinsAt(all, block);
  return (
    <section className={`card side canton proof${compact ? " compact" : ""}`} aria-labelledby="proof-h">
      <div className="side-h"><span className="side-l" id="proof-h">The proof</span>{compact ? <span className="muted small">{`of block ${compactFor}`}</span> : <Info about="the proof">Read from the proof's own bytes, compared with this explorer's pins{pins?.file && <>, from <span className="mono">{pins.file}</span></>}.</Info>}</div>
      {compact ? <CompactFacts c={c} pins={pins} block={compactFor} route={proofRoute} /> : <ProofFacts c={c} pins={pins} route={proofRoute} checkpoint={checkpoint} folds={(all?.foldKeys?.length ?? 0) > 0} />}
      <div className="proof-verify">{children}</div>
    </section>
  );
}
