// Keyboard focus around dialogs and menus (NFR-080): where it starts,
// how Tab stays inside, and where it goes back to when one closes.

const FIELDS = "input, select, textarea";
const CONTROLS = `${FIELDS}, button, a[href], summary, [tabindex]`;

/** Whether an element can take the focus now. */
function usable(el: HTMLElement): boolean {
  if (!el.isConnected || el.matches(":disabled") || el.closest("[hidden]")) return false;
  if (el instanceof HTMLInputElement && el.type === "hidden") return false;
  // Not in jsdom, which lays nothing out.
  return typeof el.checkVisibility !== "function" || el.checkVisibility();
}

/** The controls Tab stops at inside `root`, in order. */
export function tabStops(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(CONTROLS)].filter((el) => el.tabIndex >= 0 && usable(el));
}

/** Where a dialog's focus starts: what is marked `data-autofocus`, else
 * the first field, else the first button, in its content. `null` when
 * the content has none (yet). */
export function firstFocus(root: HTMLElement): HTMLElement | null {
  const marked = [...root.querySelectorAll<HTMLElement>("[data-autofocus]")].find(usable);
  if (marked) return marked;
  const stops = tabStops(root);
  return stops.find((el) => el.matches(FIELDS) && !el.matches("[readonly]")) ?? stops[0] ?? null;
}

/** Tab in `root` goes round: from the last control to the first, and
 * back with Shift+Tab. */
export function keepTabInside(e: KeyboardEvent, root: HTMLElement): void {
  if (e.key !== "Tab" || e.defaultPrevented) return;
  const stops = tabStops(root);
  const at = document.activeElement;
  if (stops.length === 0) {
    e.preventDefault();
    return;
  }
  const [first, last] = [stops[0], stops[stops.length - 1]];
  const outside = !(at instanceof HTMLElement) || !stops.includes(at);
  if (e.shiftKey && (at === first || at === root)) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && (at === last || (outside && at !== root && !root.contains(at)))) {
    e.preventDefault();
    first.focus();
  }
}

/** For each open dialog or menu, where the focus was before it. */
const origins = new WeakMap<HTMLElement, HTMLElement[]>();
const open: HTMLElement[] = [];

/** Places to give the focus back to, nearest first: the control that has
 * it, what holds that and can take it (a dialog, the register), and what
 * the dialog around it came from. The first may be gone by then. */
function places(from: Element | null): HTMLElement[] {
  const out: HTMLElement[] = [];
  for (let el = from; el instanceof HTMLElement && el !== document.body; el = el.parentElement) {
    if (el.tabIndex >= 0 || el.hasAttribute("tabindex")) out.push(el);
    out.push(...(origins.get(el) ?? []));
  }
  // Nothing had it (a button disabled while it works): the dialog beneath.
  const beneath = open.at(-1);
  if (beneath && !out.includes(beneath)) out.push(beneath, ...(origins.get(beneath) ?? []));
  return out;
}

/** Whether `root` is the dialog or menu opened last. */
export function isTopmost(root: HTMLElement): boolean {
  return open.at(-1) === root;
}

/** A dialog or menu opened: remember where the focus was (`from`, when
 * its content may have taken the focus already). Call the result when it closes to give the focus back, unless something else
 * took it meanwhile. */
export function holdFocus(root: HTMLElement, from: Element | null = document.activeElement): () => void {
  const back = places(from);
  origins.set(root, back);
  open.push(root);
  return () => {
    open.splice(open.indexOf(root), 1);
    const at = document.activeElement;
    if (at !== null && at !== document.body && !root.contains(at)) return;
    for (const el of back) {
      if (!usable(el) || root.contains(el)) continue;
      el.focus({ preventScroll: true });
      if (document.activeElement === el) return;
    }
  };
}
