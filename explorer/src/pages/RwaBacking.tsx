import { useQuery } from "@tanstack/react-query";
import { getRwaBacking, type RwaBacking } from "../api.ts";
import { CardHead, ErrorCard, LoadingCard } from "../components/Cards.tsx";
import { Item, Kv } from "../components/Kv.tsx";
import { ago } from "../block-times.ts";
import { count, exact, units } from "../format.ts";
import { listPoll } from "../stats.ts";
import { useNow } from "../useStatus.ts";
import "./rwa.css";

const VERDICT = {
  ok: "Backed: every sum holds.",
  red: "Not backed. A sum does not hold: the first one marked below says which.",
  unknown: "Not all of it could be read, so it is not known whether every sum holds.",
} as const;
const MARK = { true: "✓", false: "✗", null: "?" } as const;
const MEANING = { true: "holds", false: "does not hold", null: "could not be read" } as const;

const Amount = ({ raw, decimals, symbol }: { raw: string; decimals: number; symbol?: string | null }) => (
  <><span className="num" title={exact(raw, decimals)}>{units(raw, decimals)}</span>{symbol ? ` ${symbol}` : ""}</>
);

/** The card's body, for an answer read. */
export function BackingBody({ b, symbol }: { b: RwaBacking; symbol: string | null }) {
  const now = useNow();
  const ostia = b.chains.find((c) => c.ostia) ?? b.chains[0];
  const d = ostia?.decimals ?? null;
  const c = b.canton;
  return (
    <>
      <p className="rwa-verdict" data-status={b.status}>{VERDICT[b.status]}</p>
      <Kv>
        {c ? (
          <>
            <Item label="Locked on Canton"><Amount raw={c.custody} decimals={c.custodyDecimals} symbol={symbol} /></Item>
            <Item label="In transit on Canton">
              <Amount raw={c.openReceipts} decimals={c.custodyDecimals} /> receipts not yet claimed · <Amount raw={c.openPayouts} decimals={c.custodyDecimals} /> payouts not yet paid · <Amount raw={c.fundedClaims} decimals={c.custodyDecimals} /> funded claims not yet redeemed
            </Item>
            <Item label="Lock net of what is in transit"><Amount raw={c.net} decimals={c.custodyDecimals} symbol={symbol} /></Item>
            <Item label="Read">At block {count(c.supplyBlock)} · {ago(c.readAt, now)}</Item>
          </>
        ) : <Item label="Locked on Canton"><span className="muted">The Canton lock has not been read yet.</span></Item>}
        {b.wrapped ? (
          <>
            <Item label="Wrapped token in issue"><Amount raw={b.wrapped.totalSupply} decimals={b.wrapped.decimals} symbol={symbol} /></Item>
            <Item label="Held by the issuer gate"><Amount raw={b.wrapped.inGate} decimals={b.wrapped.decimals} symbol={symbol} /></Item>
          </>
        ) : <Item label="Wrapped token"><span className="muted">not read</span></Item>}
        <Item label="On the way">
          {b.flights.length === 0 && b.ccip === null ? <span className="muted">No other chain.</span> : null}
          {b.flights.map((f) => (
            <div key={f.chain}>
              {f.chain}: {f.out === null || d === null ? "not read" : <><Amount raw={f.out} decimals={d} symbol={symbol} /> out</>} · {f.back === null || d === null ? "not read" : <><Amount raw={f.back} decimals={d} symbol={symbol} /> back</>}
            </div>
          ))}
          {b.ccip === null ? null : <div>Over CCIP: {b.ccip.inFlight === null || d === null ? "not read" : <Amount raw={b.ccip.inFlight} decimals={d} symbol={symbol} />}</div>}
        </Item>
      </Kv>
      <div className="scroll">
        <table className="tbl" aria-label="Backing by chain">
          <thead><tr><th>Chain</th><th className="r">Token supply</th><th className="r">Backed there</th><th>Cap</th></tr></thead>
          <tbody>
            {b.chains.map((x) => x.error !== null || x.decimals === null ? (
              <tr key={x.name}><td>{x.name}</td><td colSpan={3} className="muted">{x.error ?? "The token's decimals were not read."}</td></tr>
            ) : (
              <tr key={x.name}>
                <td>{x.name}</td>
                <td className="r">{x.supply === null ? <span className="muted">not read</span> : <Amount raw={x.supply} decimals={x.decimals} symbol={symbol} />}</td>
                <td className="r">{x.net === null ? <span className="muted">not read</span> : <Amount raw={x.net} decimals={x.decimals} symbol={symbol} />}</td>
                <td>{x.cap === null ? <span className="muted">not read</span>
                  : x.cap.module === null ? "No cap is bound"
                  : x.cap.answer === null ? "Cap bound, its feed could not be read" : <>Cap <Amount raw={x.cap.answer} decimals={x.decimals} symbol={symbol} /></>}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <ul className="rwa-checks" aria-label="Sums">
        {b.checks.map((k) => (
          <li key={k.id} data-ok={String(k.ok)}><span className="mark" role="img" aria-label={MEANING[String(k.ok) as keyof typeof MEANING]}>{MARK[String(k.ok) as keyof typeof MARK]}</span><span>{k.text}</span></li>
        ))}
      </ul>
    </>
  );
}

/**
 * What backs an issuer's token. The Canton lock, net of what is in transit, is set against the wrapped token in the issuer gate, the token on each chain and what is on the way. The chains other than Ostia are read when the
 * card is asked for, so it has its own read and never holds the page back. Red only when a sum does not hold; a chain that cannot be read makes it "not all read".
 */
export function RwaBackingCard({ addr, symbol }: { addr: string; symbol: string | null }) {
  const q = useQuery({ queryKey: ["rwa-backing", addr], queryFn: () => getRwaBacking(addr), refetchInterval: listPoll(false), retry: false });
  return (
    <section className="card" aria-label="Backing">
      <CardHead as="h2" title="Backing" sub={q.data ? `as of block ${count(q.data.through)}` : "the Canton lock, the issuer gate and the token on each chain"} />
      {q.data ? <BackingBody b={q.data} symbol={symbol} /> : q.error ? <ErrorCard message={q.error.message} retrying /> : <LoadingCard>Reading the backing…</LoadingCard>}
    </section>
  );
}
