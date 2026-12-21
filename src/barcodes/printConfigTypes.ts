import type { TsplConfig } from "../pos/tsplConfig";

export type PrinterType = "thermal" | "laser-a4";

export interface SectionPrintConfig {
  printer: PrinterType;
  sizeChoice: string;
  labelsPerRow: number;
  tsplConfig: TsplConfig;
}
