import { useState } from "react";
import { Link } from "react-router-dom";
import type { UseQueryResult } from "@tanstack/react-query";
import type { SignatureOperation, SignatureProof, TxSignature } from "../api.ts";
import { CardHead } from "../components/Cards.tsx";
import { CopyButton, HashLink } from "../components/HashLink.tsx";
import { Icon } from "../components/Icon.tsx";
import { Item, Kv } from "../components/Kv.tsx";
import { count } from "../format.ts";
import "./signature.css";

type Sig = UseQueryResult<TxSignature>;

/** The plain answer of "is it quantum-safe?" in a word, as the Quantum Safe page gives it; the dot only helps. */
function Word({ yes, children }: { yes: boolean | null; children?: string }) {
  const word = yes === null ? "unknown" : yes ? "yes" : "no";
  return <span className={`sd ${yes ? "ok" : "warn"}`} data-quantum-safe={word}><i />{children ?? (yes === null ? "not known yet" : yes ? "Yes" : "No")}</span>;
}

const ECDSA_WHY = "A large enough quantum computer could forge ECDSA signatures, so this signature is not post-quantum.";

const FRAME_WHY = "A frame transaction has no ECDSA signature of its own: it is approved by its sender's code, and a proof frame to a protocol verifier puts a signature check in front of it.";

/**
 * The line near the top of a transaction: whether it carries a quantum-safe signature. A transaction's own signature is always ECDSA; it carries a quantum-safe one when an operation inside a bundle it sends is
 * signed by a Quantum Safe account, and then the line says that the bundle itself was sent with an ordinary key. A frame transaction has no ECDSA signature: it carries one when a proof frame over its own hash succeeded.
 */
export function SignatureLine({ q }: { q: Sig }) {
  const d = q.data;
  return (
    <p className="sig-line" data-state={d ? "read" : q.isError ? "failed" : "reading"}>
      <span className="muted">Post-quantum signature:</span>{" "}
      {d ? <b><Word yes={d.quantumSafe} /></b> : q.isError ? <span className="muted">cannot be read right now</span> : <span className="muted" aria-busy="true">reading…</span>}
      {d?.proofs && <span className="muted"> {d.quantumSafe ? "A proof frame in this transaction is a post-quantum signature over its own hash, and the frame succeeded." : d.quantumSafe === null ? "The transaction has no receipt yet, so the explorer cannot say." : "No proof frame over this transaction's own hash succeeded."} A frame transaction has no ECDSA signature. <a href="#signature">Signature</a></span>}
      {!d?.proofs && d?.quantumSafe && <span className="muted"> An operation in this transaction is signed with ML-DSA-65. The transaction itself was submitted by the bundler with an ordinary key (ECDSA). <a href="#signature">Signature</a></span>}
      {d && !d.proofs && d.quantumSafe === null && <span className="muted"> The explorer has not counted every account in this bundle yet, so it cannot say. The transaction itself is signed with ECDSA, which a large quantum computer could break. <a href="#signature">Signature</a></span>}
      {d && !d.proofs && d.quantumSafe === false && <span className="muted"> {d.bundle ? `${!d.bundle.truncated && d.bundle.operations.every((o) => o.quantumAccount === false) ? "No operation in this bundle is from a quantum account" : "No operation in this bundle carries an ML-DSA-65 signature"}. ` : ""}The transaction is signed with ECDSA, which a large quantum computer could break. <a href="#signature">Signature</a></span>}
    </p>
  );
}

const CLIP = 74;

/** A long hex value cut to its start, with a button to read it all and one to copy it. */
function Hex({ value, label }: { value: string; label: string }) {
  const [all, setAll] = useState(false);
  const long = value.length > CLIP;
  return (
    <div className="sig-hex">
      <div className="mono small wrap clip" data-hex={label}>{all || !long ? value : `${value.slice(0, CLIP)}…`}</div>
      <div className="sig-hex-btns">
        {long && <button type="button" className="more" onClick={() => setAll(!all)}>{all ? "Show less" : "Show all"} <Icon name={all ? "up" : "down"} size={12} /></button>}
        <CopyButton value={value} label={`Copy the ${label}`} />
      </div>
    </div>
  );
}

/** What the receipt says of a frame: 1 it succeeded, 0 it failed, 2 it was skipped (an atomic batch stopped before it). */
const Outcome = ({ status }: { status: number | null }) =>
  status === 1 ? <span className="fact-ok"><Icon name="check" size={13} />Succeeded</span> : status === 0 ? <span className="fact-bad"><Icon name="cross" size={13} />Failed</span>
    : status === 2 ? <span className="muted">Skipped</span> : <span className="muted">not known</span>;

function Proof({ p, n, of }: { p: SignatureProof; n: number; of: number }) {
  return (
    <div className="sig-op" role="group" aria-label={`Proof ${n} of ${of}`}>
      <h4>Proof {n} <span className="muted">of {count(of)} · frame {p.frame + 1}</span></h4>
      <Kv wide>
        <Item label="Signature scheme"><b>{p.scheme}</b> <span className="muted">({p.scheme.startsWith("SLH-DSA") ? "FIPS 205" : "FIPS 204"})</span> <Word yes /></Item>
        <Item label="Verifier"><HashLink value={p.verifier} to={`/address/${p.verifier}`} /> <span className="muted small">the protocol verifier of {p.scheme}</span></Item>
        <Item label="Public key size"><span className="num">{count(p.publicKeyBytes)}</span> bytes</Item>
        <Item label="Public key"><Hex value={p.publicKey} label="public key" /></Item>
        <Item label="Signature size"><span className="num">{count(p.signatureBytes)}</span> bytes</Item>
        <Item label="Signature"><Hex value={p.signature} label="signature" /></Item>
        <Item label="Signed hash"><HashLink value={p.signedHash} full /> <span className="muted small">what the signature is over</span></Item>
        <Item label="Frame result"><Outcome status={p.status} /></Item>
      </Kv>
    </div>
  );
}

function Account({ o }: { o: SignatureOperation }) {
  if (o.quantumAccount === true) return <><Word yes>Yes</Word>{o.createdHere && <span className="muted"> made by this transaction</span>}</>;
  if (o.quantumAccount === false) return <><Word yes={false}>No</Word> <span className="muted">the account factory did not make it</span></>;
  return <span className="muted">not counted yet: the explorer has not read this block's accounts</span>;
}

function Checked({ o, validator }: { o: SignatureOperation; validator: string }) {
  if (!o.checkedOnChain) return <span className="muted">No. The EntryPoint wrote no event for this operation: the transaction is not in a block yet, or it failed and the operation did not run.</span>;
  return o.quantumAccount === true && o.scheme === "ML-DSA-65"
    ? <>Yes. The account's validator <HashLink value={validator} to={`/address/${validator}`} /> checks the signature with the ML-DSA-65 precompile <Link className="mono" to="/contracts?view=precompiles#0x0000000000000000000000000000000000000013">0x13</Link>, and the EntryPoint writes its event for an operation only after the validator has accepted it.</>
    : <>Yes. The EntryPoint writes its event for an operation only after the account's own validation has accepted its signature.</>;
}

function Operation({ o, of, validator }: { o: SignatureOperation; of: number; validator: string }) {
  return (
    <div className="sig-op" role="group" aria-label={`Operation ${o.index + 1} of ${of}`}>
      <h4>Operation {o.index + 1} <span className="muted">of {count(of)}</span></h4>
      <Kv wide>
        <Item label="Sender"><HashLink value={o.sender} to={`/address/${o.sender}`} full /></Item>
        <Item label="Quantum account"><Account o={o} /></Item>
        <Item label="Signature scheme">
          {o.scheme ? <><b>{o.scheme}</b> <span className="muted">(FIPS 204)</span> <Word yes /></> : <><span className="muted">not known: the account's own scheme</span> <Word yes={o.quantumAccount === null ? null : false} /></>}
        </Item>
        <Item label="Signature size"><span className="num">{count(o.signatureBytes)}</span> bytes</Item>
        <Item label="Signature"><Hex value={o.signature} label="signature" /></Item>
        {o.userOpHash && <Item label="Operation hash"><HashLink value={o.userOpHash} full /> <span className="muted small">what the signature is over</span></Item>}
        <Item label="Checked on chain"><Checked o={o} validator={validator} /></Item>
        <Item label="Result">{o.success === null ? <span className="muted">not known</span> : o.success ? <span className="fact-ok"><Icon name="check" size={13} />Succeeded</span> : <span className="fact-bad"><Icon name="cross" size={13} />Failed</span>}</Item>
      </Kv>
    </div>
  );
}

/** The Signature section of a transaction: its own ECDSA signature, and for a `handleOps` bundle the signature of each operation in it. */
export function SignatureCard({ q }: { q: Sig }) {
  const d = q.data;
  return (
    <section className="card" id="signature" aria-label="Signature">
      <CardHead title="Signature" sub="what this transaction is signed with" info="A transaction carries the signature of its sender. A quantum account signs the operations it sends with ML-DSA-65 and no ECDSA message; a bundler carries those operations in a transaction that it signs with its own ordinary key." />
      {!d ? <p className="muted small" aria-busy={!q.isError}>{q.isError ? "The signature cannot be read right now." : "Reading the signature…"}</p> : (
        <>
          {d.transaction && (
            <>
              <h4 className="sig-h">The transaction's own signature</h4>
              <Kv wide>
                <Item label="Scheme">{d.transaction.scheme}</Item>
                <Item label="Post-quantum"><Word yes={false} /> <span className="muted small">{ECDSA_WHY}</span></Item>
                <Item label="Signer"><HashLink value={d.transaction.signer} to={`/address/${d.transaction.signer}`} full /></Item>
                <Item label="yParity, v">{d.transaction.yParity !== null && <><span className="num">{d.transaction.yParity}</span><span className="muted">, </span></>}<span className="num">{d.transaction.v}</span></Item>
                <Item label="r"><HashLink value={d.transaction.r} full /></Item>
                <Item label="s"><HashLink value={d.transaction.s} full /></Item>
              </Kv>
            </>
          )}
          {d.proofs && (
            <>
              <h4 className="sig-h">Proof frames <span className="muted">· post-quantum signatures this transaction carries</span></h4>
              <p className="muted small sig-note">{FRAME_WHY}</p>
              {d.proofs.length === 0 && <p className="muted small">This transaction has no proof frame.</p>}
              {d.proofs.map((p, i) => <Proof key={p.frame} p={p} n={i + 1} of={d.proofs!.length} />)}
            </>
          )}
          {d.bundle && (
            <>
              <h4 className="sig-h">Operations in this bundle <span className="muted">· each signed by its own account</span></h4>
              {d.quantumSafe && <p className="muted small sig-note">This transaction calls <span className="mono">handleOps</span> on the EntryPoint <HashLink value={d.bundle.entryPoint} to={`/address/${d.bundle.entryPoint}`} />. The bundler signed the transaction with an ordinary key; each operation below carries the signature of its own account.</p>}
              {d.bundle.operations.map((o) => <Operation key={o.index} o={o} of={d.bundle!.operationCount} validator={d.bundle!.validator} />)}
              {d.bundle.truncated && <p className="muted small" role="status">Showing the first {d.bundle.operations.length} of {count(d.bundle.operationCount)} operations.</p>}
            </>
          )}
        </>
      )}
    </section>
  );
}
