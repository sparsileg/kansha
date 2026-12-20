// Money parsing and display. String operations only: no floats, no
// arithmetic on amounts (CONVENTIONS; spec §17.3). Canonical form is the
// Rust `Money` string: "-1234.56", always two decimals.

// Thousands commas, when used, group every three digits: "1,234",
// never "1,2,3".
const TYPED = /^([+-])?(\d{1,3}(?:,\d{3})+|\d+)?(?:\.(\d*))?$/;

/**
 * Parse what the user typed ("1,234.56", "-5", ".5", "+7.1") into a
 * canonical amount string, or `null` when it is not a valid amount.
 * More than two decimals is rejected, never rounded.
 */
export function parseMoney(input: string): string | null {
  const s = input.trim().replace(/^\$/, "").replace(/^([+-])\$/, "$1");
  const m = TYPED.exec(s);
  if (!m) return null;
  const [, sign, intRaw, frac = ""] = m;
  if (intRaw === undefined && frac === "") return null;
  if (frac.length > 2) return null;
  const intPart = (intRaw ?? "").replace(/,/g, "").replace(/^0+(?=\d)/, "") || "0";
  const cents = frac.padEnd(2, "0");
  const negative = sign === "-" && !(intPart === "0" && cents === "00");
  return `${negative ? "-" : ""}${intPart}.${cents}`;
}

function group(digits: string): string {
  return digits.replace(/\B(?=(\d{3})+$)/g, ",");
}

/** A count with thousands separators: 30947 → "30,947". */
export function formatCount(n: number): string {
  return `${n < 0 ? "-" : ""}${group(String(Math.abs(n)))}`;
}

/** "1234.5" style canonical string → "1,234.50" ; negative keeps "-". */
export function formatMoney(canonical: string): string {
  const negative = canonical.startsWith("-");
  const body = negative ? canonical.slice(1) : canonical;
  const [i, f = ""] = body.split(".");
  return `${negative ? "-" : ""}${group(i)}.${f.padEnd(2, "0")}`;
}

/** True for "0", "0.00", "-0.00" and the like. */
export function isZeroMoney(canonical: string): boolean {
  return /^-?0+(\.0+)?$/.test(canonical);
}

/** Debit-normal display for liability accounts: flips the sign text. */
export function negateMoney(canonical: string): string {
  if (canonical.startsWith("-")) return canonical.slice(1);
  return isZeroMoney(canonical) ? canonical : `-${canonical}`;
}

/**
 * Split a signed amount into the Payment and Deposit register columns
 * (D-10). Negative → payment (magnitude); positive → deposit; zero → both
 * empty. Values are display-formatted.
 */
export function splitPaymentDeposit(canonical: string): {
  payment: string;
  deposit: string;
} {
  if (isZeroMoney(canonical)) return { payment: "", deposit: "" };
  if (canonical.startsWith("-"))
    return { payment: formatMoney(canonical.slice(1)), deposit: "" };
  return { payment: "", deposit: formatMoney(canonical) };
}

/**
 * Combine the two entry fields into one signed canonical amount, or `null`
 * when both are empty, both are set, or either is invalid. Typing in one
 * field clears the other, so at most one is normally set.
 */
export function combinePaymentDeposit(
  payment: string,
  deposit: string,
): string | null {
  const p = payment.trim() ? parseMoney(payment) : null;
  const d = deposit.trim() ? parseMoney(deposit) : null;
  if (payment.trim() && p === null) return null;
  if (deposit.trim() && d === null) return null;
  if (p !== null && d !== null) return null;
  if (p !== null) return negateMoney(p.replace(/^-/, ""));
  return d;
}

/**
 * Keep only what an amount field may hold: digits, thousands commas, and
 * one decimal point with at most two decimals. No sign: the field (Payment
 * or Deposit) carries the direction.
 */
export function sanitizeAmountInput(text: string): string {
  const out = text.replace(/[^0-9.,]/g, "");
  const dot = out.indexOf(".");
  if (dot < 0) return out;
  return out.slice(0, dot + 1) + out.slice(dot + 1).replace(/[.,]/g, "").slice(0, 2);
}

/**
 * A split line's amount field: as `sanitizeAmountInput`, plus one leading
 * `-` for a line that goes the other way from the total (TXN-020).
 */
export function sanitizeSplitAmountInput(text: string): string {
  const minus = text.trimStart().startsWith("-");
  return (minus ? "-" : "") + sanitizeAmountInput(text);
}

/** Block a typed character that can never be part of a split amount. */
export function blockNonSplitAmountChar(e: InputEvent): void {
  if (e.data && /[^0-9.,-]/.test(e.data)) e.preventDefault();
}

/** Block a typed character that can never be part of an amount. */
export function blockNonAmountChar(e: InputEvent): void {
  if (e.data && /[^0-9.,]/.test(e.data)) e.preventDefault();
}

/**
 * True when an amount field holds a sum to work out (REG-035): any of
 * `+ * /`, or a `-` after the first character ("10-2.5"). A lone leading
 * sign is not a sum. Rust does the arithmetic (`amountEval`).
 */
export function isAmountSum(text: string): boolean {
  const t = text.trim();
  return /[+*/]/.test(t) || t.slice(1).includes("-");
}

/**
 * A register amount field that also takes a sum (REG-035) or a currency
 * code at its end (REG-036): those keep digits, commas, points, spaces,
 * and `+ - * /` (each number's decimals are checked when it is worked
 * out), and the code; anything else is cleaned as
 * `sanitizeAmountInput`, or `sanitizeSplitAmountInput` for a split line.
 */
export function sanitizeSumInput(text: string, split = false): string {
  const code = /\s*[a-z]+\s*$/i.exec(text)?.[0] ?? "";
  const body = text.slice(0, text.length - code.length);
  if (code || isAmountSum(body)) return body.replace(/[^0-9.,+\-*/ ]/g, "") + code;
  return split ? sanitizeSplitAmountInput(body) : sanitizeAmountInput(body);
}

/** Block a typed character that can never be part of an amount or a
 * sum. `=` is the caller's: it works the sum out. */
export function blockNonSumChar(e: InputEvent): void {
  if (e.data && /[^0-9.,+\-*/ a-z]/i.test(e.data)) e.preventDefault();
}

/** True when an amount field ends in letters: a currency code, "85 eur"
 * (REG-036). Rust reads and converts it (`fxConvert`). */
export function isForeignAmount(text: string): boolean {
  return /[a-z]$/i.test(text.trim());
}

/** A whole-dollar canonical amount ("1235.00") as "1,235": for reports
 * shown without cents, which Rust has already rounded. */
export function formatMoneyWhole(canonical: string): string {
  return formatMoney(canonical).replace(/\.\d+$/, "");
}
