/** The status words. Being built: cut by the producer and made by reth, no proof started. Final: proven, checked by the confirmers and committed on Canton. Being proven: made by reth, not on Canton yet. Not indexed yet: final on Canton, and the explorer has not read the block yet. Pending: accepted, in reth's pool, in no block yet. Genesis: the chain's starting block. */
export const STATUS_WORDS = { final: "Final", building: "Being built", proving: "Being proven", unindexed: "Not indexed yet", waiting: "Pending", genesis: "Genesis", replaced: "Replaced", dropped: "Dropped" } as const;
export type Status = keyof typeof STATUS_WORDS;

/** `label` replaces the usual word where a page says more ("Final on Canton" in the title of a transaction). */
export function Chip({ status, label }: { status: Status; label?: string }) {
  return <span className={`chip chip-${status}`}><i className="dot" />{label ?? STATUS_WORDS[status]}</span>;
}
