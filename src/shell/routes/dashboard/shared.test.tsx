import { render, screen } from "@testing-library/react";
import type React from "react";
import { describe, expect, it, vi } from "vitest";

import { TrendChartCard } from "../../../components/ui";

vi.mock("recharts", async () => {
  const actual = await vi.importActual<typeof import("recharts")>("recharts");
  return {
    ...actual,
    ResponsiveContainer: ({
      children,
      width,
      height,
    }: {
      children: React.ReactNode;
      width: number | string;
      height: number | string;
    }) => (
      <div
        data-testid="recharts-responsive-container"
        style={{ width: typeof width === "number" ? `${width}px` : width, height: typeof height === "number" ? `${height}px` : height }}
      >
        {children}
      </div>
    ),
  };
});

function withChartSize(node: React.ReactNode) {
  return <div style={{ width: 500, height: 100 }}>{node}</div>;
}

describe("dashboard shared charts", () => {
  it("renders guarded actual trend lines before forecast threshold", () => {
    // Given: enough history to show actual trend lines, but not enough to forecast.
    render(
      withChartSize(
        <TrendChartCard
          sales={[10000, 20000, 15000, 12000, 11000, 13000, 14000]}
          purchases={[5000, 8000, 7000, 6000, 5000, 4000, 3000]}
          labels={["2026-06-21", "2026-06-22", "2026-06-23", "2026-06-24", "2026-06-25", "2026-06-26", "2026-06-27"]}
        />,
      ),
    );

    // When: the trend chart renders.
    // Then: the summary line mentions both series and the forecast gate message is shown.
    expect(screen.getByText(/Sales ·/)).toBeInTheDocument();
    expect(screen.getByText(/Purchases/)).toBeInTheDocument();
    expect(screen.queryByText(/Sales forecast/)).not.toBeInTheDocument();
    expect(screen.getByText(/Forecast needs at least 14 daily points/)).toBeInTheDocument();
  });

  it("renders a forecast message once history is long enough", () => {
    // Given: enough regular sales history for forecast guardrails to pass.
    render(
      withChartSize(
        <TrendChartCard
          sales={Array.from({ length: 30 }, (_value, index) => 10000 + index * 2000)}
          purchases={Array.from({ length: 30 }, () => 5000)}
          labels={Array.from({ length: 30 }, (_value, index) => `2026-06-${String(index + 1).padStart(2, "0")}`)}
        />,
      ),
    );

    // When: the trend chart renders.
    // Then: a forecast message is shown alongside the summary line.
    expect(screen.getByText(/confidence forecast/)).toBeInTheDocument();
    expect(screen.getByText(/across 30 days/)).toBeInTheDocument();
  });

  it("returns null for empty data", () => {
    // Given: all series are empty.
    const { container } = render(<TrendChartCard sales={[]} purchases={[]} labels={[]} />);

    // When: the chart tries to render.
    // Then: nothing is rendered.
    expect(container.firstChild).toBeNull();
  });
});
