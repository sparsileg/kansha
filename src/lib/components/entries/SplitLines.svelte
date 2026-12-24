<script lang="ts" module>
  /** A split line as typed. Its amount is signed as the entry's: positive
   * for spending, negative for a refund. */
  export type Line = { category: string; amount: string; memo: string };

  export const emptyLine = (): Line => ({ category: "", amount: "", memo: "" });

  /** Nothing typed: left out of a save. */
  export const isBlankLine = (l: Line): boolean =>
    l.category.trim() === "" && l.amount.trim() === "" && l.memo.trim() === "";
</script>

<script lang="ts">
  // The split lines of an entry being edited in Review entries (CLI-040),
  // as the register's split panel works (TXN-020): an empty amount is
  // offered what is left, the line it filled follows the others, sums are
  // worked out (REG-035), and Tab out of the last line opens another
  // while some is left. Rust does all the arithmetic.
  import { tick } from "svelte";
  import { call, commands } from "../../api";
  import { blockNonSumChar, formatMoney, isAmountSum, isZeroMoney, parseMoney, sanitizeSumInput } from "../../format/money";
  import NameCombo from "./NameCombo.svelte";

  let {
    lines = $bindable(),
    total,
    names,
    onerror,
  }: {
    lines: Line[];
    /** The entry's amount as typed. */
    total: string;
    /** Categories, and accounts as `[Account]`. */
    names: string[];
    onerror: (e: unknown) => void;
  } = $props();

  let panel = $state<HTMLElement>();
  let remainder = $state<string | null>(null);
  /** The line filled with what was left, and its amount, while the user
   * has not changed it. */
  let auto = $state<{ line: number; value: string } | null>(null);
  let seq = 0;
  let fillSeq = 0;

  /** The total and the amounts typed, but line `skip`'s; null while one
   * is not an amount. */
  function parts(skip = -1): { total: string; parts: string[] } | null {
    const t = parseMoney(total);
    if (t === null) return null;
    const out: string[] = [];
    for (const [i, l] of lines.entries()) {
      if (i === skip || l.amount.trim() === "") continue;
      const a = parseMoney(l.amount);
      if (a === null) return null;
      out.push(a);
    }
    return { total: t, parts: out };
  }

  const left = (p: { total: string; parts: string[] }) => call(commands.splitRemainder(p.total, p.parts));

  /** What an empty line is offered: what is left, unless nothing is or
   * the lines already go past the total. */
  function offered(rest: string, of: string): string {
    return isZeroMoney(rest) || rest.startsWith("-") !== of.startsWith("-") ? "" : formatMoney(rest);
  }

  // What is left, live; the latest answer wins.
  $effect(() => {
    const p = parts();
    const mine = ++seq;
    if (p === null) {
      remainder = null;
      return;
    }
    void left(p).then(
      (r) => {
        if (mine === seq) remainder = r;
      },
      () => {
        if (mine === seq) remainder = null;
      },
    );
  });

  /** What the filled-in line follows, as one key to compare. */
  const follows = $derived.by(() => {
    if (auto === null || lines[auto.line]?.amount !== auto.value) return null;
    const p = parts(auto.line);
    return p === null ? null : JSON.stringify([auto.line, p]);
  });

  $effect(() => {
    if (follows === null) return;
    const [i, p] = JSON.parse(follows) as [number, { total: string; parts: string[] }];
    const mine = ++fillSeq;
    void left(p).then(
      (r) => {
        if (mine !== fillSeq || auto?.line !== i || lines[i]?.amount !== auto.value) return;
        const value = offered(r, p.total);
        if (value === auto.value) return;
        lines[i].amount = value;
        auto = { line: i, value };
      },
      () => {
        /* the remainder shows the problem */
      },
    );
  });

  /** Fill an empty amount with what is left. */
  async function prefill(i: number): Promise<void> {
    if (lines[i]?.amount.trim() !== "") return;
    // A sum just left in another line is worked out first.
    if (!(await settle())) return;
    const p = parts();
    if (p === null) return;
    try {
      const value = offered(await left(p), p.total);
      if (value === "" || lines[i]?.amount.trim() !== "") return;
      lines[i].amount = value;
      auto = { line: i, value };
    } catch {
      /* the remainder shows the problem */
    }
  }

  async function settleLine(i: number): Promise<boolean> {
    const text = lines[i]?.amount ?? "";
    if (!isAmountSum(text)) return true;
    try {
      const r = await call(commands.amountEval(text));
      if (lines[i]?.amount === text) lines[i].amount = formatMoney(r);
      return true;
    } catch (e) {
      onerror(e);
      return false;
    }
  }

  /** Every sum worked out, before a save. False (with the error shown)
   * when one cannot be. */
  export async function settle(): Promise<boolean> {
    for (let i = 0; i < lines.length; i++) if (!(await settleLine(i))) return false;
    return true;
  }

  /** The split just opened: the first line is offered the whole amount
   * and gets the cursor, on its amount when its category is given. */
  export async function start(amount: boolean): Promise<void> {
    await tick();
    await prefill(0);
    await tick();
    const el = field(0, amount ? "amount" : "category");
    el?.focus();
    if (amount) el?.select();
  }

  function field(i: number, what: string): HTMLInputElement | null {
    return panel?.querySelector<HTMLInputElement>(`[aria-label="Split ${i + 1} ${what}"]`) ?? null;
  }

  function onAmount(e: Event & { currentTarget: HTMLInputElement }, i: number) {
    const clean = sanitizeSumInput(e.currentTarget.value, true);
    if (clean !== e.currentTarget.value) e.currentTarget.value = clean;
    lines[i].amount = clean;
    if (auto?.line === i) auto = null;
  }

  function onAmountKey(e: InputEvent, i: number) {
    if (e.data !== "=") return blockNonSumChar(e);
    e.preventDefault();
    void settleLine(i);
  }

  async function add(): Promise<void> {
    lines = [...lines, emptyLine()];
    await tick();
    field(lines.length - 1, "category")?.focus();
  }

  function remove(i: number) {
    lines = lines.filter((_, j) => j !== i);
    if (auto?.line === i) auto = null;
    else if (auto !== null && auto.line > i) auto = { ...auto, line: auto.line - 1 };
  }

  /** Some of the total is not in a line yet. */
  const unassigned = $derived.by(() => {
    const t = parseMoney(total);
    return remainder !== null && t !== null && offered(remainder, t) !== "";
  });

  function onMemoKey(e: KeyboardEvent, i: number) {
    if (e.key !== "Tab" || e.shiftKey || i !== lines.length - 1 || !unassigned) return;
    e.preventDefault();
    void add();
  }
</script>

<div class="split" role="group" aria-label="Split lines" bind:this={panel}>
  <div class="split-line head" aria-hidden="true">
    <span>Category or [Account]</span><span class="num">Amount</span><span>Memo</span><span></span>
  </div>
  {#each lines as l, i (i)}
    <div class="split-line" role="group" aria-label={`Split line ${i + 1}`} onfocusin={() => void prefill(i)}>
      <NameCombo label={`Split ${i + 1} category`} {names} paths bind:value={l.category} />
      <input class="num" aria-label={`Split ${i + 1} amount`} inputmode="decimal" value={l.amount}
        onbeforeinput={(e) => onAmountKey(e, i)} oninput={(e) => onAmount(e, i)} onblur={() => void settleLine(i)} />
      <input aria-label={`Split ${i + 1} memo`} bind:value={l.memo} onkeydown={(e) => onMemoKey(e, i)} />
      <button type="button" tabindex="-1" aria-label={`Remove split ${i + 1}`} onclick={() => remove(i)}>×</button>
    </div>
  {/each}
  <div class="foot">
    <button type="button" onclick={() => void add()}>Add line</button>
    <span class={["rem", { ok: remainder !== null && isZeroMoney(remainder) }]}>
      Remainder: {remainder === null ? "—" : `${isZeroMoney(remainder) ? "✓" : "✗"} ${formatMoney(remainder)}`}
    </span>
  </div>
</div>

<style>
  .split {
    display: grid;
    gap: 2px;
    max-width: 48rem;
    margin-left: 4rem;
  }
  .split-line {
    display: grid;
    grid-template-columns: 2fr 8rem 2fr 2rem;
    align-items: center;
    gap: 2px 0.5rem;
  }
  .split-line input,
  .split-line :global(input) {
    min-width: 0;
    width: 100%;
    box-sizing: border-box;
  }
  .head {
    font-size: var(--fs-header);
    font-weight: 600;
    opacity: 0.85;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .foot {
    display: flex;
    gap: 1rem;
    align-items: center;
  }
  .rem {
    color: var(--bad);
  }
  .rem.ok {
    color: var(--good);
  }
</style>
