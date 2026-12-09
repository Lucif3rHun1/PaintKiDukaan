// Behaviour tests for the bulk-label print settings: the preset rules that keep
// a label size valid for its printer, the column count that survives a trip
// through laser, and the per-tab save/load handoff. Mocked at the IPC boundary.
import { createElement } from "react";
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { render, renderHook, act, screen, waitFor, within } from "@testing-library/react";

vi.mock("../../src/domain/items/api", () => ({
  getSetting: vi.fn().mockResolvedValue(null),
}));
vi.mock("../../src/shell/lib/ipc", () => ({
  ipc: {
    setSetting: vi.fn().mockResolvedValue(undefined),
    getDefaultPrinter: vi.fn().mockResolvedValue(null),
  },
}));

import {
  parseSectionConfig,
  usePrintConfig,
  type ComposeTab,
} from "../../src/barcodes/usePrintConfig";
import { Toaster } from "../../src/components/ui/Toaster";
import { getSetting } from "../../src/domain/items/api";
import { useSecurity, type Role } from "../../src/lib/security/state";
import { ipc } from "../../src/shell/lib/ipc";
import { DEFAULT_TSPL_CONFIG } from "../../src/pos/tsplConfig";

function setup(tab: ComposeTab = "items") {
  return renderHook((t: ComposeTab) => usePrintConfig(t), { initialProps: tab });
}

function authenticate(role: Role) {
  const security = useSecurity.getState();
  security.setSession({ user: { id: 1, name: "Test user", role }, locked: false, pinRole: "real" });
  security.setPhase("unlocked");
}

async function advanceAutosave() {
  await act(async () => { await vi.advanceTimersByTimeAsync(300); });
}

beforeEach(() => {
  vi.clearAllMocks();
  useSecurity.getState().reset();
  vi.mocked(getSetting).mockResolvedValue(null);
  vi.mocked(ipc.setSetting).mockResolvedValue(undefined);
  vi.mocked(ipc.getDefaultPrinter).mockResolvedValue(null);
});

afterEach(() => {
  vi.useRealTimers();
});

describe("parseSectionConfig", () => {
  it("returns null for a missing or unparseable value rather than half a config", () => {
    expect(parseSectionConfig(null)).toBeNull();
    expect(parseSectionConfig("")).toBeNull();
    expect(parseSectionConfig("{not json")).toBeNull();
    expect(parseSectionConfig("42")).toBeNull();
  });

  it("rejects malformed fields, arrays, and values encoded more than twice", () => {
    expect(parseSectionConfig('{"printer":"invalid"}')).toBeNull();
    expect(parseSectionConfig('{"sizeChoice":[]}')).toBeNull();
    expect(parseSectionConfig('{"labelsPerRow":"invalid"}')).toBeNull();
    expect(parseSectionConfig("[]")).toBeNull();
    expect(parseSectionConfig(JSON.stringify("{not json"))).toBeNull();
    expect(parseSectionConfig(JSON.stringify(JSON.stringify('{"printer":"thermal"}')))).toBeNull();
  });

  it("keeps only the fields that were actually stored", () => {
    expect(parseSectionConfig('{"printer":"laser-a4"}')).toEqual({ printer: "laser-a4" });
  });

  it("clamps a stored column count into the supported range", () => {
    expect(parseSectionConfig('{"labelsPerRow":99}')?.labelsPerRow).toBe(4);
    expect(parseSectionConfig('{"labelsPerRow":0}')?.labelsPerRow).toBe(1);
  });

  it("normalises a corrupt TSPL config instead of passing it through", () => {
    const cfg = parseSectionConfig('{"tsplConfig":{"font":"99","xmul":-4}}');
    expect(cfg?.tsplConfig?.font).toBe(DEFAULT_TSPL_CONFIG.font);
    expect(cfg?.tsplConfig?.xmul).toBe(1);
  });
});

describe("usePrintConfig — preset rules", () => {
  it("starts on a thermal 50x25 roll", async () => {
    const { result } = setup();
    expect(result.current.printer).toBe("thermal");
    expect(result.current.sizeChoice).toBe("50x25");
    expect(result.current.rollW).toBe(50);
    expect(result.current.rollH).toBe(25);
  });

  it("swaps to a valid size when the printer type changes", async () => {
    const { result } = setup();
    act(() => result.current.setPrinter("laser-a4"));

    await waitFor(() => expect(result.current.sizeChoice).toBe("21"));
  });

  it("keeps a size that is valid for the new printer", async () => {
    const { result } = setup();
    act(() => result.current.setPrinter("laser-a4"));
    await waitFor(() => expect(result.current.sizeChoice).toBe("21"));

    act(() => result.current.setSizeChoice("65"));
    await waitFor(() => expect(result.current.sizeChoice).toBe("65"));
  });

  it("reports a single column on laser, whatever the thermal setting was", async () => {
    const { result } = setup();
    act(() => result.current.setLabelsPerRow(3));
    expect(result.current.cols).toBe(3);

    act(() => result.current.setPrinter("laser-a4"));
    await waitFor(() => expect(result.current.cols).toBe(1));
  });

  it("restores the thermal column count after a trip through laser", async () => {
    const { result } = setup();
    act(() => result.current.setLabelsPerRow(4));

    act(() => result.current.setPrinter("laser-a4"));
    await waitFor(() => expect(result.current.cols).toBe(1));

    act(() => result.current.setPrinter("thermal"));
    await waitFor(() => expect(result.current.labelsPerRow).toBe(4));
  });
});

describe("usePrintConfig — geometry", () => {
  it("derives the label capacity from the selected roll and column count", async () => {
    const { result } = setup();
    const oneUp = result.current.labelCapacity.maxCharsPerLine;

    act(() => result.current.setSizeChoice("100x50"));
    await waitFor(() => expect(result.current.rollW).toBe(100));
    expect(result.current.labelCapacity.maxCharsPerLine).toBeGreaterThan(oneUp);

    act(() => result.current.setLabelsPerRow(2));
    await waitFor(() => expect(result.current.cols).toBe(2));
    // Two labels across a 100mm roll fit about what one 50mm label fits.
    expect(result.current.labelCapacity.maxCharsPerLine).toBeLessThan(
      result.current.labelCapacity.maxCharsPerLine * 2,
    );
  });

  it("falls back to a 100x50 area on laser, where there is no thermal roll", async () => {
    const { result } = setup();
    act(() => result.current.setPrinter("laser-a4"));

    await waitFor(() => expect(result.current.rollW).toBe(100));
    expect(result.current.rollH).toBe(50);
  });
});

describe("usePrintConfig — auto-fit", () => {
  it("grows the font to fill the label for a short single line", async () => {
    const { result } = setup();
    act(() => result.current.setSizeChoice("100x50"));
    await waitFor(() => expect(result.current.rollW).toBe(100));

    act(() => result.current.autoFit("7", "fill"));

    await waitFor(() => expect(result.current.tsplConfig.xmul).toBeGreaterThan(1));
    expect(result.current.tsplConfig.ymul).toBe(result.current.tsplConfig.xmul);
  });

  it("picks a smaller size for a long line than for a short one", async () => {
    const { result } = setup();
    act(() => result.current.setSizeChoice("100x50"));
    await waitFor(() => expect(result.current.rollW).toBe(100));

    act(() => result.current.autoFit("7", "fill"));
    const big = result.current.tsplConfig.xmul;

    act(() => result.current.resetTspl());
    act(() => result.current.autoFit("A-VERY-LONG-SEQUENCE-ENTRY-0001", "fill"));

    await waitFor(() => expect(result.current.tsplConfig.xmul).toBeLessThan(big));
  });

  it("leaves the config alone for empty text", async () => {
    const { result } = setup();
    const before = result.current.tsplConfig;
    act(() => result.current.autoFit("", "fill"));
    expect(result.current.tsplConfig).toBe(before);
  });

  it("resets back to the default layout", async () => {
    const { result } = setup();
    act(() => result.current.setTsplConfig((c) => ({ ...c, xmul: 7, ymul: 7 })));
    act(() => result.current.resetTspl());
    expect(result.current.tsplConfig).toEqual(DEFAULT_TSPL_CONFIG);
  });
});

describe("usePrintConfig — loading saved settings", () => {
  it.each([false, true])("applies the items-tab config on mount (legacy encoding: %s)", async (legacy) => {
    const config = JSON.stringify({ printer: "thermal", sizeChoice: "40x30", labelsPerRow: 2 });
    vi.mocked(getSetting).mockImplementation(async (key: string) =>
      key === "label.print_config_items"
        ? (legacy ? JSON.stringify(config) : config)
        : null,
    );

    const { result } = setup();

    await waitFor(() => expect(result.current.sizeChoice).toBe("40x30"));
    expect(result.current.labelsPerRow).toBe(2);
  });

  it("falls back to the legacy single-section TSPL key when no section config exists", async () => {
    vi.mocked(getSetting).mockImplementation(async (key: string) =>
      key === "label.tspl_config" ? JSON.stringify({ font: "5", xmul: 3 }) : null,
    );

    const { result } = setup();

    await waitFor(() => expect(result.current.tsplConfig.font).toBe("5"));
    expect(result.current.tsplConfig.xmul).toBe(3);
  });

  it("adopts a default label printer's roll size when it matches a known one", async () => {
    vi.mocked(ipc.getDefaultPrinter).mockResolvedValue({
      name: "TSC TE244", use_case: "label", label_width_mm: 40, label_height_mm: 30,
    } as Awaited<ReturnType<typeof ipc.getDefaultPrinter>>);

    const { result } = setup();

    await waitFor(() => expect(result.current.defaultPrinterName).toBe("TSC TE244"));
    expect(result.current.sizeChoice).toBe("40x30");
  });

  it("ignores a default printer whose roll size is not a supported one", async () => {
    vi.mocked(ipc.getDefaultPrinter).mockResolvedValue({
      name: "Odd Printer", use_case: "label", label_width_mm: 33, label_height_mm: 77,
    } as Awaited<ReturnType<typeof ipc.getDefaultPrinter>>);

    const { result } = setup();

    await waitFor(() => expect(result.current.defaultPrinterName).toBe("Odd Printer"));
    expect(result.current.sizeChoice).toBe("50x25");
  });
});

describe("usePrintConfig — per-tab settings", () => {
  it("saves the departing tab's settings and loads the arriving tab's", async () => {
    authenticate("owner");
    const { result, rerender } = setup("items");
    act(() => result.current.setSizeChoice("100x50"));
    await waitFor(() => expect(result.current.rollW).toBe(100));

    vi.mocked(getSetting).mockImplementation(async (key: string) =>
      key === "label.print_config_custom" ? JSON.stringify({ sizeChoice: "25x25" }) : null,
    );

    rerender("custom");

    await waitFor(() =>
      expect(ipc.setSetting).toHaveBeenCalledWith(
        "label.print_config_items",
        { printer: "thermal", sizeChoice: "100x50", labelsPerRow: 1, tsplConfig: DEFAULT_TSPL_CONFIG },
      ),
    );
    await waitFor(() => expect(result.current.sizeChoice).toBe("25x25"));
  });

  it("falls back to the defaults for a tab that has never been saved", async () => {
    const { result, rerender } = setup("items");
    act(() => result.current.setSizeChoice("100x50"));
    act(() => result.current.setLabelsPerRow(3));
    await waitFor(() => expect(result.current.cols).toBe(3));

    rerender("custom");

    await waitFor(() => expect(result.current.sizeChoice).toBe("50x25"));
    expect(result.current.labelsPerRow).toBe(1);
  });

  it("ignores a slow load that a later tab switch has already superseded", async () => {
    let releaseCustom: (v: string | null) => void = () => {};
    vi.mocked(getSetting).mockImplementation((key: string) => {
      if (key === "label.print_config_custom") {
        return new Promise<string | null>((res) => { releaseCustom = res; });
      }
      if (key === "label.print_config_items") {
        return Promise.resolve(JSON.stringify({ sizeChoice: "38x25" }));
      }
      return Promise.resolve(null);
    });

    const { result, rerender } = setup("items");
    rerender("custom");
    rerender("items");
    await waitFor(() => expect(result.current.sizeChoice).toBe("38x25"));

    // The stale custom-tab read finally lands; it must not clobber the items tab.
    await act(async () => { releaseCustom(JSON.stringify({ sizeChoice: "25x25" })); });
    expect(result.current.sizeChoice).toBe("38x25");
  });
});

describe("usePrintConfig — autosave permissions and feedback", () => {
  beforeEach(() => vi.useFakeTimers());

  it("does not write when an owner only loads settings and switches tabs", async () => {
    authenticate("owner");
    vi.mocked(getSetting).mockImplementation(async (key) => JSON.stringify({
      printer: "thermal",
      sizeChoice: key === "label.print_config_custom" ? "25x25" : "40x30",
    }));
    const { result, rerender } = setup();

    await advanceAutosave();
    expect(result.current.sizeChoice).toBe("40x30");
    rerender("custom");
    await advanceAutosave();
    expect(result.current.sizeChoice).toBe("25x25");
    expect(ipc.setSetting).not.toHaveBeenCalled();
  });

  it("writes the edited owner config once as an object", async () => {
    authenticate("owner");
    const { result, rerender } = setup();

    act(() => result.current.setLabelsPerRow(3));
    await advanceAutosave();
    rerender("custom");
    await advanceAutosave();

    expect(ipc.setSetting).toHaveBeenCalledExactlyOnceWith(
      "label.print_config_items",
      { printer: "thermal", sizeChoice: "50x25", labelsPerRow: 3, tsplConfig: DEFAULT_TSPL_CONFIG },
    );
  });

  it("announces a rejected write and keeps the edit available", async () => {
    authenticate("owner");
    vi.mocked(ipc.setSetting).mockRejectedValueOnce(new Error("disk full"));
    render(createElement(Toaster));
    const { result, rerender } = setup();

    act(() => result.current.setSizeChoice("100x50"));
    await advanceAutosave();
    expect(within(screen.getByRole("alert")).getByText("Couldn't save label settings: disk full")).toBeInTheDocument();

    rerender("custom");
    rerender("items");
    expect(result.current.sizeChoice).toBe("100x50");
  });

  it.each(["cashier", "stocker", "loading"] as const)(
    "keeps edits local for %s",
    async (role) => {
      if (role === "loading") useSecurity.getState().setSession({
        user: { id: 1, name: "Test user", role: "owner" }, locked: false, pinRole: "real",
      });
      else authenticate(role);
      const { result, rerender } = setup();

      act(() => {
        result.current.setSizeChoice("100x50");
        result.current.setLabelsPerRow(3);
      });
      await advanceAutosave();
      rerender("custom");
      act(() => result.current.setPrinter("laser-a4"));
      expect(result.current.cols).toBe(1);
      rerender("items");

      expect(result.current.sizeChoice).toBe("100x50");
      expect(result.current.cols).toBe(3);
      expect(ipc.setSetting).not.toHaveBeenCalled();
    },
  );

  it("rechecks the current role before writing a pending owner edit", async () => {
    authenticate("owner");
    const { result, rerender } = setup();
    act(() => result.current.setLabelsPerRow(3));

    act(() => authenticate("cashier"));
    await advanceAutosave();
    rerender("custom");
    expect(ipc.setSetting).not.toHaveBeenCalled();
  });
});
