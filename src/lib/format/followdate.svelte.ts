// A date typed in a field stays the same day when the date format
// changes (SET-030): Settings opens over views whose fields hold text.

import { untrack } from "svelte";
import { dateFormatState } from "../state/dateformat.svelte";
import { listsState } from "../state/lists.svelte";
import { reformatDate } from "./date";

/** Call while a component is set up. When the format changes, `rewrite`
 * gets the function that puts one field's text in the new format. */
export function followDateFormat(rewrite: (fix: (text: string) => string) => void): void {
  let was = dateFormatState.value;
  $effect(() => {
    const now = dateFormatState.value;
    if (now === was) return;
    const from = was;
    was = now;
    untrack(() => rewrite((text) => reformatDate(text, from, now, listsState.today)));
  });
}
