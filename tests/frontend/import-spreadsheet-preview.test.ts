import { describe, it, expect } from "vitest";

import {
  canonicalHeader,
  validateCell,
  toCsvText,
  sanitizeCsvCell,
} from "../../src/lib/spreadsheet";

describe("canonicalHeader", () => {
  it("maps an annotated column def and a bare file header to the same token", () => {
    // Column defs carry the alias annotation; the uploaded file carries the
    // bare header. Keying on the raw strings made every cell check inert.
    expect(canonicalHeader("name (or Product, Item Name, Description)")).toBe("name");
    expect(canonicalHeader("name")).toBe("name");
    expect(canonicalHeader("Name")).toBe("name");
    // The downloaded template appends "*" to required columns.
    expect(canonicalHeader("name (or Product)*")).toBe("name");
    expect(canonicalHeader("Current Stock")).toBe("current_stock");
  });
});

describe("validateCell", () => {
  const numberCol = { type: "number" as const };
  const dateCol = { type: "date" as const };

  it("flags a blank required cell and a non-numeric price", () => {
    expect(validateCell("", { required: true })).toBe("Required");
    expect(validateCell("twelve hundred", numberCol)).toBe("Must be a number");
  });

  it("accepts the rupee formatting the importer accepts", () => {
    expect(validateCell("1200", numberCol)).toBeNull();
    expect(validateCell("₹1,250", numberCol)).toBeNull();
    expect(validateCell("Rs. 500/-", numberCol)).toBeNull();
    expect(validateCell("₹", numberCol)).toBe("Must be a number");
  });

  it("accepts the date formats the importer accepts and rejects the rest", () => {
    expect(validateCell("2025-01-15", dateCol)).toBeNull();
    expect(validateCell("15-01-2025", dateCol)).toBeNull();
    expect(validateCell("15/01/2025", dateCol)).toBeNull();
    expect(validateCell("45678", dateCol)).not.toBeNull();
    expect(validateCell("Jan 15 2025", dateCol)).not.toBeNull();
  });
});

describe("toCsvText", () => {
  it("keeps one record per line when a cell contains a line break", () => {
    // The Rust importer is line-oriented; a quoted multi-line field would be
    // torn in two and the tail imported as a phantom item.
    const csv = toCsvText(["name", "label"], [["Asian Apcolite", "Ultra White\n20L"]]);
    const lines = csv.split("\n");
    expect(lines).toHaveLength(2);
    expect(lines[1]).toBe("Asian Apcolite,Ultra White 20L");
  });
});

describe("sanitizeCsvCell", () => {
  it("neutralizes a formula-leading cell but leaves plain numbers numeric", () => {
    expect(sanitizeCsvCell("=cmd|'/c calc.exe'!A1")).toBe("'=cmd|'/c calc.exe'!A1");
    expect(sanitizeCsvCell("@SUM(A1:A2)")).toBe("'@SUM(A1:A2)");
    expect(sanitizeCsvCell("-2+3+cmd|'/c calc'!A0")).toBe("'-2+3+cmd|'/c calc'!A0");
    expect(sanitizeCsvCell("-1,250.50")).toBe("-1,250.50");
    expect(sanitizeCsvCell("+1200")).toBe("+1200");
    expect(sanitizeCsvCell("Asian Paints Apex")).toBe("Asian Paints Apex");
  });
});
