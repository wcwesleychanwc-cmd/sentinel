import { afterEach, describe, expect, it, vi } from "vitest";
import type { Transport } from "@sentinel/shared-types";
import { MOCK_TRANSPORT_MARKER } from "./marker.mjs";
import { unavailableTransport } from "./unavailable";

afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

// The mode is read once at module load, so each test reloads the selector after stubbing env.
async function loadSelector() {
  vi.resetModules();
  return import("./index");
}

describe("transport selection", () => {
  it("release mode uses the unavailable transport, never the mock", async () => {
    vi.stubEnv("DEV", false);
    vi.stubEnv("VITE_SENTINEL_MOCK", undefined);
    const { createTransport, isMockMode } = await loadSelector();
    expect(isMockMode()).toBe(false);
    const transport = await createTransport();
    expect(transport).not.toHaveProperty("marker");
    await expect(transport.getAppStatus({})).rejects.toMatchObject({ code: "transport_unavailable" });
  });

  it("VITE_SENTINEL_MOCK=1 selects the mock even in release mode", async () => {
    vi.stubEnv("DEV", false);
    vi.stubEnv("VITE_SENTINEL_MOCK", "1");
    const { createTransport, isMockMode } = await loadSelector();
    expect(isMockMode()).toBe(true);
    expect(await createTransport()).toHaveProperty("marker", MOCK_TRANSPORT_MARKER);
  });
});

describe("transport selection inside Tauri", () => {
  it("release mode inside the Tauri webview uses the Tauri transport", async () => {
    vi.stubEnv("DEV", false);
    vi.stubEnv("VITE_SENTINEL_MOCK", undefined);
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    vi.doMock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
    const { createTransport } = await loadSelector();
    const transport = await createTransport();
    expect(transport).not.toHaveProperty("marker");
    expect(transport.constructor.name).toBe("TauriTransport");
  });

  it("release mode in a plain browser stays unavailable, never the mock", async () => {
    vi.stubEnv("DEV", false);
    vi.stubEnv("VITE_SENTINEL_MOCK", undefined);
    vi.stubGlobal("window", {});
    const { createTransport } = await loadSelector();
    const transport = await createTransport();
    expect(transport).not.toHaveProperty("marker");
    expect(transport.constructor.name).not.toBe("TauriTransport");
    await expect(transport.getAppStatus({})).rejects.toMatchObject({ code: "transport_unavailable" });
  });

  it("mock mode wins over Tauri", async () => {
    vi.stubEnv("DEV", false);
    vi.stubEnv("VITE_SENTINEL_MOCK", "1");
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    const { createTransport } = await loadSelector();
    expect(await createTransport()).toHaveProperty("marker", MOCK_TRANSPORT_MARKER);
  });
});

describe("unavailable transport", () => {
  it("rejects every method with transport_unavailable", async () => {
    const names = Object.keys(unavailableTransport) as (keyof Transport)[];
    expect(names).toHaveLength(21);
    for (const name of names) {
      const method = unavailableTransport[name] as unknown as (...args: unknown[]) => Promise<unknown>;
      await expect(method({}, () => {})).rejects.toMatchObject({ code: "transport_unavailable" });
    }
  });
});
