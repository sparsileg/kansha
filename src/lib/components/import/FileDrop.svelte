<script lang="ts">
  // The drop area of the import windows (UI-015): drop files on it, or
  // choose them in the system picker, which opens on Downloads. The
  // chosen files go to Rust as paths. In the app a drop is caught by
  // Tauri itself (dragDropEnabled), which hands over paths and where the
  // pointer was; the webview's own drop events bring no files on Linux.
  // Those events are still handled, for a browser and the tests. Every
  // drop says what it got, so a drop is never silent.
  import { onMount } from "svelte";
  import { droppedPaths } from "./dropped";

  let {
    label,
    button = "Choose file…",
    name = null,
    multiple = false,
    disabled = false,
    onchoose,
    ondropfiles,
    ondroppaths,
  }: {
    /** "Drop a QIF file here": the region's name and its prompt. */
    label: string;
    button?: string;
    /** The file taken, shown in place of the prompt. */
    name?: string | null;
    multiple?: boolean;
    disabled?: boolean;
    onchoose: () => void;
    ondropfiles: (files: File[]) => void;
    /** Files dropped as paths: every drop in the app. */
    ondroppaths: (paths: string[]) => void;
  } = $props();

  let area: HTMLDivElement | undefined = $state();

  // Tauri gives the pointer in physical pixels of the webview.
  function inside(p: { x: number; y: number }): boolean {
    if (!area) return false;
    const r = area.getBoundingClientRect();
    const x = p.x / window.devicePixelRatio;
    const y = p.y / window.devicePixelRatio;
    return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
  }

  function take(paths: string[]) {
    if (paths.length === 0) {
      said = "That drop brought no file Kansha can read. Use Choose file… instead.";
      bad = true;
      return;
    }
    const taken = multiple ? paths : paths.slice(0, 1);
    said = `Dropped: ${taken.map(base).join(", ")}`;
    bad = false;
    ondroppaths(taken);
  }

  onMount(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    let stop: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/webview").then(({ getCurrentWebview }) =>
      getCurrentWebview()
        .onDragDropEvent(({ payload: p }) => {
          if (p.type === "leave") {
            over = false;
          } else if (p.type === "drop") {
            over = false;
            if (!disabled && inside(p.position)) take(p.paths);
          } else {
            over = !disabled && inside(p.position);
          }
        })
        .then((un) => {
          if (gone) un();
          else stop = un;
        }),
    );
    return () => {
      gone = true;
      stop?.();
    };
  });

  let over = $state(false);
  let said = $state<string | null>(null);
  let bad = $state(false);

  const base = (p: string) => p.split(/[\\/]/).pop() ?? p;

  function drop(e: DragEvent) {
    e.preventDefault();
    over = false;
    if (disabled) return;
    const files = Array.from(e.dataTransfer?.files ?? []);
    if (files.length > 0) {
      const taken = multiple ? files : files.slice(0, 1);
      said = `Dropped: ${taken.map((f) => f.name).join(", ")}`;
      bad = false;
      ondropfiles(taken);
      return;
    }
    take(droppedPaths(e.dataTransfer));
  }

  function dragover(e: DragEvent) {
    e.preventDefault();
    over = !disabled;
  }
</script>

<div
  bind:this={area}
  class="drop"
  class:over
  role="region"
  aria-label={label}
  ondragover={dragover}
  ondragleave={() => (over = false)}
  ondrop={drop}
>
  {#if name}<span class="file">{name}</span>{:else}<span>{label}, or</span>{/if}
  <button type="button" {disabled} onclick={onchoose}>{button}</button>
  {#if said && !name}<span class="said" class:bad role="status">{said}</span>{/if}
</div>

<style>
  .drop {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    padding: 1rem;
    border: 2px dashed var(--line);
    border-radius: 4px;
  }
  .drop.over {
    border-color: var(--focus-ring);
    border-style: solid;
  }
  .file {
    font-weight: bold;
  }
  .said {
    flex-basis: 100%;
    font-size: var(--fs-small);
  }
  .said.bad {
    color: var(--bad);
  }
</style>
