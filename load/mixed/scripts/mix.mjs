// Which kind of action the mix sends next: a draw over the weights of config.json's mix.weights. A kind with weight 0 is never drawn, so adding a kind at weight 0 leaves a mix as it was.
/** @param {Record<string, number>} weights  @returns {(rnd?: () => number) => string} */
export function kindPicker(weights) {
  const list = Object.entries(weights);
  const total = list.reduce((a, [, v]) => a + v, 0);
  return (rnd = Math.random) => { let r = rnd() * total; for (const [k, v] of list) { if ((r -= v) < 0) return k; } return list[0][0]; };
}
