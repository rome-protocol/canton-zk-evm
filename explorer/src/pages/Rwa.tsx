import { useQuery } from "@tanstack/react-query";
import { Link, useParams } from "react-router-dom";
import { getRwa, type RwaAgent, type RwaView } from "../api.ts";
import { CardHead, unready } from "../components/Cards.tsx";
import { HashLink } from "../components/HashLink.tsx";
import { Item, Kv } from "../components/Kv.tsx";
import { count, exact, plural, units } from "../format.ts";
import { listPoll } from "../stats.ts";
import { RwaBackingCard } from "./RwaBacking.tsx";
import "./rwa.css";

const Addr = ({ a }: { a: string | null }) => (a === null ? <span className="muted">not read</span> : <HashLink value={a} to={`/address/${a}`} plain lead={6} tail={4} />);
const Tx = ({ h }: { h: string | null }) => (h === null ? <span className="muted">—</span> : <HashLink value={h} to={`/tx/${h}`} plain lead={6} tail={4} />);
const Block = ({ n }: { n: number }) => <Link className="num" to={`/block/${n}`}>{count(n)}</Link>;
const amountOf = (raw: string, v: Pick<RwaView, "decimals" | "symbol">) => (v.decimals === null ? count(raw) : `${units(raw, v.decimals)}${v.symbol ? ` ${v.symbol}` : ""}`);

function Agents({ agents }: { agents: RwaAgent[] }) {
  return agents.length === 0 ? <p className="muted">The token has no agent.</p> : (
    <div className="scroll">
      <table className="tbl" aria-label="Token agents">
        <thead><tr><th>Agent</th><th>Role</th></tr></thead>
        <tbody>{agents.map((a) => <tr key={a.address}><td><Addr a={a.address} /></td><td>{a.label ?? <span className="muted">—</span>}</td></tr>)}</tbody>
      </table>
    </div>
  );
}

function Details({ v }: { v: RwaView }) {
  const r = v.identityRegistry;
  return (
    <>
      <section className="card" aria-label="Token">
        <CardHead as="h2" title="Token" sub={`read from the contract as of block ${count(v.through)}`} />
        <Kv>
          <Item label="Name">{v.name ?? <span className="muted">not read</span>}</Item>
          <Item label="Symbol">{v.symbol ?? <span className="muted">not read</span>}</Item>
          <Item label="Decimals">{v.decimals ?? <span className="muted">not read</span>}</Item>
          <Item label="Total supply">{v.totalSupply === null ? <span className="muted">not read</span> : v.decimals === null ? <span className="num">{count(v.totalSupply)}</span> : <span className="num" title={exact(v.totalSupply, v.decimals)}>{amountOf(v.totalSupply, v)}</span>}</Item>
          <Item label="Owner"><Addr a={v.owner} /></Item>
          <Item label="State">{v.paused === null ? <span className="muted">not read</span> : v.paused ? "Paused" : "Not paused"}</Item>
          <Item label="Version">{v.version ?? <span className="muted">not read</span>}</Item>
          <Item label="ONCHAINID"><Addr a={v.onchainId} /></Item>
          <Item label="Compliance">
            <Addr a={v.compliance.address} />
            {v.compliance.modules.length > 0 && <div className="small muted">{plural(v.compliance.modules.length, "module")}: {v.compliance.modules.map((m) => <span key={m} className="mono">{m.slice(0, 8)}… </span>)}</div>}
          </Item>
        </Kv>
      </section>

      <section className="card" aria-label="KYC provider and claims">
        <CardHead as="h2" title="KYC provider and claims" sub="who approves a wallet to hold the token" />
        <Kv>
          <Item label="KYC provider">
            {v.kycProvider === null ? <span className="muted">No KYC provider is named for this asset.</span>
              : v.kycProvider.url === null ? v.kycProvider.name
              : <a href={v.kycProvider.url} target="_blank" rel="noopener noreferrer">{v.kycProvider.name}</a>}
          </Item>
          <Item label="Claim topics">{v.claimTopics.length === 0 ? <span className="muted">none</span> : <span className="rwa-topics">{v.claimTopics.map((t) => <span key={t} className="chip chip-kind">{t}</span>)}</span>}</Item>
        </Kv>
        {v.trustedIssuers.length === 0 ? <p className="muted">No claim issuer is trusted, so no wallet can be verified.</p> : (
          <div className="scroll">
            <table className="tbl" aria-label="Trusted claim issuers">
              <thead><tr><th>Trusted claim issuer</th><th>Topics</th></tr></thead>
              <tbody>{v.trustedIssuers.map((i) => <tr key={i.address}><td><Addr a={i.address} /></td><td>{i.topics.join(", ")}</td></tr>)}</tbody>
            </table>
          </div>
        )}
      </section>

      <section className="card" aria-label="Identity registry">
        <CardHead as="h2" title="Identity registry" sub="the wallets the token lets hold it" />
        {r === null ? <p className="muted">The token did not say its identity registry.</p> : (
          <>
            <Kv>
              <Item label="Address"><Addr a={r.address} /></Item>
              <Item label="Owner"><Addr a={r.owner} /></Item>
              <Item label="Wallets">{plural(r.registered, "wallet")} registered</Item>
              <Item label="Storage"><Addr a={r.storage} /></Item>
              <Item label="Claim topics registry"><Addr a={r.topicsRegistry} /></Item>
              <Item label="Trusted issuers registry"><Addr a={r.issuersRegistry} /></Item>
              <Item label="Agents">{r.agents.length === 0 ? <span className="muted">none</span> : r.agents.map((a) => <div key={a.address}><Addr a={a.address} /></div>)}</Item>
            </Kv>
            {r.changes.length === 0 ? <p className="muted">No wallet has been registered or removed.</p> : (
              <div className="scroll">
                <table className="tbl" aria-label="Registry changes">
                  <thead><tr><th>Block</th><th>Wallet</th><th>Change</th><th>Identity</th><th>Transaction</th></tr></thead>
                  <tbody>{r.changes.map((c) => <tr key={`${c.block}-${c.wallet}-${c.kind}`}><td><Block n={c.block} /></td><td><Addr a={c.wallet} /></td><td>{c.kind}</td><td><Addr a={c.identity} /></td><td><Tx h={c.txHash} /></td></tr>)}</tbody>
                </table>
              </div>
            )}
          </>
        )}
      </section>

      <section className="card" aria-label="Agents">
        <CardHead as="h2" title="Agents" sub="who can mint, burn, freeze, force a transfer and recover a wallet" />
        <Agents agents={v.agents} />
      </section>

      <section className="card" aria-label="Freezes">
        <CardHead as="h2" title="Freezes" sub="wallets frozen, and amounts frozen on a wallet" />
        {v.frozen.length === 0 ? <p className="muted">No wallet is frozen.</p> : (
          <div className="scroll">
            <table className="tbl" aria-label="Frozen wallets">
              <thead><tr><th>Wallet</th><th>State</th><th className="r">Amount frozen</th></tr></thead>
              <tbody>{v.frozen.map((f) => <tr key={f.wallet}><td><Addr a={f.wallet} /></td><td>{f.frozen ? "Frozen" : "Part frozen"}</td><td className="r">{f.partial === "0" ? <span className="muted">—</span> : <span className="num">{amountOf(f.partial, v)}</span>}</td></tr>)}</tbody>
            </table>
          </div>
        )}
      </section>

      <section className="card" aria-label="Forced transfers">
        <CardHead as="h2" title="Forced transfers" sub="moved by an agent with no signature from the holder" />
        {v.forcedTransfers.length === 0 ? <p className="muted">No forced transfer has been sent to the token.</p> : (
          <div className="scroll">
            <table className="tbl" aria-label="Forced transfers list">
              <thead><tr><th>Block</th><th>Transaction</th><th>By</th><th>From</th><th>To</th><th className="r">Amount</th></tr></thead>
              <tbody>{v.forcedTransfers.map((f, i) => <tr key={`${f.txHash}-${i}`}><td><Block n={f.block} /></td><td><Tx h={f.txHash} /></td><td><Addr a={f.by} /></td><td><Addr a={f.from} /></td><td><Addr a={f.to} /></td><td className="r"><span className="num">{amountOf(f.amount, v)}</span></td></tr>)}</tbody>
            </table>
          </div>
        )}
      </section>

      <section className="card" aria-label="Recoveries">
        <CardHead as="h2" title="Recoveries" sub="tokens moved from a lost wallet to a new one of the same identity" />
        {v.recoveries.length === 0 ? <p className="muted">No wallet has been recovered.</p> : (
          <div className="scroll">
            <table className="tbl" aria-label="Recoveries list">
              <thead><tr><th>Block</th><th>Transaction</th><th>Lost wallet</th><th>New wallet</th><th>Identity</th></tr></thead>
              <tbody>{v.recoveries.map((x) => <tr key={`${x.txHash}-${x.lost}`}><td><Block n={x.block} /></td><td><Tx h={x.txHash} /></td><td><Addr a={x.lost} /></td><td><Addr a={x.wallet} /></td><td><Addr a={x.identity} /></td></tr>)}</tbody>
            </table>
          </div>
        )}
      </section>
    </>
  );
}

/** An issuer's ERC-3643 token, with its backing, its own state, its KYC provider and claims, its identity registry, and the agents' acts (freezes, forced transfers, recoveries), all read from the chain. */
export function Rwa() {
  const { addr = "" } = useParams();
  const q = useQuery({
    queryKey: ["rwa", addr], queryFn: () => getRwa(addr), retry: false,
    refetchInterval: (r) => (r.state.error ? false : listPoll(false)),
  });
  const wait = unready(q, "Reading the token…");
  if (wait) return wait;
  const v = q.data!;
  return (
    <>
      <nav className="small muted" aria-label="Breadcrumb"><Link to="/tokens">Tokens</Link> / {v.name ?? <span className="mono">{v.token.slice(0, 6)}…{v.token.slice(-4)}</span>}</nav>
      <div className="ptitle">
        <h1>{v.name ?? <span className="muted">Name not read</span>}{v.symbol && <> <small className="muted">{v.symbol}</small></>}</h1>
        <span className="chip chip-kind">ERC-3643</span>
        {v.paused && <span className="chip chip-dropped">Paused</span>}
        <Link to={`/token/${v.token}`}>Token page</Link>
      </div>
      <RwaBackingCard addr={v.token} symbol={v.symbol} />
      <Details v={v} />
    </>
  );
}
