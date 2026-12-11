// One section of a guide chapter, for the help popup (#86): its heading
// and what follows, up to the next heading of the same or a higher
// level. A chapter's own id gives the whole chapter.

/** The HTML of section `id` in `chapterHtml`; null when it is not
 * there. */
export function sectionHtml(chapterHtml: string, id: string): string | null {
  const t = document.createElement("template");
  t.innerHTML = chapterHtml;
  const nodes = [...t.content.childNodes];
  const start = nodes.findIndex((n) => n instanceof HTMLElement && n.id === id);
  if (start === -1) return null;
  const level = headingLevel(nodes[start]);
  if (level === null) return null;
  const out: Node[] = [nodes[start]];
  for (const n of nodes.slice(start + 1)) {
    const l = headingLevel(n);
    if (l !== null && l <= level) break;
    out.push(n);
  }
  const box = document.createElement("div");
  box.append(...out);
  return box.innerHTML;
}

function headingLevel(n: Node): number | null {
  const m = n instanceof HTMLElement ? /^H([1-6])$/.exec(n.tagName) : null;
  return m ? Number(m[1]) : null;
}
