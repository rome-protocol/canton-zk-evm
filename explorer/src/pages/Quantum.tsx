import { Fragment, useState, type FormEvent, type ReactNode } from "react";
import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { ApiError, getAddressDetail, type QuantumAccount, type QuantumFrameAccount, type QuantumOperation, type QuantumOverview } from "../api.ts";
import { CardHead, ErrorCard, LoadingCard } from "../components/Cards.tsx";
import { HashLink } from "../components/HashLink.tsx";
import { Icon } from "../components/Icon.tsx";
import { AccountTypeHelp } from "../components/AccountType.tsx";
import { Info } from "../components/Info.tsx";
import { count, dateTime, duration, short } from "../format.ts";
import { useNow, useStatus } from "../useStatus.ts";
import { percent, proofFacts, useQuantum } from "./QuantumParts.tsx";
import "./quantum.css";

const ABOUT = "A quantum computer large enough could forge the ECDSA signatures that ordinary wallets use. A quantum account signs with a post-quantum signature scheme, one built to resist such a computer: an account the account factory made is moved only by an ML-DSA-65 key (FIPS 204), and a frame account's frame transactions are approved by a post-quantum signature in a proof frame. This page lists what on Ostia is post-quantum and what is not, and counts the quantum accounts and what they have done.";
const ADDRESS = /^0x[0-9a-fA-F]{40}$/;
/** How soon an address whose type is not known yet is read again, in milliseconds. */
const UNKNOWN_RETRY_MS = 3000;

/** The answer to "is it post-quantum?" in a word; the dot only helps. */
function Yes({ yes }: { yes: boolean }) {
  return <span className={`sd ${yes ? "ok" : "warn"}`} data-post-quantum={yes ? "yes" : "no"}><i />{yes ? "Yes" : "No"}</span>;
}

const gas = (p: { baseGas: number; perWordGas: number }) => `${count(p.baseGas)} gas + ${p.perWordGas} per 32-byte word of the message`;
const hexAddress = (a: string) => `0x${a.slice(-2).replace(/^0+/, "") || "0"}`;
const liveSince = (iso: string) => dateTime(iso);

/** One row of the status table: what it is, what it does, and the plain answer. */
function Row({ name, children, yes }: { name: ReactNode; children: ReactNode; yes: boolean }) {
  return <tr><th scope="row">{name}</th><td className="pq-what">{children}</td><td className="pq-yn"><Yes yes={yes} /></td></tr>;
}

/** The live status: each part of the chain that signs or proves, and whether it is post-quantum. */
function Status({ d }: { d: QuantumOverview }) {
  const proof = proofFacts(useStatus().data?.pins);
  return (
    <section className="card" aria-label="Status">
      <CardHead as="h2" title="What is post-quantum on Ostia" sub={<>each part, and the plain answer · <Link to="/contracts?view=precompiles">all precompiles</Link></>} info="Yes means that what the part does for you rests on post-quantum cryptography: hash-based proofs and post-quantum signature schemes. No means a large quantum computer could break it." />
      <div className="scroll"><table className="tbl pq-tbl" aria-label="Post-quantum status">
        <thead><tr><th>Part</th><th>What it does</th><th>Post-quantum</th></tr></thead>
        <tbody>
          {proof === null ? null : proof.stark
            ? <Row name="Block proofs" yes>{proof.since === 0 ? "Every block is proven with a STARK, a hash-based proof built on the Blake3 hash, and checked on Canton. PLONK proofs have never been accepted." : <>Every block from block {count(proof.since!)} on is proven with a STARK, a hash-based proof built on the Blake3 hash, and checked on Canton. PLONK proofs are refused from that block.</>}</Row>
            : <Row name="Block proofs" yes={false}>Blocks are proven with a wrapped PLONK proof, which rests on pairings that a large quantum computer could break.</Row>}
          {d.precompiles.map((p) => (
            <Row key={p.address} name={<>{p.name} precompile <Link className="mono" to={`/contracts?view=precompiles#${p.address}`} title="Its row in the list of precompiles">{hexAddress(p.address)}</Link></>} yes>
              Checks an {p.name} signature: {gas(p)}. Answers 1 for a valid signature and 0 for an invalid one. Live since {liveSince(p.liveSince)}. This price since {liveSince(p.priceSince)}.
              {p.later.map((l) => <Fragment key={l.since}> From {liveSince(l.since)}: {gas(l)}.</Fragment>)}
            </Row>
          ))}
          <Row name="Quantum accounts" yes>
            The account factory's ERC-4337 smart accounts, which only an ML-DSA-65 key can move or change, and the post-quantum frame accounts, whose frame transactions are approved by a post-quantum signature.
            <div className="pq-links">
              <span>EntryPoint v0.9 <HashLink value={d.entryPoint} to={`/address/${d.entryPoint}`} /></span>
              <span>Account factory <HashLink value={d.factory} to={`/address/${d.factory}`} /></span>
              <span>Validator <HashLink value={d.validator} to={`/address/${d.validator}`} /></span>
            </div>
          </Row>
          <Row name="Public bundler" yes>It carries operations signed with ML-DSA-65. It never sees your key and cannot move an account: only the account's own key can. <a href={d.bundlerUrl} target="_blank" rel="noopener noreferrer">{d.bundlerUrl.replace(/^https:\/\//, "")}</a></Row>
          <Row name="Ordinary wallet accounts" yes={false}>An account that signs with ECDSA (secp256k1) is not post-quantum. A quantum account is the way to hold funds on Ostia with a post-quantum key.</Row>
          <Row name={<>BN254 precompiles <span className="mono">0x6</span> to <span className="mono">0x8</span></>} yes={false}>
            They still answer, but they rest on pairings that a large quantum computer could break, and they will be disabled in a future upgrade.
          </Row>
        </tbody>
      </table></div>
    </section>
  );
}

const when = (timestamp: number | null, now: number) => (timestamp === null ? <span className="muted" title="The explorer has not stored this block's time">—</span> : <span title={dateTime(timestamp * 1000)}>{duration(now - timestamp * 1000)} ago</span>);
const txCell = (hash: string | null) => (hash ? <HashLink value={hash} to={`/tx/${hash}`} /> : <span className="muted" title="The explorer has not stored this transaction">—</span>);

function Accounts({ rows, now }: { rows: QuantumAccount[]; now: number }) {
  return rows.length === 0 ? <p className="muted small chart-msg">No quantum account has been made yet.</p> : (
    <div className="scroll"><table className="tbl" aria-label="Newest quantum accounts">
      <thead><tr><th>Account</th><th>Made by</th><th>Transaction</th><th>Block</th><th>Age</th></tr></thead>
      <tbody>{rows.map((a) => (
        <tr key={a.account}>
          <td><HashLink value={a.account} to={`/address/${a.account}`} /></td>
          <td><HashLink value={a.owner} to={`/address/${a.owner}`} /></td>
          <td>{txCell(a.txHash)}</td>
          <td><Link className="num" to={`/block/${a.block}`}>{a.block}</Link></td>
          <td>{when(a.timestamp, now)}</td>
        </tr>
      ))}</tbody>
    </table></div>
  );
}

function FrameAccounts({ rows }: { rows: QuantumFrameAccount[] }) {
  return rows.length === 0 ? <p className="muted small chart-msg">No post-quantum frame account has sent a frame transaction yet.</p> : (
    <div className="scroll"><table className="tbl" aria-label="Newest post-quantum frame accounts">
      <thead><tr><th>Account</th><th>Scheme</th><th>First transaction</th><th>Block</th></tr></thead>
      <tbody>{rows.map((a) => (
        <tr key={a.account}>
          <td><HashLink value={a.account} to={`/address/${a.account}`} /></td>
          <td>{a.scheme}</td>
          <td>{txCell(a.txHash)}</td>
          <td><Link className="num" to={`/block/${a.block}`}>{a.block}</Link></td>
        </tr>
      ))}</tbody>
    </table></div>
  );
}

function Operations({ rows, now }: { rows: QuantumOperation[]; now: number }) {
  return rows.length === 0 ? <p className="muted small chart-msg">No operation of a quantum account has run yet.</p> : (
    <div className="scroll"><table className="tbl" aria-label="Newest quantum account operations">
      <thead><tr><th>Operation</th><th>Account</th><th>Result</th><th>Transaction</th><th>Block</th><th>Age</th></tr></thead>
      <tbody>{rows.map((o) => (
        <tr key={`${o.block}-${o.userOpHash}`}>
          <td><HashLink value={o.userOpHash} /></td>
          <td><HashLink value={o.sender} to={`/address/${o.sender}`} /></td>
          <td><span className={`sd ${o.success ? "ok" : "bad"}`}><i />{o.success ? "Succeeded" : "Failed"}</span></td>
          <td>{txCell(o.txHash)}</td>
          <td><Link className="num" to={`/block/${o.block}`}>{o.block}</Link></td>
          <td>{when(o.timestamp, now)}</td>
        </tr>
      ))}</tbody>
    </table></div>
  );
}

/** What the indexer counted: the accounts the factory made and the operations they ran, and the newest of each. */
function Activity({ d }: { d: QuantumOverview }) {
  const now = useNow();
  const { accounts, frames, operations, transactions } = d;
  const share = transactions.share;
  return (
    <>
      <div className="pq-tiles pq-tiles-3" role="group" aria-label="Accounts">
        <div className="pq-tile"><span className="pq-k">Quantum accounts</span><span className="pq-v">{count(accounts.total)}</span><span className="pq-s">made by the account factory: {count(accounts.count)} · post-quantum frame accounts: {count(frames.accounts.count)}</span></div>
        <div className="pq-tile"><span className="pq-k">Standard accounts</span><span className="pq-v" data-standard={accounts.standard === null ? "unknown" : "known"}>{accounts.standard === null ? "—" : count(accounts.standard)}</span><span className="pq-s">{accounts.standard === null ? "the explorer has not counted them yet" : "have sent a transaction with an ECDSA key"}</span></div>
        <div className="pq-tile"><span className="pq-k">Quantum account share</span><span className="pq-v" data-quantum-share={accounts.quantumShare === null ? "unknown" : "known"}>{accounts.quantumShare === null ? "—" : percent(accounts.quantumShare)}</span><span className="pq-s">{accounts.quantumShare === null ? "needs the standard accounts counted" : "of quantum and standard accounts together"}</span></div>
      </div>
      <p className="pq-def muted small">
        A <b>quantum</b> account is one the account factory made (only an ML-DSA-65 key moves it) or a post-quantum frame account (the sender of a frame transaction that a post-quantum proof frame signed). A <b>standard</b> account is an address that has sent at least one transaction: an ordinary account whose transactions an ECDSA key signs (a frame transaction has no ECDSA signature of its own, so frame transactions are not counted here).
        {accounts.standardThrough !== null && <> Standard accounts are counted through block {count(accounts.standardThrough)}.</>} <AccountTypeHelp />
      </p>
      <div className="pq-tiles pq-tiles-3" role="group" aria-label="Frame accounts">
        <div className="pq-tile"><span className="pq-k">Post-quantum frame accounts</span><span className="pq-v">{count(frames.accounts.count)}</span><span className="pq-s">senders of a frame transaction with a post-quantum proof</span></div>
        <div className="pq-tile"><span className="pq-k">Post-quantum frame transactions</span><span className="pq-v">{count(frames.transactions.count)}</span><span className="pq-s">that succeeded</span></div>
      </div>
      <div className="pq-tiles" role="group" aria-label="Counts">
        <div className="pq-tile"><span className="pq-k">ML-DSA-signed operations</span><span className="pq-v">{count(operations.count)}</span><span className="pq-s">{count(operations.succeeded)} succeeded</span></div>
        <div className="pq-tile"><span className="pq-k">Operations, last 24 hours</span><span className="pq-v">{count(operations.last24h)}</span><span className="pq-s">by the block's time</span></div>
        <div className="pq-tile"><span className="pq-k">Share of all transactions</span><span className="pq-v" data-share={share === null ? "unknown" : "known"}>{share === null ? "—" : percent(share)}</span><span className="pq-s">{share === null ? "the explorer cannot say the total yet" : `${count(transactions.withQuantum)} of ${count(transactions.total!)} carry one`}</span></div>
      </div>
      <section className="card" aria-label="Newest accounts">
        <CardHead as="h2" title="Accounts made" sub="newest first" info="One row for each account the factory made. The factory writes an AccountCreated event when it makes one." />
        <Accounts rows={accounts.items} now={now} />
      </section>
      <section className="card" aria-label="Newest frame accounts">
        <CardHead as="h2" title="Frame accounts" sub="newest first" info="One row for each account whose frame transaction carried a proof frame (to a protocol verifier) over the transaction's own hash, and succeeded. The row is its first such transaction." />
        <FrameAccounts rows={frames.accounts.items} />
      </section>
      <section className="card" aria-label="Newest operations">
        <CardHead as="h2" title="Operations" sub="newest first" info="One row for each operation of a quantum account that the EntryPoint ran. The result is the EntryPoint's own: an operation that failed was still signed and paid for." />
        <Operations rows={operations.items} now={now} />
      </section>
    </>
  );
}

/** The answer for one address: made by the factory, not made by it, or not known yet (a block above the one the accounts are counted to). The address is read again while its type is not known. */
function Answer({ address }: { address: string }) {
  const q = useQuery({
    queryKey: ["address-detail", address], queryFn: () => getAddressDetail(address), retry: false, staleTime: 30_000,
    refetchInterval: (query) => (query.state.data && !query.state.data.quantumSafe && query.state.data.accountType === null ? UNKNOWN_RETRY_MS : false),
  });
  const through = useQuantum().data?.through ?? null;
  if (q.isPending) return <p className="pq-answer muted" aria-busy="true">Reading the address…</p>;
  if (q.error instanceof ApiError && q.error.status === 404) return <p className="pq-answer" role="status">The explorer has not seen <span className="mono">{short(address, 8, 6)}</span> on the chain yet, so the account factory has not made it.</p>;
  if (q.isError) return <p className="pq-answer" role="alert">The explorer cannot read this address right now.</p>;
  const link = <Link to={`/address/${address}`}>{short(address, 8, 6)}</Link>;
  if (q.data.directSigning) return <p className="pq-answer" role="status"><span className="pq-badge"><Yes yes /></span> {link} is a quantum account: direct signing, {q.data.directSigning}.</p>;
  if (q.data.quantumSafe) return <p className="pq-answer" role="status"><span className="pq-badge"><Yes yes /></span> {link} is a quantum account: the account factory made it, and only an ML-DSA-65 key moves it.</p>;
  if (q.data.accountType === null) return <p className="pq-answer muted" role="status" data-post-quantum="unknown">{link} is not counted yet{through === null ? "" : <>: the explorer has counted the accounts the factory made through block {count(through)}, and the factory may have made it since</>}. The explorer reads it again.</p>;
  return <p className="pq-answer" role="status"><span className="pq-badge"><Yes yes={false} /></span> {link} was not made by the account factory.</p>;
}

/** The lookup: type an address, and say whether the factory made it. */
function Lookup() {
  const [text, setText] = useState("");
  const [asked, setAsked] = useState<string | null>(null);
  const valid = ADDRESS.test(text.trim());
  const submit = (e: FormEvent) => { e.preventDefault(); if (valid) setAsked(text.trim().toLowerCase()); };
  return (
    <section className="card" aria-label="Check an address">
      <CardHead as="h2" title="Check an address" sub="is it a quantum account?" info="The check says whether the post-quantum account factory made the address, from the explorer's index, or whether it is a direct-signing account, which the explorer knows by its code." />
      <form className="pq-find" onSubmit={submit} noValidate>
        <input className="pq-in mono" type="text" aria-label="Address to check" placeholder="0x…" value={text} autoComplete="off" autoCapitalize="off" spellCheck={false} onChange={(e) => { setText(e.target.value); setAsked(null); }} />
        <button type="submit" className="pq-ask" disabled={!valid}>Check</button>
      </form>
      {text.trim() !== "" && !valid && <p className="pq-answer small muted">An address is 0x and 40 hex digits.</p>}
      {asked && <Answer address={asked} />}
    </section>
  );
}

/** The Quantum Safe page: how to get an account, what is post-quantum on the chain, what the accounts have done, and a lookup. */
export function Quantum() {
  const q = useQuantum();
  const d = q.data;
  return (
    <>
      <div className="list-h">
        <div><h1>Quantum accounts</h1> <span className="muted stats-sub">{d?.through != null ? `through block ${count(d.through)}` : ""}</span><Info about="Quantum accounts">{ABOUT}</Info></div>
      </div>
      {q.isError && !d ? <ErrorCard message={(q.error as Error).message} retrying /> : !d ? <LoadingCard>Reading the Quantum accounts status…</LoadingCard> : (
        <>
          <p className="pq-lead">A quantum account signs with a post-quantum signature, one built to resist quantum computers: an account the account factory made is moved only by an ML-DSA-65 key, and a frame account's frame transactions are approved by a post-quantum signature in a proof frame. You make the key and the account on the Swap; this page shows what is post-quantum on Ostia and what the accounts have done.</p>
          <div className="pq-go">
            <a className="pq-btn" href={d.makeUrl} target="_blank" rel="noopener noreferrer">Get a quantum account <Icon name="out" size={13} /></a>
            <a className="pq-doc" href={d.docsUrl} target="_blank" rel="noopener noreferrer">How it works <Icon name="out" size={13} /></a>
          </div>
          <Status d={d} />
          <Activity d={d} />
          <Lookup />
        </>
      )}
    </>
  );
}
