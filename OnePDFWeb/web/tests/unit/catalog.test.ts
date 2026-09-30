/**
 * The catalog the side panel and the command bar are both built from.
 *
 * What matters is reach: every tool and every whole-file page has a chip on
 * the tools list and a row in the command bar, and a name that nothing else on
 * that list shares: two chips called the same thing are one control too many
 * for a person and indistinguishable for a screen reader.
 */

import { describe, expect, it } from "vitest";

import { catalog, familyTools, pageFor, panelNames, score, searchCatalog, sections, toolLabel } from "../../src/app/catalog";
import { groups, tools } from "../../src/app/tools";

describe("the catalog", () => {
  it("reaches every tool and every panel", () => {
    for (const spec of tools) {
      expect(catalog.some((entry) => entry.target.kind === "tool" && entry.target.tool === spec.tool), spec.tool).toBe(true);
    }
    for (const name of panelNames) {
      expect(catalog.some((entry) => entry.target.kind === "panel" && entry.target.name === name), name).toBe(true);
    }
    expect(catalog).toHaveLength(tools.length + panelNames.length);
  });

  it("names every entry differently", () => {
    const labels = catalog.map((entry) => entry.label);
    expect(labels.filter((label, index) => labels.indexOf(label) !== index)).toEqual([]);
    // "All tools" is the way back on every page; no chip may answer to it.
    expect(labels).not.toContain("All tools");
  });

  it("files every entry under a heading the list shows, in the list's order", () => {
    for (const entry of catalog) expect(sections, entry.label).toContain(entry.section);
    const order = catalog.map((entry) => sections.indexOf(entry.section));
    expect(order).toEqual([...order].sort((a, b) => a - b));
  });

  it("opens a tool on its family's page, and every family's page offers its tools", () => {
    for (const spec of tools) {
      expect(pageFor({ kind: "tool", tool: spec.tool })).toEqual({ kind: "family", group: spec.group });
      expect(familyTools(spec.group)).toContain(spec.tool);
    }
    for (const entry of groups) expect(familyTools(entry.group).length).toBeGreaterThan(0);
    expect(pageFor({ kind: "panel", name: "compress" })).toEqual({ kind: "panel", name: "compress" });
  });

  it("calls the paragraph editor what it does", () => {
    expect(toolLabel("select")).toBe("Edit text");
  });
});

describe("finding a tool by name", () => {
  const first = (query: string) => searchCatalog(query)[0]?.label;

  it("puts the tool named first", () => {
    expect(first("compress")).toBe("Compress");
    expect(first("merge")).toBe("Merge");
    expect(first("sign")).toBe("Sign");
    expect(first("Highlight")).toBe("Highlight");
  });

  it("finds a tool by the other words people use for it", () => {
    expect(first("shrink")).toBe("Compress");
    expect(first("combine")).toBe("Merge");
    expect(first("recognise")).toBe("OCR");
    expect(first("password")).toBe("Password");
    expect(searchCatalog("pen").map((entry) => entry.label)).toContain("Freehand");
  });

  it("needs every word of a longer query somewhere", () => {
    expect(first("export png")).toBe("Convert");
    expect(searchCatalog("to zebra")).toEqual([]);
  });

  it("finds Convert by every format it makes", () => {
    // The engine writes each of these from an open PDF (`exportPdfDocument`,
    // `pdfPagesToJpeg`, `pdfPagesToImages`), and Convert offers them all.
    for (const query of ["word", "docx", "excel", "xlsx", "powerpoint", "pptx", "jpg", "png", "txt", "markdown", "to text"]) {
      expect(searchCatalog(query).map((entry) => entry.label), query).toContain("Convert");
    }
  });

  it("lists everything for an empty query and nothing for nonsense", () => {
    expect(searchCatalog("")).toHaveLength(catalog.length);
    expect(searchCatalog("qqqqzz")).toEqual([]);
    expect(score("  ", "Anything", [])).toBe(1);
  });
});
