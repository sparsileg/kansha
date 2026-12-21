// A dropped file as the import commands take it: its name and bytes.
// Bytes, not text, so a QIF file in Windows-1252 is decoded in Rust.
import type { DroppedFile } from "../../types/bindings";

export async function dropped(file: File): Promise<DroppedFile> {
  return { name: file.name, bytes: Array.from(new Uint8Array(await file.arrayBuffer())) };
}

/**
 * Local paths of a drop that carries no files, only links: Linux file
 * managers may hand WebKitGTK a `text/uri-list` of `file://` URIs.
 */
export function droppedPaths(data: DataTransfer | null): string[] {
  const list = data?.getData("text/uri-list") ?? "";
  return list
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l.startsWith("file://"))
    .map((l) => {
      const path = decodeURIComponent(new URL(l).pathname);
      // file:///C:/Users/… on Windows.
      return /^\/[A-Za-z]:\//.test(path) ? path.slice(1) : path;
    });
}
