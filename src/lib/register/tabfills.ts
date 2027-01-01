// Tab fills in the only name left, for a box with the browser's own list
// of names (#178). `NameCombo`, `PayeeBox`, and the register's Payee have
// their own lists and use the same rule, `onlyName`.

import type { Action } from "svelte/action";
import { containing, onlyName } from "./match";

/** True for an input event that removed text. */
export const isDeleting = (e: Event): boolean => (e as InputEvent).inputType?.startsWith("delete") ?? false;

/**
 * Tab takes the only one of `names` that contains the text typed.
 * Nothing is taken when the last change was a deletion, or when the text
 * was not typed here: a stored name stays when Tab passes over it.
 */
export const tabFills: Action<HTMLInputElement, { names: () => string[]; take: (name: string) => void }> = (
  node,
  param,
) => {
  let p = param;
  let typed: string | null = null;
  const onInput = (e: Event) => (typed = isDeleting(e) ? null : node.value);
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "Tab" || e.shiftKey || node.value !== typed) return;
    const name = onlyName(containing(p.names(), typed), typed);
    if (name !== null && name !== typed) p.take(name);
  };
  node.addEventListener("input", onInput);
  node.addEventListener("keydown", onKey);
  return {
    update: (next) => (p = next),
    destroy() {
      node.removeEventListener("input", onInput);
      node.removeEventListener("keydown", onKey);
    },
  };
};
