// Every web address in the app's code is known, and the guide's "Your
// Data Stays With You" names it (SECU-070, #138). A new one fails here:
// add it to the guide section and to KNOWN.

import { describe, expect, it } from "vitest";

/** Host, and the name the guide section gives it. */
const KNOWN: Record<string, string> = {
  "query1.finance.yahoo.com": "Yahoo Finance",
  "api.frankfurter.dev": "Frankfurter",
  "api.github.com": "GitHub",
  "github.com": "GitHub",
  "astryx.tools": "astryx.tools",
  "www.irs.gov": "IRS",
};

const FILES: Record<string, string> = {
  ...import.meta.glob<string>("/src/**/*.{ts,svelte,css}", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob<string>("/index.html", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob<string>("/src-tauri/src/**/*.rs", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob<string>("/crates/*/src/**/*.rs", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob<string>("/guide/chapters/*.md", { query: "?raw", import: "default", eager: true }),
};

/** Web addresses' hosts; not this computer's own, nor XML namespaces. */
function hosts(): Set<string> {
  const found = new Set<string>();
  for (const [path, text] of Object.entries(FILES)) {
    if (/\.test\.ts$/.test(path)) continue;
    for (const [, host] of text.matchAll(/(?:https?|wss?):\/\/([a-z0-9.-]+\.[a-z]{2,})/gi)) {
      if (host !== "www.w3.org") found.add(host.toLowerCase());
    }
  }
  return found;
}

describe("the internet (SECU-070)", () => {
  it("the code has no web address that is not known", () => {
    expect([...hosts()].sort()).toEqual(Object.keys(KNOWN).sort());
  });

  it("the guide section names each one", () => {
    const intro = FILES["/guide/chapters/introduction.md"];
    const section = intro.split("## Your Data Stays With You")[1].split("\n## ")[0];
    for (const name of Object.values(KNOWN)) expect(section).toContain(name);
  });
});
