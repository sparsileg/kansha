// Search the User's Guide inside the app (#85). Help text, not money:
// a plain substring search over the guide's sections, which is fast at
// its size (about 22,500 words).
//
// A query is its words, all required, ignoring case. The index terms
// count as other ways to say it: a Quicken word ("QuickFill") or a term
// name stands for the words that mark that term in the PDF's index.
// Heading matches rank first, then sections by how often the words occur.

import type { Guide, GuideChapter, GuideSection } from "../types/bindings";

export interface GuideHit {
  chapter: GuideChapter;
  section: GuideSection;
  /** Text around the first match, the match itself apart. */
  before: string;
  match: string;
  after: string;
}

const MAX_HITS = 50;

const WORDY = /[\p{L}\p{N}]/u;

/** Where `term` next occurs in `low` from `from` at the start of a word
 * (#92: "rth" is not found in "worth"; "split" is in "splits"); -1 when
 * it does not. A term that starts with a mark ("#tags") may follow a
 * letter. */
export function wordAt(low: string, term: string, from = 0): number {
  if (term === "") return -1;
  const free = !WORDY.test(term[0]);
  for (let i = low.indexOf(term, from); i !== -1; i = low.indexOf(term, i + 1)) {
    if (free || i === 0 || !WORDY.test(low[i - 1])) return i;
  }
  return -1;
}

const has = (low: string, term: string) => wordAt(low, term) !== -1;

/** The query's terms, lower case, all required: each word, and each
 * "quoted phrase" whole (an unclosed quote runs to the end). */
export function queryTerms(query: string): string[] {
  return parse(query).map((t) => t.text);
}

function parse(query: string): { text: string; quoted: boolean }[] {
  const out: { text: string; quoted: boolean }[] = [];
  for (const m of query.toLowerCase().matchAll(/"([^"]*)"?|(\S+)/g)) {
    const t = (m[1] ?? m[2] ?? "").replace(/\s+/g, " ").trim();
    if (t !== "" && !out.some((o) => o.text === t)) out.push({ text: t, quoted: m[1] !== undefined });
  }
  return out;
}

/** The guide's text in one string, and its words with how often each
 * occurs; worked out once per guide. */
const corpora = new WeakMap<Guide, { all: string; vocab: Map<string, number> }>();
function corpus(guide: Guide): { all: string; vocab: Map<string, number> } {
  let c = corpora.get(guide);
  if (!c) {
    const all = guide.chapters
      .flatMap((ch) => ch.sections.map((s) => `${s.title} ${s.text}`))
      .join("\n")
      .toLowerCase();
    const vocab = new Map<string, number>();
    for (const [w] of all.matchAll(/[\p{L}\p{N}]+/gu)) vocab.set(w, (vocab.get(w) ?? 0) + 1);
    c = { all, vocab };
    corpora.set(guide, c);
  }
  return c;
}

/** Edits from `a` to `b` (Levenshtein), or `max + 1` once past `max`. */
export function editDistance(a: string, b: string, max: number): number {
  if (Math.abs(a.length - b.length) > max) return max + 1;
  let prev = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const row = [i];
    let least = i;
    for (let j = 1; j <= b.length; j++) {
      row[j] = Math.min(prev[j] + 1, row[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      least = Math.min(least, row[j]);
    }
    if (least > max) return max + 1;
    prev = row;
  }
  return prev[b.length];
}

/** A word the guide does not hold, read as the nearest guide word: one
 * edit away, two for 8 letters or more; ties to the commoner word (#92).
 * Words found at a word start, words under 3 letters, and quoted phrases
 * stay. */
function fixTypos(guide: Guide, terms: { text: string; quoted: boolean }[]): string[] {
  const { all, vocab } = corpus(guide);
  return terms.map(({ text, quoted }) => {
    if (quoted || text.length < 3 || !/^[\p{L}\p{N}]+$/u.test(text) || has(all, text)) return text;
    const max = text.length >= 8 ? 2 : 1;
    let best = text;
    let bestD = max + 1;
    let bestN = 0;
    for (const [w, n] of vocab) {
      if (w.length < 3) continue;
      const d = editDistance(text, w, max);
      if (d > max) continue;
      if (d < bestD || (d === bestD && n > bestN)) {
        best = w;
        bestD = d;
        bestN = n;
      }
    }
    return best;
  });
}

/** What the search looked for in place of `query`, when a typo was read
 * as a guide word (#92); else null. */
export function correctedQuery(guide: Guide, query: string): string | null {
  const own = queryTerms(query);
  const alts = alternatives(guide, query);
  if (alts.length === 0) return null;
  const used = alts[0];
  return used.some((t, i) => t !== own[i]) ? used.map((t) => (t.includes(" ") ? `"${t}"` : t)).join(" ") : null;
}

/** The ways to read `query`: its own terms first, then the words of the
 * index term it names, each set all required. */
export function alternatives(guide: Guide, query: string): string[][] {
  const parsed = parse(query);
  if (parsed.length === 0) return [];
  const q = parsed.map((t) => t.text).join(" ");
  const names = new Set<string>([q]);
  for (const s of guide.see) if (s.from.toLowerCase() === q) names.add(s.to.toLowerCase());
  // An index word is not a typo, even when the text lacks it.
  const named = names.size > 1 || guide.terms.some((t) => t.name.toLowerCase() === q);
  const own = named ? parsed.map((t) => t.text) : fixTypos(guide, parsed);
  const out: string[][] = [own];
  for (const t of guide.terms) {
    if (!names.has(t.name.toLowerCase())) continue;
    // A term word is a phrase: kept whole, not split into words.
    for (const w of [t.name, ...t.words]) {
      const phrase = w.toLowerCase().trim();
      if (phrase !== "" && !out.some((a) => a.length === 1 && a[0] === phrase)) out.push([phrase]);
    }
  }
  return out;
}

/** Every word and phrase the query can match, longest first: what to
 * mark in the text. */
export function markTerms(guide: Guide, query: string): string[] {
  const all = new Set(alternatives(guide, query).flat());
  return [...all].sort((a, b) => b.length - a.length);
}

function count(text: string, word: string): number {
  let n = 0;
  for (let i = wordAt(text, word); i !== -1 && n < 20; i = wordAt(text, word, i + word.length)) n++;
  return n;
}

/** Where a term occurs: its start and end. */
interface At {
  term: number;
  start: number;
  end: number;
}

/** The shortest stretch holding every term once at least; `places`
 * in order of `start`. Null when a term is missing. */
export function closest(places: At[], terms: number): { start: number; end: number; first: number } | null {
  const have = new Map<number, number>();
  let best: { start: number; end: number; first: number } | null = null;
  let lo = 0;
  for (let hi = 0; hi < places.length; hi++) {
    have.set(places[hi].term, (have.get(places[hi].term) ?? 0) + 1);
    while (have.size === terms) {
      const stretch = { start: places[lo].start, end: Math.max(...places.slice(lo, hi + 1).map((p) => p.end)), first: lo };
      if (!best || stretch.end - stretch.start < best.end - best.start) best = stretch;
      const t = places[lo].term;
      const n = (have.get(t) ?? 1) - 1;
      if (n === 0) have.delete(t);
      else have.set(t, n);
      lo++;
    }
  }
  return best;
}

function placesIn(text: string, terms: string[]): At[] {
  const out: At[] = [];
  terms.forEach((w, term) => {
    for (let i = wordAt(text, w), n = 0; i !== -1 && n < 200; i = wordAt(text, w, i + w.length), n++) {
      out.push({ term, start: i, end: i + w.length });
    }
  });
  return out.sort((a, b) => a.start - b.start);
}

/** How near the terms sit: up to 60 when side by side, nothing once
 * they are about 100 words apart. One term: nothing. */
function nearness(stretch: { start: number; end: number } | null, terms: string[]): number {
  if (terms.length < 2 || !stretch) return 0;
  const gap = stretch.end - stretch.start - terms.reduce((n, t) => n + t.length, 0);
  return Math.max(0, 60 - Math.floor(Math.max(0, gap) / 10));
}

function snippet(text: string, low: string, terms: string[]): Pick<GuideHit, "before" | "match" | "after"> {
  let at = -1;
  let len = 0;
  // Several terms: where they sit closest, marked whole when short.
  const stretch = terms.length > 1 ? closest(placesIn(low, terms), terms.length) : null;
  if (stretch) {
    at = stretch.start;
    len = stretch.end - stretch.start <= 80 ? stretch.end - stretch.start : (terms.find((t) => low.startsWith(t, at))?.length ?? 0);
  } else {
    for (const t of terms) {
      const i = wordAt(low, t);
      if (i !== -1 && (at === -1 || i < at)) {
        at = i;
        len = t.length;
      }
    }
  }
  if (at === -1) return { before: "", match: "", after: text.slice(0, 140) + (text.length > 140 ? "…" : "") };
  let start = Math.max(0, at - 60);
  if (start > 0) start = text.indexOf(" ", start) + 1 || start;
  if (start > at) start = at;
  let end = Math.min(text.length, at + len + 100);
  if (end < text.length) end = text.lastIndexOf(" ", end) > at + len ? text.lastIndexOf(" ", end) : end;
  return {
    before: (start > 0 ? "…" : "") + text.slice(start, at),
    match: text.slice(at, at + len),
    after: text.slice(at + len, end) + (end < text.length ? "…" : ""),
  };
}

/** The sections that match `query`, best first; at most 50. A section
 * matches when it holds every term of one reading. Heading matches
 * come first; then sections where the terms sit close; then by how
 * often they occur; then in the guide's order. */
export function searchGuide(guide: Guide, query: string): GuideHit[] {
  const alts = alternatives(guide, query);
  if (alts.length === 0) return [];
  const scored: { hit: GuideHit; score: number; order: number }[] = [];
  let order = 0;
  for (const chapter of guide.chapters) {
    for (const section of chapter.sections) {
      order++;
      const title = section.title.toLowerCase();
      const text = section.text.toLowerCase();
      let best = -1;
      let used: string[] = [];
      for (const alt of alts) {
        if (!alt.every((w) => has(title, w) || has(text, w))) continue;
        const inTitle = alt.every((w) => has(title, w));
        const near = nearness(closest(placesIn(text, alt), alt.length), alt);
        const score = (inTitle ? 1000 : 0) + near + alt.reduce((n, w) => n + count(text, w), 0);
        if (score > best) {
          best = score;
          used = alt;
        }
      }
      if (best < 0) continue;
      // The snippet shows the reading that ranked it, if the text holds it.
      const shown = used.every((w) => has(text, w)) ? used : alts.flat();
      scored.push({ hit: { chapter, section, ...snippet(section.text, text, shown) }, score: best, order });
    }
  }
  scored.sort((a, b) => b.score - a.score || a.order - b.order);
  return scored.slice(0, MAX_HITS).map((s) => s.hit);
}

/** The chapter that holds section `id`, and the section. */
export function findSection(guide: Guide, id: string): { chapter: GuideChapter; section: GuideSection } | null {
  for (const chapter of guide.chapters) {
    const section = chapter.sections.find((s) => s.id === id);
    if (section) return { chapter, section };
  }
  return null;
}

/** Wrap each occurrence of `terms` (lower case) in the text under `root`
 * in <mark>; returns the marks, in document order. */
export function markText(root: HTMLElement, terms: string[]): HTMLElement[] {
  if (terms.length === 0) return [];
  const walker = root.ownerDocument.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  for (let n = walker.nextNode(); n; n = walker.nextNode()) nodes.push(n as Text);
  const marks: HTMLElement[] = [];
  // Where each mark starts in the page's text, for nearestMark.
  let offset = 0;
  for (const node of nodes) {
    let rest: Text = node;
    let pos = offset;
    offset += node.data.length;
    for (;;) {
      const low = rest.data.toLowerCase();
      let at = -1;
      let len = 0;
      for (const t of terms) {
        const i = wordAt(low, t);
        if (i !== -1 && (at === -1 || i < at)) {
          at = i;
          len = t.length;
        }
      }
      if (at === -1) break;
      const hit = rest.splitText(at);
      rest = hit.splitText(len);
      const mark = root.ownerDocument.createElement("mark");
      mark.dataset.term = hit.data.toLowerCase();
      mark.dataset.at = String(pos + at);
      pos += at + len;
      hit.replaceWith(mark);
      mark.append(hit);
      marks.push(mark);
    }
  }
  return marks;
}

/** Where to take the reader among `marks` (from markText, in page
 * order): the first mark of the shortest stretch of text holding every
 * one of `terms`; else the first mark. */
export function nearestMark(marks: HTMLElement[], terms: string[]): HTMLElement | undefined {
  if (terms.length < 2) return marks[0];
  const places: (At & { mark: HTMLElement })[] = [];
  for (const mark of marks) {
    const term = terms.indexOf(mark.dataset.term ?? "");
    const start = Number(mark.dataset.at);
    if (term !== -1) places.push({ term, start, end: start + (mark.textContent ?? "").length, mark });
  }
  const run = closest(places, terms.length);
  return run ? places[run.first].mark : marks[0];
}
