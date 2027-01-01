// What a scrolling box hides, so it can say so: how many rows lie wholly
// or partly past its bottom edge and above its top edge.

export interface Hidden {
  above: number;
  below: number;
}

/** Rows given by their top and bottom, relative to the box's content;
 * the view is the box's scrollTop and clientHeight. A row cut by an edge
 * counts as hidden on that side. A pixel's slack keeps rounding from
 * hiding a row that fits. */
export function hiddenRows(rows: { top: number; bottom: number }[], scrollTop: number, height: number): Hidden {
  let above = 0;
  let below = 0;
  for (const r of rows) {
    if (r.top < scrollTop - 1) above += 1;
    else if (r.bottom > scrollTop + height + 1) below += 1;
  }
  return { above, below };
}

/** The mask that fades rows out over the last `fade` pixels before an
 * edge that hides more: at the bottom, and at the top just under a
 * header `head` pixels tall that stays put. The scrollbar strip
 * (`bar` pixels at the right) is never faded. Empty when nothing is
 * hidden. */
export function fadeMask(hidden: Hidden, head: number, bar: number, fade = 96): Record<string, string> {
  if (hidden.above === 0 && hidden.below === 0) return {};
  const stops = ["#000 0"];
  if (hidden.above > 0) stops.push(`#000 ${head}px`, `transparent ${head}px`, `#000 ${head + fade}px`);
  if (hidden.below > 0) stops.push(`#000 calc(100% - ${fade}px)`, "transparent 100%");
  else stops.push("#000 100%");
  const image = `linear-gradient(to bottom, ${stops.join(", ")}), linear-gradient(#000, #000)`;
  return {
    "mask-image": image,
    "mask-size": `calc(100% - ${bar}px) 100%, ${bar}px 100%`,
    "mask-position": "left top, right top",
    "mask-repeat": "no-repeat",
  };
}
