import { Link } from "react-router-dom";
import type { AccountType } from "../api.ts";
import { Info } from "./Info.tsx";
import { useQuantum } from "../pages/QuantumParts.tsx";
import { useStatus } from "../useStatus.ts";
import "./account-type.css";

/** The one word of each label, by one rule everywhere: Quantum (an account only an ML-DSA key controls), else Contract (it has code), else Standard (an ordinary account an ECDSA key controls). */
export const ACCOUNT_TYPE_WORD: Record<AccountType, string> = { "quantum-safe": "Quantum", contract: "Contract", standard: "Standard" };

const MEANS: Record<AccountType, string> = {
  "quantum-safe": "Quantum account: an account that only an ML-DSA-65 key can move.",
  contract: "Contract: an address that has code.",
  standard: "Standard: an ordinary account controlled by an ECDSA key.",
};

/** A small word next to an address: its label where the explorer knows it, and nothing where it does not (never a wrong one). */
export function AccountTag({ type }: { type: AccountType | null | undefined }) {
  if (!type) return null;
  return <span className={`atag atag-${type}`} data-account-type={type} title={MEANS[type]}>{ACCOUNT_TYPE_WORD[type]}</span>;
}

/** The label as a chip in a page's header. A Quantum Safe account's chip leads to the Quantum Safe page; a direct-signing account's says so, with its level (`direct`). */
export function AccountTypeChip({ type, direct }: { type: AccountType; direct?: string | null }) {
  const word = direct ? `Quantum account, direct signing, ${direct}` : ACCOUNT_TYPE_WORD[type];
  return type === "quantum-safe"
    ? <Link className="chip chip-final" to="/quantum-safe" title={MEANS[type]} data-account-type={type}>{word}</Link>
    : <span className="chip chip-kind" title={MEANS[type]} data-account-type={type}>{word}</span>;
}

/** The ? balloon that explains the three labels and leads to the Swap's Quantum Safe page, where a person makes a Quantum Safe account. The page is read only where the explorer has it. */
export function AccountTypeHelp() {
  const on = useStatus().data?.quantumSafe === true;
  const make = useQuantum(on).data?.makeUrl;
  return (
    <Info about="the account labels">
      <b>Quantum</b>: an account that only an ML-DSA-65 key can move, a signature built to resist quantum computers. <b>Contract</b>: an address that has code. <b>Standard</b>: an ordinary account controlled by an ECDSA key, which a large quantum computer could break.
      {" "}{make ? <a href={make} target="_blank" rel="noopener noreferrer">Make a quantum account on the Swap</a> : <Link to="/quantum-safe">The Quantum accounts page</Link>}
    </Info>
  );
}
