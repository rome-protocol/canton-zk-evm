import type { ApiStatus } from "./api.ts";

/** The release the first key range is under when its pins do not name one: the first that was pinned, which every chain from before releases were named is on. A later range that names none gets no release, and the check refuses it. */
export const FIRST_ZISK_RELEASE = "1.3.1";

/** What a key range's blocks are proven with. A server from before the STARK sends no kind, and the key is PLONK's. */
export type ProofKind = "plonk" | "stark";

/** The pins a block is checked under: the key of the last range that starts at or before its number, with the file the pins came from, the ZisK release the range is under and, when the server says, the kind of proof its blocks carry. */
export function pinsAt(pins: ApiStatus["pins"], blockNumber: number): { programVK: string; rootC: string; file: string; fromBlock: number; zisk: string | undefined; kind?: ProofKind } {
  let key: { fromBlock: number; programVK: string; rootC: string; zisk?: string; kind?: ProofKind } = { fromBlock: 0, programVK: pins.programVK, rootC: pins.rootC };
  for (const k of pins.keys ?? []) if (k.fromBlock <= blockNumber) key = k;
  return { ...key, zisk: key.zisk ?? (key.fromBlock === 0 ? FIRST_ZISK_RELEASE : undefined), file: pins.file };
}

/** One key range as the check takes it: its keys, release and kind, and the blocks it is for (`untilBlock` is the first block it is no longer for, null for no end). */
export interface KeyRangePin { programVK: string; rootC: string; zisk: string | undefined; kind: ProofKind; fromBlock: number; untilBlock: number | null }

/**
 * The key of a block and the ranges next to it, with their block ranges: what the check needs to refuse a proof of the other kind for a block by the sidecar's own rules.
 * A range before and a range after are enough, since the check looks at one block, and the list stays short.
 */
export function keysAround(pins: ApiStatus["pins"], blockNumber: number): KeyRangePin[] {
  const all: NonNullable<ApiStatus["pins"]["keys"]> = pins.keys && pins.keys.length > 0 ? pins.keys : [{ fromBlock: 0, programVK: pins.programVK, rootC: pins.rootC }];
  const at = all.reduce((found, k, i) => (k.fromBlock <= blockNumber ? i : found), 0);
  return all.slice(Math.max(0, at - 1), at + 2).map((k) => ({
    programVK: k.programVK, rootC: k.rootC, zisk: k.zisk ?? (k.fromBlock === 0 ? FIRST_ZISK_RELEASE : undefined), kind: k.kind ?? "plonk",
    fromBlock: k.fromBlock, untilBlock: all[all.indexOf(k) + 1]?.fromBlock ?? null,
  }));
}

/** The fold key this explorer's pins name for a window that starts at `firstBlock`: the last fold line that starts at or before it; null when there is none (checkpoints are not checked, or not on). */
export function foldKeyAt(pins: ApiStatus["pins"], firstBlock: number): string | null {
  let root: string | null = null;
  for (const k of pins.foldKeys ?? []) if (k.fromBlock <= firstBlock) root = k.foldRoot;
  return root;
}
