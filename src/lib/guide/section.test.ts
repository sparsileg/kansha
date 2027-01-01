import { describe, expect, it } from "vitest";
import { sectionHtml } from "./section";

const html =
  '<h1 id="register">The register</h1><p>Intro.</p>' +
  '<h2 id="register/splits">Splits</h2><p>One.</p><h3 id="register/splits/more">More</h3><p>Two.</p>' +
  '<h2 id="register/transfers">Transfers</h2><p>Three.</p>';

describe("one section of a chapter (#86)", () => {
  it("takes the section with its subsections, up to the next of its level", () => {
    expect(sectionHtml(html, "register/splits")).toBe(
      '<h2 id="register/splits">Splits</h2><p>One.</p><h3 id="register/splits/more">More</h3><p>Two.</p>',
    );
    expect(sectionHtml(html, "register/transfers")).toBe('<h2 id="register/transfers">Transfers</h2><p>Three.</p>');
  });

  it("a chapter's id gives the whole chapter; an unknown id, null", () => {
    expect(sectionHtml(html, "register")).toBe(html);
    expect(sectionHtml(html, "register/nowhere")).toBeNull();
  });
});
