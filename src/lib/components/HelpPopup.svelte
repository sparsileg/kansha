<script lang="ts">
  // The help popup (UI-048, #86): F1 shows the guide section for where
  // you are, over whatever is open, a dialog too. Closing it leaves all
  // as it was. Links move within it; Open in the User's Guide goes to
  // the Guide view there (not over a dialog).
  import Modal from "./Modal.svelte";
  import { findSection } from "../guide/search";
  import { sectionHtml } from "../guide/section";
  import { guideState } from "../state/guide.svelte";
  import { helpPopup } from "../state/helpPopup.svelte";
  import { viewState } from "../state/view.svelte";

  const guide = $derived(guideState.guide);
  const id = $derived(helpPopup.section ?? "");
  const at = $derived(guide ? findSection(guide, id) : null);
  const html = $derived(at ? sectionHtml(at.chapter.html, id) : null);
  const title = $derived(at ? at.section.title : "User's Guide");

  let body: HTMLElement | undefined = $state();

  $effect(() => {
    void guideState.load();
  });

  // Each section shown starts at its top.
  $effect(() => {
    void html;
    body?.parentElement?.scrollTo?.({ top: 0 });
  });

  // Escape closes it wherever the focus is: the popup sits over
  // everything, so it goes first, before a dialog under it.
  $effect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      helpPopup.close();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  function openInGuide() {
    const section = id;
    helpPopup.close();
    viewState.navigate("guide", { section });
  }

  async function onClick(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest("a");
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute("href") ?? "";
    if (href.startsWith("#")) {
      helpPopup.go(href.slice(1));
    } else if (/^https?:/.test(href)) {
      try {
        const { openUrl } = await import("@tauri-apps/plugin-opener");
        await openUrl(href);
      } catch {
        // No browser: the link stays where it is.
      }
    }
  }
</script>

<Modal {title} wide top onclose={() => helpPopup.close()} {bar}>
  <div class="body" bind:this={body}>
    {#if guideState.error}
      <p class="err">The User's Guide could not be read: {guideState.error}</p>
    {:else if guide === null}
      <p>The User's Guide is not in this build.</p>
    {:else if guide === undefined}
      <p>Loading…</p>
    {:else if html === null}
      <p>This part of the guide was not found.</p>
    {:else}
      <!-- Links move within the popup; each link is a keyboard target itself. -->
      <div class="guide-doc" role="presentation" onclick={(e) => void onClick(e)}>
        <!-- The guide's own HTML, built from its Markdown (guide-json.lua). -->
        {@html html}
      </div>
    {/if}
  </div>
</Modal>

{#snippet bar()}
  <div class="tools">
    {#if helpPopup.trail.length > 1}
      <button type="button" onclick={() => helpPopup.back()}>‹ Back</button>
    {/if}
    <span class="spacer"></span>
    {#if !helpPopup.overDialog}
      <button type="button" onclick={openInGuide}>Open in the User's Guide</button>
    {/if}
  </div>
{/snippet}

<style>
  .tools {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    margin-bottom: 0.25rem;
  }
  .spacer {
    flex: 1;
  }
  .body {
    line-height: 1.5;
  }
  /* The section's own title is the dialog's; its heading would repeat it. */
  .body :global(.guide-doc > h1:first-child),
  .body :global(.guide-doc > h2:first-child),
  .body :global(.guide-doc > h3:first-child) {
    display: none;
  }
</style>
