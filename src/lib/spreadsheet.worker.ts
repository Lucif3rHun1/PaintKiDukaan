import { parseSpreadsheetFile, type SpreadsheetWorkerResult } from "./spreadsheetParser";

self.addEventListener("message", async ({ data }: MessageEvent<File>) => {
  let result: SpreadsheetWorkerResult;
  try {
    result = { parsed: await parseSpreadsheetFile(data) };
  } catch (error) {
    result = { error: error instanceof Error ? error.message : "Spreadsheet could not be read." };
  }
  self.postMessage(result);
}, { once: true });
