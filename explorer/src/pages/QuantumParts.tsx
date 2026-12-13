import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { getQuantum, type ApiStatus } from "../api.ts";
import { count } from "../format.ts";
import { Icon } from "../components/Icon.tsx";
import "./quantum.css";

/** The one shared read of /api/quantum: the page and the home page's summary read through it. */
export const useQuantum = (enabled = true) => useQuery({ queryKey: ["quantum"], queryFn: getQuantum, refetchInterval: 30_000, enabled });

/** A fraction as a percentage that does not round a small share to nothing. */
export const percent = (f: number) => (f === 0 ? "0%" : f < 0.0001 ? "<0.01%" : f < 0.1 ? `${(f * 100).toFixed(2)}%` : `${(f * 100).toFixed(1)}%`);

/** The home page's summary of the Quantum Safe page: its accounts, its ML-DSA-signed operations and their share of the transactions. Nothing where the answer cannot be read. */
export function QuantumHome({ enabled }: { enabled: boolean }) {
  const d = useQuantum(enabled).data;
  if (!d) return null;
  const { accounts, operations, transactions } = d;
  return (
    <section className="card pq-home" aria-label="Quantum accounts">
      <div className="pq-home-h"><Icon name="shield" size={15} /><h2>Quantum accounts</h2><Link to="/quantum-safe">Details</Link></div>
      <dl className="pq-home-k">
        <div><dt>Quantum accounts</dt><dd>{count(accounts.total)}</dd></div>
        <div><dt>Standard accounts</dt><dd>{accounts.standard === null ? "—" : count(accounts.standard)}</dd></div>
        <div><dt>Quantum account share</dt><dd>{accounts.quantumShare === null ? "—" : percent(accounts.quantumShare)} <span className="muted">· of both together</span></dd></div>
        <div><dt>ML-DSA-signed operations</dt><dd>{count(operations.count)} <span className="muted">· {count(operations.last24h)} in 24 h</span></dd></div>
        <div><dt>Share of all transactions</dt><dd>{transactions.share === null ? "—" : percent(transactions.share)}</dd></div>
      </dl>
    </section>
  );
}

export interface ProofFacts {
  /** True when the blocks are proven with the plain STARK, a hash-based proof (the key the pins give for the newest range). */
  stark: boolean;
  /** The first block of the run of STARK ranges the chain is on now: 0 when it has been on STARK from its start; null when it is not on STARK. */
  since: number | null;
}

/** What the block proofs are now, read from the pins' key ranges (`/api/status`): the kind of the newest range, and where the unbroken run of STARK ranges up to it begins. */
export function proofFacts(pins: ApiStatus["pins"] | undefined): ProofFacts | null {
  if (!pins) return null;
  const keys: { fromBlock: number; kind?: "plonk" | "stark" }[] = pins.keys ?? [];
  const last = keys[keys.length - 1];
  if (!last || (last.kind ?? "plonk") !== "stark") return { stark: false, since: null };
  let i = keys.length - 1;
  while (i > 0 && keys[i - 1]!.kind === "stark") i--;
  return { stark: true, since: keys[i]!.fromBlock };
}
