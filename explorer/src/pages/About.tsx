import { CardHead } from "../components/Cards.tsx";
import { ABOUT_CHAIN, ABOUT_NOT_SHOWN, ABOUT_READER, ABOUT_SHOWN, FOOTER_LINE } from "../copy.ts";
import { plural, utcMinute } from "../format.ts";
import { useHealth } from "../useStatus.ts";

/** One entry of `undoHistory` in the soft_confirmation row's value (server/indexer/soft.ts, `UndoEntry`). */
interface UndoEntry { at: string; first: number; last: number; attempts: number; transactions: number; cause: string | null; notFinal: number; lost: number }

/** What became of the transactions of an undone block: all final, or how many are not, or lost. */
const outcome = (e: UndoEntry) => [e.notFinal > 0 ? `${e.notFinal} not final` : null, e.lost > 0 ? `${e.lost} lost` : null].filter(Boolean).join(", ") || "all final";

/** What this explorer shows: the chain in a sentence, what is shown and what is not, and where the numbers come from. The pages keep to a title, a number and a short line; the rest is here. */
export function About() {
  const row = useHealth().data?.checks.find((c) => c.id === "soft_confirmation");
  const history = [...((row?.value as { undoHistory?: UndoEntry[] } | undefined)?.undoHistory ?? [])].reverse();
  return (
    <>
      <section className="card" aria-labelledby="about-h">
        <CardHead as="h1" title={<span id="about-h">What this explorer shows</span>} />
        <p>{ABOUT_CHAIN}</p>
        <h2 className="about-h">Shown</h2>
        <p>{ABOUT_SHOWN}</p>
        <h2 className="about-h">Not shown</h2>
        <p>{ABOUT_NOT_SHOWN}</p>
        <h2 className="about-h">Where the numbers come from</h2>
        <p>{ABOUT_READER} {FOOTER_LINE}</p>
      </section>
      {row && (
        <section className="card" id="history" aria-labelledby="history-h">
          <CardHead as="h2" title={<span id="history-h">Undone blocks, last day</span>} />
          {history.length === 0 ? <p>No block with transactions was undone in the last day.</p> : (
            <ul className="lostlist">
              {history.map((e) => <li key={`${e.at}-${e.first}-${e.cause}`}>{`${utcMinute(Date.parse(e.at))} · ${e.first === e.last ? `block ${e.first}` : `blocks ${e.first}–${e.last}`} · ${plural(e.attempts, "attempt")} · ${plural(e.transactions, "transaction")} · ${e.cause ?? "cause not known"} · ${outcome(e)}`}</li>)}
            </ul>
          )}
        </section>
      )}
    </>
  );
}
