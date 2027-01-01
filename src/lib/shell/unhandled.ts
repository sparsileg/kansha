// The last resort for an error no screen shows (#141): work started with
// `void something()` whose result nobody waits for. Its message goes to the
// status bar; an error a screen handles itself never gets here.
import { ApiError } from "../api";
import { statusState } from "../state/status.svelte";

/** What the status bar says for `reason`. A command's own message is
 * written for the user; anything else is a fault in the program. */
export function unhandledMessage(reason: unknown): string {
  return reason instanceof ApiError ? reason.message : "Something went wrong. If it happens again, restart Kansha.";
}

/** Listen on `target` (the window); returns how to stop. */
export function showUnhandled(target: EventTarget): () => void {
  const listener = (e: Event) => {
    const reason: unknown = (e as PromiseRejectionEvent).reason;
    console.error("not handled:", reason);
    statusState.show(unhandledMessage(reason), "alert");
  };
  target.addEventListener("unhandledrejection", listener);
  return () => target.removeEventListener("unhandledrejection", listener);
}
