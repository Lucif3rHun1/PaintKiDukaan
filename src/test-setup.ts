import "@testing-library/jest-dom/vitest";
import { vi, beforeEach } from "vitest";

// Mock Tauri IPC bridge — every test gets a fresh mock per suite
const mockInvoke = vi.fn();

Object.defineProperty(window, "__TAURI_INTERNALS__", {
  value: { invoke: mockInvoke },
  writable: true,
});

// Expose mock globally so tests can configure it
declare global {
  // eslint-disable-next-line no-var
  var __tauriInvokeMock: typeof mockInvoke;
}
globalThis.__tauriInvokeMock = mockInvoke;

// Reset mocks between tests
beforeEach(() => {
  mockInvoke.mockReset();
});

// Mock window.matchMedia (jsdom lacks it; the theme provider and useMediaQuery read it)
Object.defineProperty(window, "matchMedia", {
  writable: true,
  value: vi.fn().mockImplementation((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })),
});

// Mock ResizeObserver (jsdom lacks it; overlay and menu positioning observe size)
globalThis.ResizeObserver = class ResizeObserver {
  observe = vi.fn();
  unobserve = vi.fn();
  disconnect = vi.fn();
} as unknown as typeof ResizeObserver;

HTMLDialogElement.prototype.showModal = function showModal() {
  this.setAttribute("open", "");
};
HTMLDialogElement.prototype.close = function close() {
  this.removeAttribute("open");
};

// Warn noise stays muted (theme/media-query chatter); real errors surface so
// failing IPC paths cannot hide behind a silenced console.
vi.spyOn(console, "warn").mockImplementation(() => {});

// jsdom implements no scrolling, so Element.scrollIntoView is absent. The
// combobox calls it to keep the active option visible during arrow-key
// navigation; without this the effect throws and unrelated assertions fail.
if (!Element.prototype.scrollIntoView) {
  Element.prototype.scrollIntoView = function scrollIntoView() {};
}
