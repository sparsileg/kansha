<script lang="ts">
  // The User's Guide inside the app (UI-048, #84; search #85): contents
  // or search results on the left, a chapter on the right. Each section
  // shown is a history entry, so Back and Forward walk the guide too.
  import Modal from "../lib/components/Modal.svelte";
  import SearchBox from "../lib/components/SearchBox.svelte";
  import { openGuide } from "../lib/shell/actions";
  import { guideFlags } from "../lib/guide/flags";
  import {
    alternatives,
    correctedQuery,
    findSection,
    markTerms,
    markText,
    nearestMark,
    searchGuide,
  } from "../lib/guide/search";
  import { guideState } from "../lib/state/guide.svelte";
  import { viewState } from "../lib/state/view.svelte";
  import type { GuideChapter } from "../lib/types/bindings";

  const q = $derived(viewState.params.q ?? "");
  const guide = $derived(guideState.guide);
  const at = $derived.by(() => {
    if (!guide) return null;
    const id = viewState.params.section;
    const found = id ? findSection(guide, id) : null;
    if (found) return found;
    const chapter = guide.chapters[0];
    return chapter ? { chapter, section: chapter.sections[0] } : null;
  });
  const searching = $derived(guide != null && q.trim() !== "");
  const hits = $derived(guide && searching ? searchGuide(guide, q) : []);
  const marks = $derived(guide && searching ? markTerms(guide, q) : []);
  /** The query's own terms, typos read as guide words (#92). */
  const own = $derived(guide && searching ? (alternatives(guide, q)[0] ?? []) : []);
  const fixed = $derived(guide && searching ? correctedQuery(guide, q) : null);

  // Previous and next chapter (#89).
  const chapterAt = $derived(guide && at ? guide.chapters.indexOf(at.chapter) : -1);
  const prevChapter = $derived<GuideChapter | undefined>(guide && chapterAt > 0 ? guide.chapters[chapterAt - 1] : undefined);
  const nextChapter = $derived<GuideChapter | undefined>(guide && chapterAt >= 0 ? guide.chapters[chapterAt + 1] : undefined);
  const chapterName = (c: GuideChapter) => `${c.appendix ? `Appendix ${c.label}` : c.label}. ${c.title}`;

  let text = $state("");
  $effect(() => {
    text = q;
  });
  let page: HTMLElement | undefined = $state();

  $effect(() => {
    void guideState.load();
  });

  function go(section: string, query = "") {
    viewState.navigate("guide", query.trim() === "" ? { section } : { section, q: query });
  }

  function search(e: SubmitEvent) {
    e.preventDefault();
    // The same search again: the next match (#90).
    if (searching && text.trim() === q.trim()) {
      step(1);
      return;
    }
    const section = at?.section.id;
    const params = { ...(section ? { section } : {}), ...(text.trim() !== "" ? { q: text.trim() } : {}) };
    viewState.navigate("guide", params);
  }

  function onBoxKey(e: KeyboardEvent) {
    if (e.key === "Enter" && e.shiftKey && searching && text.trim() === q.trim()) {
      e.preventDefault();
      step(-1);
    }
  }

  // ── The section being read (#88) ──────────────────────────────────
  /** The section being read, once the reader scrolls; until then (null)
   * the section opened. */
  let reading = $state<string | null>(null);
  /** The reader has scrolled by hand since the section opened. Until
   * then the section opened stays marked: a short one near a chapter's
   * end cannot reach the top, so the rules below would pass it by. */
  let byHand = false;
  // Watched, not handled: these only say the reader is moving the page.
  $effect(() => {
    const el = page;
    if (!el) return;
    const kinds = ["wheel", "keydown", "pointerdown", "touchstart"] as const;
    const mark = () => (byHand = true);
    for (const k of kinds) el.addEventListener(k, mark, { passive: true });
    el.addEventListener("pointerdown", clickedIn);
    return () => {
      for (const k of kinds) el.removeEventListener(k, mark);
      el.removeEventListener("pointerdown", clickedIn);
    };
  });

  /** A click in the text: the reader is reading there; mark its section. */
  function clickedIn(e: Event) {
    const target = e.target as Node;
    if (!page || !at || !page.querySelector(".doc")?.contains(target)) return;
    const ids = new Map([...page.querySelectorAll(".doc [id]")].map((el) => [el.id, el]));
    let id: string | null = at.chapter.id;
    for (const s of at.chapter.sections) {
      if (s.level === 1) continue;
      const el = ids.get(s.id);
      if (el && (el === target || el.contains(target) || (el.compareDocumentPosition(target) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0)) id = s.id;
    }
    reading = id;
  }

  function onScroll() {
    if (!page || !at || !byHand) return;
    const box = page.getBoundingClientRect();
    const ids = new Map([...page.querySelectorAll(".doc [id]")].map((e) => [e.id, e]));
    // The section whose heading was last scrolled past a reading line:
    // near the top of the page, until the last screenful, where the line
    // slides down to the bottom as the page does. So the short sections
    // at a chapter's end are marked one by one, none passed over.
    const left = page.scrollHeight - page.clientHeight - page.scrollTop;
    const high = box.top + 16;
    const line = left >= page.clientHeight ? high : high + (box.bottom - high) * (1 - Math.max(0, left) / page.clientHeight);
    let id: string | null = at.chapter.id;
    for (const s of at.chapter.sections) {
      if (s.level === 1) continue;
      const el = ids.get(s.id);
      if (el && el.getBoundingClientRect().top <= line) id = s.id;
    }
    reading = id;
  }

  /** The contents entry to mark: the level-2 section that holds the
   * one being read (or opened). */
  const tocAt = $derived.by(() => {
    if (!at) return null;
    const secs = at.chapter.sections;
    let i = secs.findIndex((s) => s.id === (reading ?? at.section.id));
    while (i >= 0 && secs[i].level > 2) i--;
    return i >= 0 && secs[i].level === 2 ? secs[i].id : null;
  });

  // ── Stepping through the matches (#90) ────────────────────────────
  /** The marked matches of the section open, in page order. */
  let stepMarks: HTMLElement[] = [];
  let stepAt = $state(-1);
  let stepCount = $state(0);
  /** Where the next section opened by a step starts. */
  let startAt: "first" | "last" | null = null;
  const resultAt = $derived(at ? hits.findIndex((h) => h.section.id === at.section.id) : -1);

  function setCurrent(i: number, scroll: boolean) {
    for (const m of page?.querySelectorAll("mark.now") ?? []) m.classList.remove("now");
    stepAt = i;
    const m = stepMarks[i];
    if (!m) return;
    m.classList.add("now");
    if (scroll && "scrollIntoView" in m) m.scrollIntoView({ block: "center" });
  }

  function step(dir: 1 | -1) {
    if (hits.length === 0) return;
    const i = stepAt + dir;
    if (i >= 0 && i < stepMarks.length) {
      setCurrent(i, true);
      return;
    }
    // Past this section's matches: the next (or previous) result.
    const r = resultAt === -1 ? (dir > 0 ? 0 : hits.length - 1) : (resultAt + dir + hits.length) % hits.length;
    const next = hits[r];
    if (at && next.section.id === at.section.id) {
      setCurrent(dir > 0 ? 0 : stepMarks.length - 1, true);
      return;
    }
    startAt = dir > 0 ? "first" : "last";
    go(next.section.id, q);
  }

  // ── Pictures at full size (#91) ───────────────────────────────────
  let zoom = $state<{ src: string; caption: string; width: number; height: number } | null>(null);

  /** The picture's own size, scaled down (never up) to fit the window
   * with the dialog's title, padding, and edge. Set in pixels, so the
   * dialog's width follows it exactly: a size left to CSS max-width and
   * max-height let the dialog come out narrower than the picture. */
  function zoomSize(img: HTMLImageElement): { width: number; height: number } {
    const w = img.naturalWidth || img.width;
    const h = img.naturalHeight || img.height;
    if (!w || !h) return { width: 0, height: 0 };
    const room = { w: window.innerWidth * 0.96 - 40, h: window.innerHeight * 0.9 - 100 };
    const k = Math.min(1, room.w / w, room.h / h);
    return { width: Math.floor(w * k), height: Math.floor(h * k) };
  }
  let zoomFrom: HTMLElement | null = null;

  function closeZoom() {
    zoom = null;
    zoomFrom?.focus();
    zoomFrom = null;
  }

  /** A click in the guide: a picture opens full size; a link to another
   * section moves there; anything else, the system's browser (the guide
   * has none today). */
  async function onLink(e: MouseEvent) {
    const el = e.target as HTMLElement;
    const img = guideFlags.zoom ? el.closest<HTMLImageElement>("figure.shot img") : null;
    if (img) {
      zoomFrom = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      const caption = img.closest("figure")?.querySelector("figcaption")?.textContent?.trim() ?? "";
      zoom = { src: img.src, caption, ...zoomSize(img) };
      return;
    }
    const a = el.closest("a");
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute("href") ?? "";
    if (href.startsWith("#")) {
      go(href.slice(1));
    } else if (/^https?:/.test(href)) {
      try {
        const { openUrl } = await import("@tauri-apps/plugin-opener");
        await openUrl(href);
      } catch {
        // No browser: the link stays where it is.
      }
    }
  }

  // After the chapter is drawn: mark the search words, then bring the
  // section (where its words sit closest, when searching) into view.
  $effect(() => {
    const where = at;
    const terms = marks;
    const words = own;
    reading = null;
    byHand = false;
    if (!page || !where) return;
    const doc = page.querySelector<HTMLElement>(".doc");
    if (!doc) return;
    const found = doc.dataset.marked === "1" ? [...doc.querySelectorAll<HTMLElement>("mark")] : markText(doc, terms);
    doc.dataset.marked = "1";
    const byId = (id: string) => [...doc.querySelectorAll("[id]")].find((e) => e.id === id);
    const heading = where.section.level === 1 ? undefined : byId(where.section.id);
    // The section's matches, up to the next section's heading (#85).
    const sections = where.chapter.sections;
    const nextId = sections[sections.findIndex((s) => s.id === where.section.id) + 1]?.id;
    const next = nextId ? byId(nextId) : undefined;
    const after = (a: Node, b: Node) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    const inSection = found.filter((m) => (!heading || heading.contains(m) || after(heading, m)) && (!next || after(m, next)));
    stepMarks = terms.length === 0 ? [] : inSection.length > 0 ? inSection : found;
    stepCount = stepMarks.length;
    const from = startAt;
    startAt = null;
    const first =
      from === "first" ? stepMarks[0] : from === "last" ? stepMarks[stepMarks.length - 1] : nearestMark(stepMarks, words);
    setCurrent(first ? stepMarks.indexOf(first) : -1, false);
    const target = first ?? heading;
    const box = page;
    const place = () => {
      if (target && "scrollIntoView" in target) target.scrollIntoView({ block: first ? "center" : "start" });
      else box.scrollTop = 0;
    };
    place();
    // The pictures are drawn after the text: each one above the target
    // pushes it down. Place it again once they are, unless the reader
    // has moved on.
    const token = ++placing;
    const pictures = [...doc.querySelectorAll("img")].filter((i) => !i.complete || i.naturalHeight === 0);
    if (pictures.length === 0) return;
    void Promise.all(pictures.map((i) => (typeof i.decode === "function" ? i.decode().catch(() => {}) : undefined))).then(
      () => {
        if (token === placing) place();
      },
    );
  });
  let placing = 0;
</script>

<section class="guide" class:zoomable={guideFlags.zoom}>
  <aside class="side">
    <form class="find" role="search" onsubmit={search}>
      <SearchBox
        data-find-box
        aria-label="Search the guide"
        placeholder="Search the guide"
        bind:value={text}
        onkeydown={onBoxKey}
      />
    </form>
    {#if searching && hits.length > 0}
      <div class="steps">
        <span aria-live="polite">
          {stepAt >= 0 ? `Match ${stepAt + 1} of ${stepCount}` : "No match here"}{resultAt >= 0
            ? ` · Result ${resultAt + 1} of ${hits.length}`
            : ""}
        </span>
        <button type="button" aria-label="Previous match" title="Previous match (Shift+Enter)" onclick={() => step(-1)}>▲</button>
        <button type="button" aria-label="Next match" title="Next match (Enter)" onclick={() => step(1)}>▼</button>
      </div>
    {/if}
    {#if searching}
      <div class="results-head">
        <span>{hits.length === 0 ? "No matches" : `${hits.length}${hits.length === 50 ? "+" : ""} ${hits.length === 1 ? "match" : "matches"}`} for “{q}”</span>
        <button type="button" onclick={() => at && go(at.section.id)}>Contents</button>
      </div>
      {#if fixed}
        <p class="fixed">Showing results for <b>{fixed}</b></p>
      {/if}
      <ol class="hits" aria-label="Search results">
        {#each hits as h (h.section.id)}
          <li>
            <button type="button" class:cur={at?.section.id === h.section.id} onclick={() => go(h.section.id, q)}>
              <span class="where">{h.chapter.title}{h.section.level > 1 ? ` › ${h.section.title}` : ""}</span>
              <span class="snip">{h.before}<mark>{h.match}</mark>{h.after}</span>
            </button>
          </li>
        {/each}
      </ol>
    {:else if guide}
      <nav aria-label="Contents">
        <ol class="toc">
          {#each guide.chapters as c (c.id)}
            <li>
              <button type="button" class:cur={at?.chapter.id === c.id} onclick={() => go(c.id)}>{chapterName(c)}</button>
              {#if at?.chapter.id === c.id}
                <ol>
                  {#each c.sections.filter((s) => s.level === 2) as s (s.id)}
                    <li>
                      <button type="button" class:cur={tocAt === s.id} aria-current={tocAt === s.id ? "location" : undefined} onclick={() => go(s.id)}>{s.title}</button>
                    </li>
                  {/each}
                </ol>
              {/if}
            </li>
          {/each}
        </ol>
      </nav>
    {/if}
  </aside>
  <article
    class="page"
    bind:this={page}
    onscroll={onScroll}
  >
    {#if guideState.error}
      <p class="err">The User's Guide could not be read: {guideState.error}</p>
    {:else if guide === null}
      <p>The User's Guide is not in this build.</p>
      <button type="button" onclick={() => void openGuide()}>Open the PDF</button>
    {:else if guide === undefined}
      <p>Loading…</p>
    {:else if at}
      {#key `${at.chapter.id}\u0000${marks.join("\u0000")}`}
        <!-- Links move within the guide; each link is a keyboard target itself. -->
        <div class="doc" role="presentation" onclick={(e) => void onLink(e)}>
          <!-- The guide's own HTML, built from its Markdown (guide-json.lua). -->
          {@html at.chapter.html}
        </div>
      {/key}
      <nav class="chapters" aria-label="Chapters">
        {#if prevChapter}
          {@const c = prevChapter}
          <button type="button" onclick={() => go(c.id)}>‹ Previous chapter: {chapterName(c)}</button>
        {/if}
        <span class="spacer"></span>
        {#if nextChapter}
          {@const c = nextChapter}
          <button type="button" onclick={() => go(c.id)}>Next chapter: {chapterName(c)} ›</button>
        {/if}
      </nav>
    {/if}
  </article>
</section>

{#if zoom}
  <Modal title={zoom.caption || "Picture"} snug onclose={closeZoom}>
    <div class="zoom">
      <img
        src={zoom.src}
        alt={zoom.caption}
        style:width={zoom.width ? `${zoom.width}px` : null}
        style:height={zoom.height ? `${zoom.height}px` : null}
      />
    </div>
  </Modal>
{/if}

<style>
  .guide {
    display: grid;
    grid-template-columns: minmax(14rem, 19rem) 1fr;
    column-gap: var(--col-gap);
    height: 100%;
    min-height: 0;
  }
  .side {
    border-right: 1px solid var(--line);
    background: var(--panel-bg);
    overflow: auto;
    padding: 0.5rem;
    font-size: var(--fs-register);
  }
  .find {
    margin-bottom: 0.5rem;
  }
  .side ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .toc ol {
    padding-left: 1rem;
  }
  .side button {
    display: block;
    width: 100%;
    text-align: left;
    background: none;
    border: 0;
    color: inherit;
    font: inherit;
    padding: 0.2rem 0.4rem;
    cursor: pointer;
    border-radius: 3px;
  }
  .side button:hover,
  .side button:focus-visible {
    background: var(--hover-bg);
  }
  /* The place now: bold as well as shaded, not color alone. */
  .side button.cur {
    background: var(--sel-bg);
    color: var(--sel-fg);
    font-weight: 600;
  }
  .results-head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 0.5rem;
    margin-bottom: 0.3rem;
    opacity: 0.9;
  }
  .results-head button {
    width: auto;
    text-decoration: underline;
  }
  .hits li {
    border-bottom: 1px solid var(--line-soft);
  }
  .where {
    display: block;
    font-weight: 600;
  }
  .snip {
    display: block;
    opacity: 0.85;
  }
  .page {
    overflow: auto;
    min-height: 0;
    padding: 0.5rem 2rem 3rem;
  }
  .doc {
    max-width: 46rem;
    line-height: 1.5;
  }
  .doc :global(h1) {
    font-size: var(--fs-title);
  }
  .doc :global(h2) {
    font-size: var(--fs-heading);
    margin-top: 1.6em;
    border-bottom: 1px solid var(--line-soft);
  }
  .doc :global(h3) {
    font-size: var(--fs-ui);
    margin-top: 1.3em;
  }
  .doc :global(a) {
    color: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .doc :global(.callout) {
    border: 1px solid var(--line);
    border-left-width: 4px;
    background: var(--row-alt);
    padding: 0.2rem 0.9rem;
    margin: 1rem 0;
  }
  .doc :global(.callout-title) {
    font-weight: 700;
    margin-bottom: 0.2rem;
  }
  .doc :global(figure.shot) {
    margin: 1.2rem 0;
  }
  .doc :global(figure.shot img) {
    max-width: 100%;
    max-height: 32rem;
    border: 1px solid var(--line);
  }
  .doc :global(figcaption) {
    font-size: var(--fs-small);
    opacity: 0.85;
  }
  .doc :global(figcaption p) {
    margin: 0.2rem 0;
  }
  .doc :global(table) {
    border-collapse: collapse;
    margin: 0.8rem 0;
  }
  .doc :global(th),
  .doc :global(td) {
    border-bottom: 1px solid var(--line-soft);
    padding: 0.25rem 0.6rem;
    text-align: left;
    vertical-align: top;
  }
  .doc :global(th) {
    background: var(--head-bg);
    color: var(--head-fg);
  }
  .doc :global(code),
  .doc :global(kbd) {
    font-family: ui-monospace, "DejaVu Sans Mono", monospace;
    font-size: var(--fs-register);
  }
  mark,
  .doc :global(mark) {
    background: var(--sel-bg);
    color: var(--sel-fg);
    outline: 1px solid var(--fg);
  }
  /* #90: the match stepped to now, apart from the other marks. */
  .doc :global(mark.now) {
    outline: 3px solid var(--focus-ring);
    font-weight: 700;
  }
  .zoomable .doc :global(figure.shot img) {
    cursor: zoom-in;
  }
  .steps {
    display: flex;
    align-items: center;
    gap: 0.3rem;
    margin-bottom: 0.4rem;
  }
  .steps span {
    flex: 1;
  }
  .side .steps button {
    width: auto;
    border: 1px solid var(--btn-border);
    background: var(--btn-bg);
    color: var(--btn-fg);
    padding: 0.1rem 0.5rem;
  }
  .fixed {
    margin: 0 0 0.4rem;
  }
  .chapters {
    display: flex;
    gap: 1rem;
    max-width: 46rem;
    margin-top: 2.5rem;
    padding-top: 1rem;
    border-top: 1px solid var(--line);
  }
  .chapters .spacer {
    flex: 1;
  }
  /* Sized by zoomSize(): its own size, smaller only to fit the window. */
  .zoom img {
    display: block;
  }
  .err {
    color: var(--bad);
  }
</style>
