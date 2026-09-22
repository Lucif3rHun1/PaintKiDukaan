// Covers the hash parser the app actually runs: the private readSalesSubRoute
// in src/App.tsx. (This test used to read a byte-identical copy in
// src/shell/router.tsx, which nothing imports — so every fix to the live
// parser shipped untested.)

import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";

const app = readFileSync("src/App.tsx", "utf8");
const fnStart = app.indexOf("function readSalesSubRoute");
if (fnStart < 0) throw new Error("readSalesSubRoute not found in App.tsx");
const fnEnd = app.indexOf("\n}\n", fnStart) + 2;
const fnSrc = app.slice(fnStart, fnEnd);

// Strip TS type annotations on parameters and return type so the function is
// valid JS in a sandboxed Function constructor. Specifically, drop the
// return-type annotation right after the `()`.
const jsSrc = fnSrc.replace(
  /function readSalesSubRoute\(\)\s*:\s*[^{]+\{/,
  "function readSalesSubRoute() {",
);

const cases = [
  { url: "#/sales",                     expect: "list" },
  { url: "#/sales/",                    expect: "list" },
  { url: "#/sales/new",                 expect: "new" },
  { url: "#/sales/new?restore=1",       expect: "new" },
  { url: "#/sales/return",              expect: "return-list" },
  { url: "#/sales/return?preLink=42",   expect: "return-list" },
  { url: "#/sales/return/new",          expect: "return" },
  { url: "#/sales/return/7",            expect: "return-detail" },
  { url: "#/sales/42",                  expect: "sale-detail" },
  { url: "#/sales/edit/42",             expect: "edit" },
  // Ids are numeric. A deep link that is not must not silently render the
  // list while the address bar still shows the broken URL.
  { url: "#/sales/return/RET-001-2025-06-24-001", expect: "not-found" },
  { url: "#/sales/edit/abc",            expect: "not-found" },
  { url: "#/sales/edit/-1",             expect: "not-found" },
  { url: "#/sales/edit/1e9",            expect: "not-found" },
  { url: "#/salesXYZ",                  expect: "not-found" },
];

describe("readSalesSubRoute", () => {
  for (const c of cases) {
    it(`returns "${c.expect}" for ${c.url}`, () => {
      // eslint-disable-next-line no-new-func
      const fn = new Function(
        "window",
        "hashValue",
        `${jsSrc}; Object.defineProperty(window.location, "hash", { configurable: true, get: () => hashValue }); return readSalesSubRoute();`,
      );
      const result = fn({ location: {} }, c.url);
      expect(result).toBe(c.expect);
    });
  }
});
