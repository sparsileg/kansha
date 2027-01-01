/** The `n` items with the highest score, highest first; of equal ones
 * the earlier first, as a stable sort gives. One pass, each item scored
 * once: sorting a whole report for its five longest lines scored every
 * line at each comparison (#164). */
export function best<T>(items: readonly T[], n: number, score: (item: T) => number): T[] {
  const kept: { item: T; score: number }[] = [];
  for (const item of items) {
    const s = score(item);
    if (kept.length === n && s <= kept[n - 1].score) continue;
    let at = kept.length;
    while (at > 0 && kept[at - 1].score < s) at--;
    kept.splice(at, 0, { item, score: s });
    if (kept.length > n) kept.pop();
  }
  return kept.map((k) => k.item);
}
