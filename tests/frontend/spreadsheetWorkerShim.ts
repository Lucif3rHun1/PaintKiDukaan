import { onTestFinished, vi } from "vitest";
import { parseSpreadsheetFile, type SpreadsheetWorkerResult } from "../../src/lib/spreadsheetParser";

export function installSpreadsheetWorkerShim() {
  vi.stubGlobal("Worker", class {
    onmessage?: (event: { data: SpreadsheetWorkerResult }) => void;
    private stopped = false;
    terminate() { this.stopped = true; }
    postMessage(file: File) {
      void parseSpreadsheetFile(file).then(
        (parsed) => { if (!this.stopped) this.onmessage?.({ data: { parsed } }); },
        (error: Error) => { if (!this.stopped) this.onmessage?.({ data: { error: error.message } }); },
      );
    }
  });
  onTestFinished(() => vi.unstubAllGlobals());
}
