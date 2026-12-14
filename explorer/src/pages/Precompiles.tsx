import { useEffect, type ReactNode } from "react";
import { useLocation } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { getPrecompiles, type PrecompileRow } from "../api.ts";
import { CardHead, ErrorCard, LoadingCard } from "../components/Cards.tsx";
import { CopyButton } from "../components/HashLink.tsx";
import { Icon } from "../components/Icon.tsx";
import { Info } from "../components/Info.tsx";
import "./precompiles.css";

const ABOUT = "A precompile is a function the node itself runs at a fixed address, so that a contract can call it like any other contract and pay far less gas than the same work would cost in EVM code. This list shows every precompile the node serves, what it does, what a call costs, and whether it rests on cryptography that a large quantum computer could break.";

/** The plain answer to "is it quantum-safe?": yes, no, or not applicable for a function that does no cryptography of its own. */
function Safe({ p }: { p: PrecompileRow }) {
  const word = p.quantumSafe === null ? "Not applicable" : p.quantumSafe ? "Yes" : "No";
  return <span className={`sd ${p.quantumSafe === null ? "off" : p.quantumSafe ? "ok" : "warn"}`} data-quantum-safe={p.quantumSafe === null ? "n/a" : p.quantumSafe ? "yes" : "no"} title={p.why}><i />{word}</span>;
}

function Status({ p }: { p: PrecompileRow }) {
  return (
    <>
      <span className={`sd ${p.status === "live" ? "ok" : "warn"}`} data-status={p.status}><i />{p.status === "live" ? "Live" : "To be disabled"}</span>
      {p.statusNote && <div className="muted small">{p.statusNote}</div>}
    </>
  );
}

function Row({ p, hit }: { p: PrecompileRow; hit: boolean }) {
  return (
    <tr id={p.address} className={hit ? "pq-hit" : undefined} aria-current={hit ? "true" : undefined}>
      <td className="pq-addr"><span className="mono">{p.address.replace(/^0x0+(?=[0-9a-f]{2})/, "0x")}</span> <CopyButton value={p.address} label={`Copy the address of ${p.name}`} /></td>
      <th scope="row" className="pq-name">{p.name}</th>
      <td className="pq-what">{p.what}</td>
      <td className="pq-gas">{p.gas}</td>
      <td className="pq-yn"><Safe p={p} /><div className="muted small">{p.why}</div></td>
      <td><Status p={p} /></td>
    </tr>
  );
}

/** Every precompile the node serves, as the "Precompiles" view of the Contracts page; `lead` is the view switch. A link to `#<address>` (from a transaction's calls) lights the row and scrolls to it. */
export function PrecompilesList({ lead }: { lead: ReactNode }) {
  const q = useQuery({ queryKey: ["precompiles"], queryFn: getPrecompiles, staleTime: 5 * 60_000 });
  const hash = useLocation().hash.slice(1).toLowerCase();
  const items = q.data?.items;
  useEffect(() => {
    if (items && hash) document.getElementById(hash)?.scrollIntoView?.({ block: "center" });
  }, [items, hash]);
  const docs = items?.[0]?.docsUrl;
  const checks = items?.filter((p) => /^(ML|SLH)-DSA-/.test(p.name)).map((p) => p.name) ?? [];
  const onTop = checks.length === 0 ? "" : ` and, on top of them, ${checks.length === 1 ? checks[0] : `${checks.slice(0, -1).join(", ")} and ${checks.at(-1)}`}, the post-quantum signature checks`;
  return (
    <>
      <div className="ptitle">
        <h1>Contracts</h1>
        <span className="muted">{items ? `${items.length} precompiles served by the node` : ""}</span><Info about="Precompiles">{ABOUT}</Info>
        <span className="grow" />
        {lead}
      </div>
      {q.isError && !items ? <ErrorCard message={(q.error as Error).message} retrying /> : !items ? <LoadingCard>Reading the precompiles…</LoadingCard> : (
        <>
          <p className="pq-lead">The node serves the standard Ethereum precompiles of the Osaka fork{onTop}. {items.filter((p) => p.quantumSafe === true).length} of the {items.length} are post-quantum.
            {docs && <> <a href={docs} target="_blank" rel="noopener noreferrer">How it works <Icon name="out" size={13} /></a></>}</p>
          <section className="card" aria-label="Precompiles">
            <CardHead as="h2" title="Served by the node" sub="in address order" info="Each one was called on the chain with a known answer. Gas is what a call costs on top of the transaction's own cost. A precompile marked to be disabled still answers today." />
            <div className="scroll"><table className="tbl pq-tbl" aria-label="Precompiles">
              <thead><tr><th>Address</th><th>Name</th><th>What it does</th><th>Gas</th><th>Post-quantum</th><th>Status</th></tr></thead>
              <tbody>{items.map((p) => <Row key={p.address} p={p} hit={p.address === hash} />)}</tbody>
            </table></div>
          </section>
        </>
      )}
    </>
  );
}
