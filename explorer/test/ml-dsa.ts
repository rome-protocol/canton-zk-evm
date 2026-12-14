import type { MlDsaSettings, SlhDsaSettings } from "../server/quantum.ts";

/** The release's `ostiaMlDsa` as the live chain's genesis holds it (`config.ostiaMlDsa`): the 12-07 prices and times, ML-DSA-87 from `time87`, and the release's prices from T. */
export const V1_GENESIS = {
  time: 1796650920, base44: 39168, base65: 65720, perWord: 42, time87: 1797066000, base87: 112000,
  prices: [{ time: 1797066000, base44: 24057, base65: 37380, base87: 56743, perWord: 6 }],
};
/** The same, as the explorer reads it. */
export const V1: MlDsaSettings = {
  time: 1796650920, time87: 1797066000,
  entries: [{ time: 1796650920, base44: 39168, base65: 65720, base87: 112000, perWord: 42 }, { time: 1797066000, base44: 24057, base65: 37380, base87: 56743, perWord: 6 }],
};
/** The release time T (2026-12-12T09:00:00Z). */
export const T = 1797066000;

/** `ostiaSlhDsa` as the explorer reads it, and as a genesis holds it: the settings A of guest/slhdsa/vectors/slhdsa.json (made-up prices and a made-up time, not a release's). */
export const SLH: SlhDsaSettings = { time: 100, base128s: 1000, base192s: 2000, base256s: 3000, perWord: 6 };
