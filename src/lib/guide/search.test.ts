import { describe, expect, it } from "vitest";
import { alternatives, correctedQuery, editDistance, findSection, markText, nearestMark, queryTerms, searchGuide, wordAt } from "./search";
import type { Guide } from "../types/bindings";

const guide: Guide = {
  version: "1",
  chapters: [
    {
      id: "register", title: "The register", label: "1", appendix: false, html: "",
      sections: [
        { id: "register", title: "The register", level: 1, text: "Enter transactions here. Splits are covered below." },
        { id: "register/splits", title: "Splits", level: 2, text: "A split divides one transaction among categories." },
        { id: "register/memorized", title: "Memorized payees", level: 2, text: "Typing a payee fills the rest from its last transaction." },
      ],
    },
    {
      id: "reports", title: "Reports", label: "2", appendix: false, html: "",
      sections: [{ id: "reports", title: "Reports", level: 1, text: "Reports total transactions by category; transaction transaction." }],
    },
  ],
  terms: [{ name: "Memorized payees", words: ["payee fills"] }],
  see: [{ from: "QuickFill", to: "Memorized payees" }],
};

describe("guide search (#85)", () => {
  it("needs every word, any case; headings first, then how often", () => {
    const ids = searchGuide(guide, "TRANSACTION").map((h) => h.section.id);
    expect(ids).toEqual(["reports", "register", "register/splits", "register/memorized"]);
    expect(searchGuide(guide, "split categories").map((h) => h.section.id)).toEqual(["register/splits"]);
    expect(searchGuide(guide, "splits")[0].section.id).toBe("register/splits");
  });

  it("a Quicken word finds the term it points to", () => {
    expect(alternatives(guide, "quickfill")).toEqual([["quickfill"], ["memorized payees"], ["payee fills"]]);
    const hits = searchGuide(guide, "QuickFill");
    expect(hits.map((h) => h.section.id)).toEqual(["register/memorized"]);
    expect(hits[0].match).toBe("payee fills");
  });

  it("gives a snippet with the match apart; nothing for no match", () => {
    const [h] = searchGuide(guide, "divides");
    expect([h.before, h.match, h.after]).toEqual(["A split ", "divides", " one transaction among categories."]);
    expect(searchGuide(guide, "zebra")).toEqual([]);
    expect(searchGuide(guide, "  ")).toEqual([]);
  });

  it("finds a section's chapter", () => {
    expect(findSection(guide, "register/splits")?.chapter.id).toBe("register");
    expect(findSection(guide, "nope")).toBeNull();
  });

  it("marks the words in the page", () => {
    const div = document.createElement("div");
    div.innerHTML = "<p>A <b>Split</b> and a split.</p>";
    const marks = markText(div, ["split"]);
    expect(marks.length).toBe(2);
    expect(div.innerHTML).toBe(
      '<p>A <b><mark data-term="split" data-at="2">Split</mark></b> and a <mark data-term="split" data-at="14">split</mark>.</p>',
    );
  });
});

describe("phrases and nearness (#85)", () => {
  const g: Guide = {
    ...guide,
    chapters: [
      {
        id: "inv", title: "Investments", label: "3", appendix: false, html: "",
        sections: [
          { id: "inv/far", title: "Far", level: 2, text: "A Roth account is here. " + "filler words go on. ".repeat(30) + "An IRA is there." },
          { id: "inv/near", title: "Near", level: 2, text: "Open a Roth IRA from the account list." },
          { id: "inv/apart", title: "Apart", level: 2, text: "IRA rules differ for Roth money." },
        ],
      },
    ],
    terms: [],
    see: [],
  };

  it("reads quoted phrases whole", () => {
    expect(queryTerms('roth "Traditional  IRA" x')).toEqual(["roth", "traditional ira", "x"]);
    expect(queryTerms('"roth ira')).toEqual(["roth ira"]);
  });

  it("a phrase finds only the words side by side", () => {
    expect(searchGuide(g, '"roth ira"').map((h) => h.section.id)).toEqual(["inv/near"]);
  });

  it("ranks the sections where the words sit close first, and shows them together", () => {
    const hits = searchGuide(g, "roth ira");
    expect(hits.map((h) => h.section.id)).toEqual(["inv/near", "inv/apart", "inv/far"]);
    expect(hits[0].match).toBe("Roth IRA");
    expect(hits[1].match).toBe("IRA rules differ for Roth");
  });

  it("takes the reader to where the words sit closest on the page", () => {
    const div = document.createElement("div");
    div.innerHTML = "<p>Roth here.</p><p>Much later, an IRA.</p><p>Then a <b>Roth</b> IRA.</p>";
    const marks = markText(div, ["roth", "ira"]);
    expect(marks.length).toBe(4);
    expect(nearestMark(marks, ["roth", "ira"])).toBe(marks[2]);
    expect(nearestMark(marks, ["roth"])).toBe(marks[0]);
  });
});

describe("typos (#92)", () => {
  it("reads a word the guide lacks as the nearest guide word, and says so", () => {
    expect(searchGuide(guide, "divdes").map((h) => h.section.id)).toEqual(["register/splits"]);
    expect(correctedQuery(guide, "divdes")).toBe("divides");
    expect(correctedQuery(guide, "trnasactions categry")).toBe("transactions category");
  });

  it("never replaces a word the guide holds, an index word, a short word, or a quoted phrase", () => {
    expect(correctedQuery(guide, "split")).toBeNull();
    expect(correctedQuery(guide, "quickfill")).toBeNull();
    expect(correctedQuery(guide, "splt")).toBe("split");
    expect(correctedQuery(guide, "sp")).toBeNull();
    expect(searchGuide(guide, '"divdes"')).toEqual([]);
    expect(correctedQuery(guide, '"divdes"')).toBeNull();
  });

  it("reads a 3-letter word too, when no guide word starts with it", () => {
    expect(correctedQuery(guide, "tst")).toBeNull();
    expect(correctedQuery(guide, "rst")).toBe("rest");
    expect(searchGuide(guide, "rst").map((h) => h.section.id)).toEqual(["register/memorized"]);
  });

  it("counts edits, stopping past the limit", () => {
    expect(editDistance("recocile", "reconcile", 2)).toBe(1);
    expect(editDistance("kitten", "sitting", 1)).toBe(2);
  });
});

describe("word starts (#92)", () => {
  it("finds a term only where a word starts", () => {
    expect(wordAt("it is worth it", "rth")).toBe(-1);
    expect(wordAt("splits are here", "split")).toBe(0);
    expect(wordAt("see the split", "split")).toBe(8);
    expect(wordAt("a worth, then a roth", "roth")).toBe(16);
    expect(wordAt("tag #home here", "#home")).toBe(4);
  });

  it("searches, snippets and marks by word starts", () => {
    // Not inside "split": read as a typo for it instead.
    expect(correctedQuery(guide, "plit")).toBe("split");
    expect(searchGuide(guide, "categ").map((h) => h.section.id)).toContain("register/splits");
    const div = document.createElement("div");
    div.innerHTML = "<p>A worth and a roth.</p>";
    expect(markText(div, ["rth", "roth"]).map((m) => m.textContent)).toEqual(["roth"]);
  });
});
