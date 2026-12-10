import { createElement } from "react";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, it, expect, vi } from "vitest";

import {
  canonicalHeader,
  validateCell,
  toCsvText,
  sanitizeCsvCell,
} from "../../src/lib/spreadsheet";
import {
  ITEM_IMPORT_COLUMNS,
  ITEM_IMPORT_DESCRIPTION,
  mapItemImportHeaders,
  SpreadsheetImportDialog,
  validateItemImportRow,
} from "../../src/components/SpreadsheetImportDialog";
import { importItemsCsv } from "../../src/domain/items/api";
import { installSpreadsheetWorkerShim } from "./spreadsheetWorkerShim";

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
  it.each([
    ["=1+1", "'=1+1"],
    ["+1+1", "'+1+1"],
    ["-2+3", "'-2+3"],
    ["@SUM(1,2)", "'@SUM(1,2)"],
    ["\tordinary", "'\tordinary"],
    ["\r=1+1", "' =1+1"],
    ["\n=1+1", "' =1+1"],
    ["  =1+1", "'  =1+1"],
    ["\u00a0\u2003=1+1", "'\u00a0\u2003=1+1"],
    ["\u0085＠SUM(1,2)", "'\u0085＠SUM(1,2)"],
    ["＝1+1", "'＝1+1"],
    ["＋0001", "'＋0001"],
    ["－1.25", "'－1.25"],
    ["+0001", "'+0001"],
    ["-1,250.50", "'-1,250.50"],
    ["Asian Paints Apex", "Asian Paints Apex"],
  ])("protects export text %j without replacing its characters", (value, expected) => {
    expect(sanitizeCsvCell(value)).toBe(expected);
  });

  it("exempts exact decimal text only in a declared numeric column", () => {
    expect(sanitizeCsvCell("-1,250.50", true)).toBe("-1,250.50");
    expect(sanitizeCsvCell("-0.00001", true)).toBe("-0.00001");
    expect(sanitizeCsvCell("+1200", true)).toBe("+1200");
    expect(sanitizeCsvCell("-1+2", true)).toBe("'-1+2");
    expect(sanitizeCsvCell("－1.25", true)).toBe("'－1.25");
  });
});

describe("variation spreadsheet preview", () => {
  it("maps the backend headers and validates milli-paise without interpreting them as rupees", () => {
    const { mapped, errors } = mapItemImportHeaders([
      "Group Name", "group_id", "Axis Values", "variation_label", "stock_unit", "sell_unit",
      "price_basis", "whole_units_only", "dim_length", "dim_width", "dim_unit", "retail_rate_milli",
      "cost_rate_milli", "stock", "stock_qty_unit", "opening_cost_rate_milli",
    ]);
    expect(errors).toEqual([]);
    expect(mapped.slice(0, 3).map((col) => col?.name)).toEqual(["name", "group_id", "axis_values"]);
    const row = ["", "42", "2:3;4:9", "18mm · 8x4 ft", "sqft", "pc", "sqft", "true", "8", "4", "ft",
      "12500000", "0", "64", "sqft", "320000000"];
    const accepted = validateItemImportRow(row, mapped);
    expect(accepted.issues).toEqual([]);
    expect(accepted.cells.every((error) => error == null)).toBe(true);
    row[11] = "₹125";
    row[10] = "";
    const rejected = validateItemImportRow(row, mapped);
    expect(rejected.cells[11]).toMatch(/integer in milli-paise/);
    expect(rejected.issues).toContain("Supply dim_length, dim_width and dim_unit together for a sheet.");
  });

  it("rejects unknown and duplicate columns and never maps vendor barcodes or SKU", () => {
    const { errors, mapped } = mapItemImportHeaders(["group_name", "Item Name", "EAN", "sku", "Price in Euros"]);
    expect(errors).toEqual([
      "Column 2: duplicate name header.",
      "Column 3: remove EAN; the shop mints SKU and barcode.",
      "Column 4: remove sku; the shop mints SKU and barcode.",
      "Column 5: unknown header Price in Euros. Use the template headers.",
    ]);
    expect(mapped.slice(2)).toEqual([undefined, undefined, undefined]);
    expect(mapItemImportHeaders(["retail_rate_milli"]).errors).toContain("Include a name or group_id column.");
  });

  it("keeps legacy rupees for per-unit rows and accepts area sold by area without sheet dimensions", () => {
    const { mapped, errors } = mapItemImportHeaders(["name", "price_basis", "sell_unit", "unit_code", "MRP", "retail_rate_milli"]);
    expect(errors).toEqual([]);
    expect(mapped[3]?.name).toBe("unit");
    expect(validateItemImportRow(["Paint", "per_unit", "can", "", "₹1,250", ""], mapped))
      .toEqual({ cells: Array(6).fill(null), issues: [] });
    expect(validateItemImportRow(["Shingles", "sqft", "sqft", "", "", "1100000"], mapped).issues).toEqual([]);
    expect(validateItemImportRow(["Ply", "sqft", "sqft", "", "10", "1100000"], mapped).issues).toEqual([
      "Use retail_rate_milli instead of retail_price for measured pricing, and never supply both.",
    ]);
  });

  it("submits the raw rates and maps a partial import error back to its original CSV line", async () => {
    installSpreadsheetWorkerShim();
    __tauriInvokeMock.mockResolvedValueOnce({
      created: 1,
      skipped: 1,
      total_rows: 2,
      errors: [{ row: 3, message: "Ambiguous brand and group name; specify group_id" }],
    });
    const onImported = vi.fn();
    const { container } = render(createElement(SpreadsheetImportDialog, {
      open: true,
      title: "Import Variations from Spreadsheet",
      description: ITEM_IMPORT_DESCRIPTION,
      columns: ITEM_IMPORT_COLUMNS,
      templateFilename: "variations-template",
      importApi: importItemsCsv,
      onClose: vi.fn(),
      onImported,
    }));
    const csv = "Group Name,group_id,retail_rate_milli,stock\nPaint,,125000000,0\n\nPly,,0,";
    const file = new File([csv], "items.csv", { type: "text/csv" });
    fireEvent.change(container.querySelector("input[type=file]")!, { target: { files: [file] } });
    fireEvent.click(await screen.findByRole("button", { name: "Import 2 variations" }));
    await waitFor(() => expect(onImported).toHaveBeenCalledOnce());
    expect(__tauriInvokeMock).toHaveBeenCalledWith("cmd_import_items_csv", expect.objectContaining({
      csv_data: "name,group_id,retail_rate_milli,stock\nPaint,,125000000,0\nPly,,0,",
    }), undefined);
    expect(screen.getByText("1 of 2 variations created")).toBeVisible();
    expect(screen.getByText("1 skipped by import")).toBeVisible();
    const rejected = screen.getByRole("row", { name: /ambiguous brand and group name/i });
    expect(within(rejected).getByRole("cell", { name: "4" })).toBeVisible();
  });
});
